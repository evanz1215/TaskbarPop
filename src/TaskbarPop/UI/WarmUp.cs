namespace TaskbarPop.UI;

/// <summary>
/// 剛開始要求畫面更新的前幾格間隔忽長忽短，等間隔穩定了才開始移動。
/// 時間單位是毫秒，從開始暖機起算。
/// </summary>
internal sealed class WarmUp(double refreshMs)
{
    public const double LimitMs = 60;

    private const int SteadyIntervals = 3;
    private const double Tolerance = 1.5;

    private double? _last;
    private int _steady;

    /// <summary>每一格呼叫一次；回 true 代表這一格就可以開始移動。</summary>
    public bool Frame(double elapsedMs)
    {
        // 移動的時間從前一格起算，所以至少要先有一格。
        if (_last is not { } last)
        {
            _last = elapsedMs;
            return false;
        }
        _steady = elapsedMs - last <= refreshMs * Tolerance ? _steady + 1 : 0;
        _last = elapsedMs;
        return _steady >= SteadyIntervals || elapsedMs >= LimitMs;
    }
}
