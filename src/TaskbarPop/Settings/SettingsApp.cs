using System.Windows;
using TaskbarPop.Host;
using TaskbarPop.Shell;

namespace TaskbarPop.Settings;

/// <summary>設定視窗的那一份程式，和常駐程式是不同的程序。</summary>
internal static class SettingsApp
{
    /// <summary>要在 STA 執行緒呼叫；視窗關閉後才會回來。</summary>
    /// <param name="startBackground">有給時，還沒有 groups.json 就先顯示歡迎畫面，由它呼叫。</param>
    public static int Run(string pipeName, PopRequest first, Action? startBackground = null)
    {
        // 從捷徑或從群組打開時，工作列都要當成同一個程式。
        HostNative.SetCurrentProcessExplicitAppUserModelID(ShortcutWriter.SettingsAppUserModelId);
        var app = new Application { ShutdownMode = ShutdownMode.OnMainWindowClose };
        var window = new SettingsWindow(startBackground);
        var showingError = false;
        app.DispatcherUnhandledException += (_, e) =>
        {
            e.Handled = true;
            // 訊息開著時畫面照常更新，同一個錯誤可能一直發生，不要疊出一堆訊息。
            if (showingError)
            {
                ErrorLog.Write(e.Exception);
                return;
            }
            showingError = true;
            try { ErrorLog.WriteAndShow(e.Exception); }
            finally { showingError = false; }
            // 視窗沒有開成功就不會有東西可以關，要自己結束。
            if (!window.IsLoaded)
                app.Shutdown(1);
        };
        AppDomain.CurrentDomain.UnhandledException += (_, e) => ErrorLog.Write((Exception)e.ExceptionObject);
        TaskScheduler.UnobservedTaskException += (_, e) => ErrorLog.Write(e.Exception);

        using var stop = new CancellationTokenSource();
        // 視窗一關就不再接收，這時再開一次的人會等這裡結束，自己開新的視窗。
        window.Closed += (_, _) => stop.Cancel();
        window.Loaded += (_, _) => window.Reveal(first.GroupId);
        _ = Task.Run(() => RequestPipe.ListenAsync(
            pipeName, request => app.Dispatcher.BeginInvoke(() => Handle(request)), stop.Token));
        return app.Run(window);

        void Handle(PopRequest request)
        {
            if (request.Kind == RequestKind.Settings)
            {
                window.Reveal(request.GroupId);
                return;
            }
            if (request.Kind != RequestKind.Exit)
                return;
            // 和使用者按關閉走同一條路，還沒寫入的改動才會先存好。
            window.CloseForExit();
            // 訊息視窗或選檔案的對話框還開著時，要等使用者關掉它才會結束。
            if (showingError || window.IsBrowsing)
                Environment.Exit(0);
        }
    }
}
