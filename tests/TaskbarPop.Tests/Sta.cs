using System.Runtime.ExceptionServices;

namespace TaskbarPop.Tests;

internal static class Sta
{
    /// <summary>xUnit 的執行緒是 MTA，Shell 的 COM 元件要在 STA 執行。</summary>
    public static void Run(Action action)
    {
        ExceptionDispatchInfo? failure = null;
        var thread = new Thread(() =>
        {
            try { action(); }
            catch (Exception ex) { failure = ExceptionDispatchInfo.Capture(ex); }
        });
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
        thread.Join();
        failure?.Throw();
    }
}
