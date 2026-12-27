using System.ComponentModel;
using System.Diagnostics;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Threading;
using TaskbarPop.Core;
using TaskbarPop.UI;
using TaskbarPop.Update;

namespace TaskbarPop.Host;

/// <summary>常駐在背景的那一份程式。除了 Run 以外都在 UI 執行緒執行。</summary>
internal sealed class Resident
{
    // 由點群組啟動時，先讓第一次展開跑完。從程式啟動算起，展開動畫約 1.0 到 1.15 秒後才開始，之後至少要再等 1.5 秒。
    private static readonly TimeSpan StartDelay = TimeSpan.FromSeconds(3);
    private static readonly TimeSpan CloseSettingsTimeout = TimeSpan.FromSeconds(3);

    private readonly Application _app;
    private readonly GroupStore _store = new(AppPaths.GroupsFile);
    private readonly PopController _controller;
    private readonly HashSet<string> _showing = [];
    // 不再接收要求，也停下更新。
    private readonly CancellationTokenSource _stop = new();
    // 用到時才建立：點群組而啟動時，不能為了它拖慢第一次展開。
    private readonly Lazy<UpdateService?> _updates;
    private TrayIcon? _tray;
    private Task _startingSettings = Task.CompletedTask;
    private Process? _settings;
    private bool _exiting;

    private Resident(Application app)
    {
        _app = app;
        _controller = new PopController(text => ShowMessage(text));
        _controller.SettingsRequested += id => OpenSettings(id);
        _controller.Idle += () => _app.Dispatcher.BeginInvoke(DispatcherPriority.ApplicationIdle, WhenIdle);
        _updates = new(() => UpdateService.ForCurrentUser(
            () => _controller.IsGroupOpen, IsSettingsOpen, () => _app.Dispatcher.BeginInvoke(() => OpenSettings()), _stop.Token));
    }

    /// <summary>要在 STA 執行緒呼叫；收到結束的要求才會回來。</summary>
    /// <param name="first">啟動後先處理的要求；null 代表只在背景準備好，不顯示任何視窗。</param>
    public static int Run(string pipeName, PopRequest? first)
    {
        var app = new Application { ShutdownMode = ShutdownMode.OnExplicitShutdown };
        var resident = new Resident(app);
        app.DispatcherUnhandledException += (_, e) =>
        {
            ErrorLog.Write(e.Exception);
            e.Handled = true;
            // 出錯的視窗若還留著，可能每一格畫面都再錯一次。
            resident._controller.Abandon();
        };
        AppDomain.CurrentDomain.UnhandledException += (_, e) => ErrorLog.Write((Exception)e.ExceptionObject);
        TaskScheduler.UnobservedTaskException += (_, e) => ErrorLog.Write(e.Exception);

        _ = Task.Run(() => RequestPipe.ListenAsync(
            pipeName, request => app.Dispatcher.BeginInvoke(() => resident.Handle(request)), resident._stop.Token));
        app.Startup += (_, _) =>
        {
            if (first is null)
            {
                app.Dispatcher.BeginInvoke(DispatcherPriority.ApplicationIdle, resident.Prepare);
                resident.ShowTray(TimeSpan.Zero);
                resident.StartUpdates(TimeSpan.Zero);
                return;
            }
            // 要先開始計時：Handle 可能顯示訊息，等使用者關掉才會回來。
            resident.ShowTray(StartDelay);
            resident.StartUpdates(StartDelay);
            resident.Handle(first);
        };
        var exitCode = app.Run();
        resident._stop.Cancel();
        return exitCode;
    }

    // async void：例外才會交給 DispatcherUnhandledException 記錄。
    private async void Handle(PopRequest request)
    {
        if (_exiting)
            return;
        switch (request.Kind)
        {
            case RequestKind.Exit:
                await ExitAsync(closeSettings: false);
                return;
            case RequestKind.CheckUpdate:
                _updates.Value?.Check();
                return;
            case RequestKind.UpdateNow:
                _updates.Value?.UpdateNow();
                return;
            case RequestKind.CancelUpdate:
                _updates.Value?.Cancel();
                return;
        }
        if (request.GroupId is not { } id)
            return;
        var launched = Stopwatch.GetTimestamp()
            - (long)((DateTime.UtcNow - request.ClientStartedUtc).TotalSeconds * Stopwatch.Frequency);

        Refresh();
        if (_store.Config.EmptyGroups.Any(g => g.Id == id))
        {
            ShowErrors();
            OpenSettings(id);
            return;
        }
        if (_store.Config.Groups.FirstOrDefault(g => g.Id == id) is not { } group)
        {
            if (ShowMessage(_store.NotFound(id)))
                OpenSettings();
            return;
        }
        await _controller.ToggleAsync(group, launched);
    }

    /// <param name="closeSettings">設定視窗也一起關閉；--exit 會自己通知設定視窗，不用再做一次。</param>
    private async Task ExitAsync(bool closeSettings)
    {
        if (_exiting)
            return;
        _exiting = true;
        // 不再接收要求：這時點群組的人會等這裡結束，自己成為新的常駐程式。
        _stop.Cancel();
        if (_tray is not null)
            await _tray.RemoveAsync();
        if (closeSettings)
            await CloseSettingsAsync();
        _app.Shutdown();
        // 訊息視窗還開著時 Shutdown 要等使用者關掉它才會生效；這裡沒有東西要存，直接結束。
        if (_showing.Count > 0)
            Environment.Exit(0);
    }

    private async void ShowTray(TimeSpan delay)
    {
        if (!AppPaths.ShowsTrayIcon)
            return;
        await Task.Delay(delay);
        if (_exiting)
            return;
        _tray = new TrayIcon();
        _tray.SettingsRequested += () => OpenSettings();
        _tray.MenuRequested += anchor => _tray.ShowMenu(CreateTrayMenu(), anchor);
        _tray.Place();
    }

    /// <summary>剛更新完時，也由它確認有沒有裝好。</summary>
    private async void StartUpdates(TimeSpan delay)
    {
        await Task.Delay(delay);
        if (!_exiting)
            await Task.Run(() => _updates.Value?.RunAsync() ?? Task.CompletedTask);
    }

    private ContextMenu CreateTrayMenu() => PopMenu.CreateForTray(
        PopTheme.Current(PopSettings.Load(AppPaths.SettingsFile).Theme),
        () => OpenSettings(),
        async () => await ExitAsync(closeSettings: true));

    private async void WhenIdle()
    {
        // 等收合後才顯示：訊息視窗會搶走焦點，讓剛展開的群組立刻收起來。
        if (ShowErrors())
            OpenSettings();
        await _controller.PrepareAsync(_store.Config.Groups);
    }

    // 設定有錯時先記著，等使用者點了群組才顯示。
    private async void Prepare()
    {
        Refresh();
        await _controller.PrepareAsync(_store.Config.Groups);
    }

    private void Refresh()
    {
        if (_store.Refresh())
            _controller.ForgetIcons();
    }

    /// <summary>同一份設定檔的錯誤只顯示一次，回傳這次有沒有顯示。</summary>
    private bool ShowErrors() => _store.TakeErrors() is { } text && ShowMessage(text);

    /// <summary>
    /// 訊息關閉後才會回來。訊息視窗開著時仍會收到要求，重複點擊不要疊出一堆相同的訊息，這時回 false。
    /// </summary>
    private bool ShowMessage(string text)
    {
        if (!_showing.Add(text))
            return false;
        try { MessageDialog.Show(text); }
        finally { _showing.Remove(text); }
        return true;
    }

    private async void OpenSettings(string? groupId = null)
    {
        if (_exiting)
            return;
        try
        {
            // 建立程序要花一點時間，放在背景才不會卡到正在收合的動畫。
            await (_startingSettings = Task.Run(() => StartSettings(groupId)));
        }
        catch (Win32Exception ex)
        {
            ErrorLog.Write(ex);
            ShowMessage(Texts.Reload().CannotOpenSettings(ex.Message));
        }
    }

    /// <summary>請設定視窗存好並關閉，和 --exit 送出的要求相同。沒有開著或沒有回應時也會回來，不丟例外。</summary>
    private async Task CloseSettingsAsync()
    {
        // 正在建立的程序也要等到，才知道要通知誰；建立失敗已經由 OpenSettings 處理。
        await _startingSettings.ContinueWith(_ => { }, TaskScheduler.Default);
        try
        {
            await Task.Run(CloseSettings);
        }
        catch (Exception ex)
        {
            ErrorLog.Write(ex);
        }
    }

    private void CloseSettings()
    {
        var names = InstanceNames.ForSettings();
        var waiting = Stopwatch.StartNew();
        while (waiting.Elapsed < CloseSettingsTimeout)
        {
            // 剛打開的那一份可能還沒開始接收；已經有一份開著時，它也可能在那一份關閉後接著打開。
            int? starting = _settings is { HasExited: false } process ? process.Id : null;
            if (starting is null && !IsRunning(names))
                return;
            if (RequestPipe.Send(names.Pipe, PopRequest.Exit) is { } closed && (starting is null || starting == closed))
                return;
        }
    }

    private static bool IsSettingsOpen() => IsRunning(InstanceNames.ForSettings());

    private static bool IsRunning(InstanceNames names)
    {
        try
        {
            if (!Mutex.TryOpenExisting(names.Mutex, out var mutex))
                return false;
            mutex.Dispose();
            return true;
        }
        // 有這個互斥鎖，只是那一份是用系統管理員身分執行的。
        catch (UnauthorizedAccessException)
        {
            return true;
        }
    }

    private void StartSettings(string? groupId)
    {
        var start = new ProcessStartInfo(Environment.ProcessPath!) { ArgumentList = { "--settings" } };
        if (groupId is not null)
            start.ArgumentList.Add(groupId);
        var process = Process.Start(start)!;
        Interlocked.Exchange(ref _settings, process)?.Dispose();
        // 使用者點的是群組或右下角的圖示，要把「可以拿到焦點」的資格讓給設定視窗。
        HostNative.AllowSetForegroundWindow(process.Id);
    }
}
