using System.Diagnostics;
using System.Windows;
using System.Windows.Threading;
using TaskbarPop.Core;
using TaskbarPop.Host;
using TaskbarPop.Shell;

namespace TaskbarPop.UI;

/// <summary>管理目前展開的群組：開啟、收合、切換或啟動 App 與儲存風格。只在 UI 執行緒使用。</summary>
internal sealed class PopController
{
    private readonly ToggleGate _gate = new();
    private readonly Dictionary<PopItem, PopIcon> _icons = [];
    private readonly Dictionary<PopItem, AppIdentity> _identities = [];
    private readonly Dispatcher _dispatcher = Dispatcher.CurrentDispatcher;
    private readonly Action<string> _showMessage;
    private readonly Func<IReadOnlyList<PopItem>, CancellationToken, Task<WindowSearch>> _search;
    private readonly Func<nint, bool> _switchTo;
    private readonly Func<PopItem, LaunchResult> _launch;
    private readonly Func<bool>? _isShiftDown;
    // 更新在背景執行緒看有沒有展開的群組。
    private volatile FanWindow? _window;
    private int _request;
    private int _busy;
    private CancellationTokenSource? _preparing;
    private bool _rehearsed;

    /// <summary>showMessage 以外的參數是測試用的替身。</summary>
    public PopController(
        Action<string> showMessage,
        Func<IReadOnlyList<PopItem>, CancellationToken, Task<WindowSearch>>? search = null,
        Func<nint, bool>? switchTo = null,
        Func<PopItem, LaunchResult>? launch = null,
        Func<bool>? isShiftDown = null)
    {
        _showMessage = showMessage;
        _search = search ?? WindowSwitcher.SearchAsync;
        _switchTo = switchTo ?? WindowSwitcher.SwitchTo;
        _launch = launch ?? (item => AppLauncher.Launch(item));
        _isShiftDown = isShiftDown;
    }

    /// <summary>沒有視窗、沒有正在啟動的 App，也沒有等待回應的訊息。</summary>
    public event Action? Idle;

    /// <summary>使用者要打開設定，參數是當時展開的群組 id。</summary>
    public event Action<string>? SettingsRequested;

    /// <summary>有展開的群組。可以在任何執行緒讀。</summary>
    public bool IsGroupOpen => _window is not null;

    private static TimeSpan Now => TimeSpan.FromMilliseconds(Environment.TickCount64);

    /// <summary>展開群組；同一個群組已經展開時改成收合。</summary>
    /// <param name="launched">使用者點擊後程序建立時的 Stopwatch 時間。</param>
    public async Task ToggleAsync(PopGroup group, long? launched = null)
    {
        _preparing?.Cancel();
        var requested = Stopwatch.GetTimestamp();
        var request = ++_request;
        Hold();
        try
        {
            if (_window is { IsCollapsing: false } open && open.Group.Id == group.Id)
            {
                open.Collapse();
                return;
            }
            if (!_gate.ShouldOpen(group.Id, Now))
                return;
            _window?.Collapse();

            var running = FindRunningAsync(group.Items);
            var anchor = await TaskbarLocator.LocateAsync(group.Id);
            // 等待期間又點了一次，以最後一次為準。
            if (request == _request)
                CreateWindow(group, anchor, requested, launched, running).Open();
        }
        finally
        {
            Release();
        }
    }

    /// <summary>設定檔變了，圖示與項目的身分也重新載入。</summary>
    public void ForgetIcons()
    {
        _icons.Clear();
        _identities.Clear();
    }

    /// <summary>發生沒處理到的錯誤時，把畫面上的東西收掉。</summary>
    public void Abandon()
    {
        _preparing?.Cancel();
        _window?.Close();
    }

    /// <summary>
    /// 趁閒置先載入圖示、查好項目的身分（上次沒查到的再查一次），並在螢幕外完整展開與收合一次，使用者第一次點擊才不會卡。
    /// 收到開啟要求就立刻停下，等下次閒置再繼續。
    /// </summary>
    public async Task PrepareAsync(IReadOnlyList<PopGroup> groups)
    {
        if (_busy > 0 || _preparing is not null || groups.Count == 0)
            return;
        using var stop = new CancellationTokenSource();
        _preparing = stop;
        try
        {
            var missing = groups.SelectMany(g => g.Items).Distinct().Where(i => !_icons.ContainsKey(i)).ToList();
            foreach (var (item, icon) in await LoadIconsAsync(missing, stop.Token))
                _icons.TryAdd(item, icon);
            // 第一次列視窗特別慢，查身分時會順便列一次，結果用不到。
            var items = groups.SelectMany(g => g.Items).ToList();
            if (!stop.IsCancellationRequested && items.Exists(i => !_identities.TryGetValue(i, out var known) || known.NotFound))
                await FindRunningAsync(items, retry: true, stop.Token);
            if (_rehearsed || stop.IsCancellationRequested)
                return;
            var anchor = await TaskbarLocator.LocateAsync(groups[0].Id);
            if (!stop.IsCancellationRequested)
                _rehearsed = await RehearseAsync(groups[0], anchor, stop.Token);
        }
        finally
        {
            _preparing = null;
            // 停下來的期間可能已經又閒置了，那次通知當時沒有作用。
            if (stop.IsCancellationRequested && _busy == 0)
                Idle?.Invoke();
        }
    }

    private async Task<bool> RehearseAsync(PopGroup group, PopAnchor anchor, CancellationToken stop)
    {
        var window = BuildWindow(group, anchor, Stopwatch.GetTimestamp(), null, rehearsal: true);
        var closed = new TaskCompletionSource();
        window.Closed += (_, _) => closed.SetResult();
        using var yield = stop.Register(window.Close);
        window.Open();
        await closed.Task;
        return window.Finished;
    }

    /// <summary>在背景載入，載入途中收到開啟要求也不會卡住；Shell 的元件需要 STA。</summary>
    private static Task<List<(PopItem, PopIcon)>> LoadIconsAsync(List<PopItem> items, CancellationToken stop)
    {
        var done = new TaskCompletionSource<List<(PopItem, PopIcon)>>(TaskCreationOptions.RunContinuationsAsynchronously);
        if (items.Count == 0)
        {
            done.SetResult([]);
            return done.Task;
        }
        var thread = new Thread(() =>
        {
            var loaded = new List<(PopItem, PopIcon)>();
            try
            {
                foreach (var item in items)
                {
                    if (stop.IsCancellationRequested)
                        break;
                    loaded.Add((item, LoadIcon(item)));
                }
                done.SetResult(loaded);
            }
            catch (Exception ex)
            {
                done.SetException(ex);
            }
            finally
            {
                // 在這個執行緒上畫圖會建立 Dispatcher，不關掉會一直留著。
                Dispatcher.CurrentDispatcher.InvokeShutdown();
            }
        }) { IsBackground = true };
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
        return done.Task;
    }

    private FanWindow BuildWindow(PopGroup group, PopAnchor anchor, long requested, long? launched, bool rehearsal)
    {
        var settings = PopSettings.Load(AppPaths.SettingsFile);
        return new(group, [.. group.Items.Select(IconFor)], settings,
            PopTheme.Current(settings.Theme), anchor, SystemParameters.ClientAreaAnimation, requested, _isShiftDown)
        {
            Launched = launched,
            IsRehearsal = rehearsal,
            SaveAdmin = (item, isAdmin) => SaveAdmin(group.Id, item, isAdmin),
        };
    }

    /// <summary>建立視窗並接好事件，還不顯示。</summary>
    /// <param name="running">FindRunningAsync 的結果；可以還沒查完，查完時小點才出現。</param>
    internal FanWindow CreateWindow(
        PopGroup group, PopAnchor anchor, long requested, long? launched, Task<IReadOnlyDictionary<PopItem, nint>> running)
    {
        var window = BuildWindow(group, anchor, requested, launched, rehearsal: false);
        window.ItemChosen += SwitchOrLaunch;
        window.StyleChosen += SaveStyle;
        window.SettingsRequested += () => SettingsRequested?.Invoke(group.Id);
        window.Dismissed += () => _gate.OnClosedByDeactivation(
            group.Id, anchor.Button.Contains(NativeMethods.CursorPosition()), Now);
        window.Closed += (_, _) =>
        {
            if (_window == window)
                _window = null;
            Release();
        };
        _window = window;
        Hold();
        ShowRunning(window, running);
        return window;
    }

    // async void：例外才會交給 DispatcherUnhandledException 記錄。
    private async void ShowRunning(FanWindow window, Task<IReadOnlyDictionary<PopItem, nint>> running)
    {
        var found = await running;
        // 之後改了設定檔會清掉暫存的身分，所以現在就交給視窗。
        window.SetElevatable(window.Group.Items.Where(i => _identities.TryGetValue(i, out var known) && known.CanRunAsAdmin).ToHashSet());
        window.SetRunning(found);
    }

    /// <summary>項目裡開著的 App，以及點它時要切換到的視窗。查詢失敗時當作都沒開，不丟例外。</summary>
    /// <param name="retry">上次沒查到的項目也重查。連不上的網路捷徑很慢，會拖慢整組的小點，所以展開時不重查。</param>
    internal async Task<IReadOnlyDictionary<PopItem, nint>> FindRunningAsync(
        IReadOnlyList<PopItem> items, bool retry = false, CancellationToken stop = default)
    {
        var running = new Dictionary<PopItem, nint>();
        try
        {
            // 等待期間可能會清掉暫存的身分，所以先留一份。
            var identities = new Dictionary<PopItem, AppIdentity>();
            foreach (var item in items)
            {
                // 要重查的仍留在暫存裡，重查途中展開群組時才有得用。
                if (_identities.TryGetValue(item, out var known) && !(retry && known.NotFound))
                    identities[item] = known;
            }
            var found = await _search([.. items.Distinct().Where(i => !identities.ContainsKey(i))], stop);
            foreach (var (item, identity) in found.Identities)
                identities[item] = _identities[item] = identity;
            foreach (var (item, identity) in identities)
            {
                if (WindowMatch.Choose(found.Windows, identity) is { } window)
                    running[item] = window.Handle;
            }
        }
        // 查詢會用到別的程式與 Windows 的元件，會丟出各種例外，無法逐一列出。
        catch (Exception ex)
        {
            ErrorLog.Write(ex);
        }
        return running;
    }

    private PopIcon IconFor(PopItem item)
    {
        if (!_icons.TryGetValue(item, out var icon))
            _icons[item] = icon = LoadIcon(item);
        return icon;
    }

    private static PopIcon LoadIcon(PopItem item)
    {
        var image = ShellIcon.Load(item);
        return new PopIcon(image, IconTone.IsPale(image));
    }

    private void SwitchOrLaunch(PopItem item, nint? window)
    {
        if (window is not { } open || !_switchTo(open))
            Launch(item);
    }

    private void Launch(PopItem item)
    {
        Hold();
        // 啟動時可能停在 UAC 視窗，放在別的執行緒收合動畫才不會卡住；ShellExecute 需要 STA。
        var thread = new Thread(() =>
        {
            var result = _launch(item);
            _dispatcher.BeginInvoke(() =>
            {
                if (result.Message is { } message)
                    _showMessage(message);
                Release();
            });
        });
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
    }

    internal void SaveStyle(PopStyle style)
    {
        try
        {
            PopSettings.SaveStyle(AppPaths.SettingsFile, style);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            _showMessage(Texts.Reload().StyleNotSaved(ex.Message));
        }
    }

    /// <summary>沒有存成時顯示原因並回 false。</summary>
    internal bool SaveAdmin(string groupId, PopItem item, bool isAdmin)
    {
        // 展開之後設定檔可能改過，所以重新讀，也重新找位置。
        var document = GroupDocument.Load(AppPaths.GroupsFile);
        var texts = Texts.Reload();
        if (document.Errors.Count > 0)
        {
            _showMessage(texts.NotSaved(document.Errors[0]));
            return false;
        }
        // 手寫的設定檔可以有重複的 App：先找還需要改的，再找名稱也相同的。
        var index = (document.Groups.FirstOrDefault(g => g.Id == groupId)?.Items ?? [])
            .Select((found, i) => (Item: found, Index: i))
            .Where(f => f.Item.AppId == item.AppId && f.Item.Path == item.Path)
            .OrderBy(f => f.Item.IsAdmin == isAdmin).ThenBy(f => f.Item.Name != item.Name)
            .Select(f => f.Index).DefaultIfEmpty(-1).First();
        var result = document.SetAdmin(groupId, index, isAdmin) ? document.Save() : new SaveResult(SaveStatus.ChangedElsewhere);
        switch (result.Status)
        {
            case SaveStatus.Saved or SaveStatus.Unchanged:
                return true;
            case SaveStatus.Failed:
                ErrorLog.Write(result.Error!);
                _showMessage(texts.NotSaved(result.Reason!));
                return false;
            default:
                _showMessage(texts.ChangedElsewhere);
                return false;
        }
    }

    private void Hold() => _busy++;

    private void Release()
    {
        if (--_busy == 0)
            Idle?.Invoke();
    }
}
