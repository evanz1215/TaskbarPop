using System.Diagnostics;
using System.Globalization;
using TaskbarPop.Core;

namespace TaskbarPop.UI;

/// <summary>記錄一次動畫的畫面間隔；環境變數 TASKBARPOP_TRACE 是 1 時才會用到。</summary>
/// <param name="requested">收到開啟要求的時間；收合時沒有開啟耗時，傳 null。</param>
/// <param name="launched">使用者點擊後程序建立的時間；不是由點擊開始的動畫傳 null。</param>
internal sealed class FrameTrace(string label, double refreshMs, long? requested, long? launched = null)
{
    public const string Variable = "TASKBARPOP_TRACE";

    private const int StartFrames = 10;

    private readonly List<long> _frames = new(256);

    /// <summary>開始移動前的暖機時間；接著上一段動畫繼續動時沒有暖機。</summary>
    public double? WarmUpMs { get; set; }

    public static bool Enabled => Environment.GetEnvironmentVariable(Variable) == "1";

    public void Frame(long timestamp) => _frames.Add(timestamp);

    public void Save()
    {
        // 還在暖機就改成收合，這一段沒有動過。
        if (_frames.Count == 0)
            return;
        var intervals = _frames.Zip(_frames.Skip(1), (a, b) => Stopwatch.GetElapsedTime(a, b).TotalMilliseconds).ToList();
        var line = Describe(label, UntilFirstFrame(requested), WarmUpMs, intervals, refreshMs,
            UntilFirstFrame(launched), intervals.Take(StartFrames).Append(0).Max());
        Directory.CreateDirectory(AppPaths.Home);
        File.AppendAllText(Path.Combine(AppPaths.Home, "trace.log"), line + "\n");
    }

    private double? UntilFirstFrame(long? start) =>
        start is { } from ? Stopwatch.GetElapsedTime(from, _frames[0]).TotalMilliseconds : null;

    internal static string Describe(
        string label, double? latencyMs, double? warmUpMs, IReadOnlyList<double> intervalsMs, double refreshMs,
        double? responseMs = null, double? startMaxMs = null)
    {
        var sorted = intervalsMs.Order().ToList();
        var opened = latencyMs is { } latency ? $" 開啟耗時={Ms(latency)}" : "";
        var warmed = warmUpMs is { } warmUp ? $" 暖機={Ms(warmUp)}" : "";
        var responded = responseMs is { } response ? $" 反應時間={Ms(response)}" : "";
        var longest = startMaxMs is { } startMax ? $" 開頭最長間隔={Ms(startMax)}" : "";
        return $"{label}{responded}{opened}{warmed} 畫面數={sorted.Count + 1} 間隔中位數={Ms(Percentile(sorted, 0.5))}"
            + $" p95={Ms(Percentile(sorted, 0.95))} 更新週期={Ms(refreshMs)}{longest}";
    }

    /// <summary>最近排名法：至少有這個比例的值不超過結果。</summary>
    internal static double Percentile(IReadOnlyList<double> sorted, double part) =>
        sorted.Count == 0 ? 0 : sorted[Math.Max(0, (int)Math.Ceiling(part * sorted.Count) - 1)];

    private static string Ms(double value) => value.ToString("0.00", CultureInfo.InvariantCulture) + "ms";
}
