using System.Diagnostics;
using System.Windows.Threading;

namespace TaskbarPop.Tests;

/// <summary>在有訊息迴圈的 STA 執行緒上測試，計時器與背景工作的結果才會回來。</summary>
internal static class Ui
{
    public static void Run(Action action) => Sta.Run(() =>
    {
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        try { action(); }
        finally { Dispatcher.CurrentDispatcher.InvokeShutdown(); }
    });

    /// <summary>處理訊息直到條件成立；太久沒成立就讓測試失敗。</summary>
    public static void Until(Func<bool> condition, string what, double seconds = 10)
    {
        var waiting = Stopwatch.StartNew();
        while (!condition())
        {
            Assert.True(waiting.Elapsed < TimeSpan.FromSeconds(seconds), $"等不到：{what}");
            Wait(20);
        }
    }

    /// <summary>處理完已經排入的訊息，不等時間。</summary>
    public static void Settle() => Dispatcher.CurrentDispatcher.Invoke(() => { }, DispatcherPriority.ApplicationIdle);

    public static void Wait(int milliseconds)
    {
        var frame = new DispatcherFrame();
        var timer = new DispatcherTimer(TimeSpan.FromMilliseconds(milliseconds), DispatcherPriority.Background,
            (_, _) => frame.Continue = false, Dispatcher.CurrentDispatcher);
        Dispatcher.PushFrame(frame);
        timer.Stop();
    }
}
