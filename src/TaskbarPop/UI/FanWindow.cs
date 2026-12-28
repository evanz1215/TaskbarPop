using System.Diagnostics;
using System.Diagnostics.CodeAnalysis;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Threading;
using TaskbarPop.Core;

namespace TaskbarPop.UI;

/// <summary>一個群組展開的視窗。收合後就關閉，下次展開是新的視窗。</summary>
internal sealed class FanWindow : Window
{
    private static readonly TimeSpan PollInterval = TimeSpan.FromMilliseconds(30);
    private const double NudgeSeconds = 0.1;
    private const int ShiftKey = 0x10;

    private enum Phase { Opening, Open, Closing }

    private readonly IReadOnlyList<PopIcon> _icons;
    private readonly PopTheme _theme;
    private readonly FanFrame _frame;
    private readonly PopAnchor _anchor;
    private readonly bool _animate;
    private readonly long _requested;
    private readonly Func<bool> _isShiftDown;
    private readonly TimeProvider? _clock;
    private readonly DispatcherTimer _poll;
    private readonly PressWatch _presses = new(NativeMethods.GetAsyncKeyState);
    private readonly List<FrameTrace> _traces = [];

    private FanView _view;
    private GroupMenu _menu;
    private PopSettings _settings;
    private IReadOnlyDictionary<PopItem, nint> _running = new Dictionary<PopItem, nint>();
    private IReadOnlySet<PopItem> _elevatable = new HashSet<PopItem>();
    // 展開之後才在選單改過的；項目本身要等下次展開才會更新。
    private readonly Dictionary<PopItem, bool> _adminChanges = [];
    private FanItem? _middlePressed;
    private Phase _phase;
    private bool _hadForeground;
    private WarmUp? _warmUp;
    private long _warmingSince;
    private bool _moving;
    private TimeSpan _startedAt;
    private TimeSpan _lastFrame;
    private long _lastFrameAt;

    /// <param name="requested">收到開啟要求時的 Stopwatch 時間，用來記錄開啟耗時。</param>
    /// <param name="isShiftDown">現在有沒有按住 Shift，測試用。</param>
    /// <param name="clock">停留提示用的時間，測試用。</param>
    public FanWindow(PopGroup group, IReadOnlyList<PopIcon> icons, PopSettings settings, PopTheme theme,
        PopAnchor anchor, bool animate, long requested, Func<bool>? isShiftDown = null, TimeProvider? clock = null)
    {
        _clock = clock;
        // 視窗不一定拿得到焦點，所以直接問按鍵現在的狀態。
        _isShiftDown = isShiftDown ?? (() => NativeMethods.GetAsyncKeyState(ShiftKey) < 0);
        (Group, _icons, _theme, _anchor, _animate, _requested) = (group, icons, theme, anchor, animate, requested);
        _frame = FanFrame.Compute(group.Items.Count, anchor);

        Title = $"TaskbarPop - {group.Name}";
        WindowStyle = WindowStyle.None;
        ResizeMode = ResizeMode.NoResize;
        AllowsTransparency = true;
        Background = Brushes.Transparent;
        Topmost = true;
        ShowInTaskbar = false;
        WindowStartupLocation = WindowStartupLocation.Manual;
        KeyboardNavigation.SetTabNavigation(this, KeyboardNavigationMode.Cycle);
        (_view, _menu) = Build(settings);

        _poll = new DispatcherTimer(DispatcherPriority.Input) { Interval = PollInterval };
        _poll.Tick += (_, _) => CheckOutside();
        ContentRendered += (_, _) =>
        {
            if (_animate && _phase == Phase.Opening)
                StartMoving("展開");
            else if (IsRehearsal)
                Collapse();
        };
    }

    public PopGroup Group { get; }

    /// <summary>使用者點擊後程序建立時的 Stopwatch 時間，用來記錄反應時間。</summary>
    public long? Launched { get; init; }

    /// <summary>預演：在螢幕外跑完展開與收合就關閉，不搶焦點，也不管滑鼠。</summary>
    public bool IsRehearsal { get; init; }

    /// <summary>收合有沒有走完；中途被關掉時是 false。</summary>
    public bool Finished { get; private set; }

    public bool IsCollapsing => _phase == Phase.Closing;

    /// <summary>把「永遠以系統管理員身分執行」存起來，沒有存成時回 false。</summary>
    public Func<PopItem, bool, bool> SaveAdmin { get; init; } = (_, _) => false;

    /// <summary>使用者選了 App，IsAdmin 是這一次要不要用系統管理員身分；第二個參數是要切換到的視窗，null 代表要啟動。</summary>
    public event Action<PopItem, nint?>? ItemChosen;

    public event Action<PopStyle>? StyleChosen;

    /// <summary>使用者在選單按了「設定…」。</summary>
    public event Action? SettingsRequested;

    /// <summary>因為使用者去點別的地方而收合。</summary>
    public event Action? Dismissed;

    public void Open()
    {
        var handle = new WindowInteropHelper(this).EnsureHandle();
        HwndSource.FromHwnd(handle).AddHook(OnMessage);
        NativeMethods.HideFromAltTab(handle);
        var pixels = IsRehearsal ? NativeMethods.OffScreen(_frame.Pixels) : _frame.Pixels;
        // 第一次移動可能跨到縮放不同的螢幕，WPF 會跟著改大小，所以再放一次。
        NativeMethods.Place(handle, pixels);
        NativeMethods.Place(handle, pixels);
        if (_animate)
        {
            _view.PoseOpening(0);
        }
        else
        {
            _phase = Phase.Open;
        }
        if (IsRehearsal)
        {
            // 清掉標題，輔助工具才不會把它當成真的展開。
            Title = "";
            ShowActivated = false;
            NativeMethods.PreventActivation(handle);
            Show();
            return;
        }
        Show();
        Activate();
        NativeMethods.SetForegroundWindow(handle);
        _poll.Start();
    }

    /// <summary>
    /// 開著的 App 與點它時要切換到的視窗，畫上小點。查詢可能比展開慢，隨時可以呼叫；已經在收合就不理會。
    /// </summary>
    public void SetRunning(IReadOnlyDictionary<PopItem, nint> running)
    {
        if (_phase == Phase.Closing)
            return;
        _running = running;
        MarkRunning(_view);
    }

    /// <summary>可以用系統管理員身分啟動的 App。隨時可以呼叫，下次打開選單時才用到。</summary>
    public void SetElevatable(IReadOnlySet<PopItem> items) => _elevatable = items;

    private void MarkRunning(FanView view)
    {
        foreach (var item in view.Items)
            item.IsRunning = _running.ContainsKey(item.Item);
        view.UpdateHint();
    }

    public void Collapse()
    {
        if (_phase == Phase.Closing)
            return;
        StopResponding();
        PlayClosing();
    }

    private void StopResponding()
    {
        _phase = Phase.Closing;
        _poll.Stop();
        _menu.IsOpen = false;
        _view.BeginClosing();
    }

    private void PlayClosing()
    {
        if (_animate)
            StartMoving("收合");
        else
            Finish();
    }

    private void Finish()
    {
        Finished = true;
        Close();
    }

    protected override void OnClosing(System.ComponentModel.CancelEventArgs e)
    {
        _phase = Phase.Closing;
        base.OnClosing(e);
    }

    protected override void OnClosed(EventArgs e)
    {
        _poll.Stop();
        _view.StopHovering();
        StopMoving();
        base.OnClosed(e);
    }

    protected override void OnDeactivated(EventArgs e)
    {
        base.OnDeactivated(e);
        if (!_menu.IsOpen)
            Dismiss();
    }

    protected override void OnPreviewMouseDown(MouseButtonEventArgs e)
    {
        base.OnPreviewMouseDown(e);
        _view.KeyboardMode = false;
        // 在視窗外放開時收不到通知，所以每次按下都重新算。
        _middlePressed = null;
    }

    protected override void OnPreviewKeyDown(KeyEventArgs e)
    {
        base.OnPreviewKeyDown(e);
        if (_phase == Phase.Closing)
        {
            e.Handled = true;
            return;
        }
        switch (e.Key)
        {
            case Key.Escape:
                Collapse();
                break;
            case Key.Left:
                _view.MoveFocus(-1);
                break;
            case Key.Right:
                _view.MoveFocus(1);
                break;
            case Key.Tab:
                _view.KeyboardMode = true;
                return;
            default:
                return;
        }
        e.Handled = true;
    }

    [MemberNotNull(nameof(_settings))]
    private (FanView, GroupMenu) Build(PopSettings settings)
    {
        _settings = settings;
        var view = new FanView(Group, _icons, settings, _theme, _frame, _animate, _clock);
        // 等選單收完再重畫，否則正在關閉的選單會失去它所屬的項目。
        var menu = PopMenu.Create(
            settings.Style, _theme, chosen => Dispatcher.BeginInvoke(() => ChangeStyle(chosen)), OpenSettings);
        foreach (var item in view.Items)
        {
            item.ContextMenu = menu;
            item.ContextMenuOpening += (_, _) => PrepareMenu(item.Item);
            item.Click += (_, _) => Choose(item.Item);
            item.MouseDown += (_, e) =>
            {
                if (e.ChangedButton == MouseButton.Middle)
                    _middlePressed = item;
            };
            item.MouseUp += (_, e) =>
            {
                if (e.ChangedButton == MouseButton.Middle)
                    ReleaseMiddle(item);
            };
        }
        MarkRunning(view);
        Content = view;
        return (view, menu);
    }

    /// <summary>選單由所有項目共用，顯示前依被按的項目決定最上面有哪幾項；直接點就會啟動的不需要「開新視窗」。</summary>
    internal void PrepareMenu(PopItem item)
    {
        _menu.OfferNewWindow(
            _settings.WhenRunning == RunningChoice.Switch && _running.ContainsKey(item) ? () => LaunchFromMenu(item, IsAdmin(item)) : null);
        var always = IsAdmin(item);
        // 設定檔可以手寫，已經是「永遠」的一定要能取消。
        if (always || _elevatable.Contains(item))
            // 等選單收完再存：沒有存成時會跳出訊息。
            _menu.OfferAdmin(always, () => LaunchFromMenu(item, true), chosen => Dispatcher.BeginInvoke(() => ChangeAdmin(item, chosen)));
        else
            _menu.OfferAdmin(false, null, null);
    }

    private bool IsAdmin(PopItem item) => _adminChanges.TryGetValue(item, out var changed) ? changed : item.IsAdmin;

    private void ChangeAdmin(PopItem item, bool isAdmin)
    {
        if (SaveAdmin(item, isAdmin))
            _adminChanges[item] = isAdmin;
    }

    private void LaunchFromMenu(PopItem item, bool isAdmin)
    {
        // 選單收起時視窗可能剛好因失焦先開始收合，使用者按的這一下仍然算數。
        if (_phase == Phase.Closing)
            ItemChosen?.Invoke(item with { IsAdmin = isAdmin }, null);
        else
            CollapseWith(item with { IsAdmin = isAdmin }, null);
    }

    private void Choose(PopItem item)
    {
        if (_phase == Phase.Closing)
            return;
        nint? window = _settings.WhenRunning == RunningChoice.Switch && !_isShiftDown() && _running.TryGetValue(item, out var found)
            ? found
            : null;
        CollapseWith(item with { IsAdmin = IsAdmin(item) }, window);
    }

    /// <summary>中鍵在同一個項目上按下又放開，就再啟動一次，不管有沒有開著。</summary>
    private void ReleaseMiddle(FanItem item)
    {
        var pressed = _middlePressed;
        _middlePressed = null;
        if (pressed == item && _phase != Phase.Closing)
            CollapseWith(item.Item with { IsAdmin = IsAdmin(item.Item) }, null);
    }

    private void CollapseWith(PopItem item, nint? window)
    {
        StopResponding();
        // 沒有動畫時 PlayClosing 會立刻關閉視窗，之後 Windows 就不允許切換到別的視窗，所以要先通知。
        ItemChosen?.Invoke(item, window);
        PlayClosing();
    }

    private void OpenSettings()
    {
        // 選單收起時視窗可能剛好因失焦先開始收合，使用者按的這一下仍然算數。
        Collapse();
        SettingsRequested?.Invoke();
    }

    private void ChangeStyle(PopStyle style)
    {
        if (style == _settings.Style)
            return;
        if (_phase != Phase.Closing)
        {
            var focused = _view.KeyboardMode ? _view.FocusedIndex : -1;
            StopMoving();
            _view.StopHovering();
            _phase = Phase.Open;
            (_view, _menu) = Build(_settings with { Style = style });
            if (focused >= 0)
            {
                _view.KeyboardMode = true;
                _view.Items[focused].Focus();
            }
            else
            {
                Focus();
            }
        }
        StyleChosen?.Invoke(style);
    }

    private void Dismiss()
    {
        if (_phase == Phase.Closing)
            return;
        Collapse();
        Dismissed?.Invoke();
    }

    /// <summary>
    /// 沒拿到焦點就不會收到失焦通知，要自己看滑鼠有沒有按在外面；
    /// 選單開著時略過的失焦也在這裡補上。
    /// </summary>
    private void CheckOutside()
    {
        var pressed = _presses.Poll();
        var foreground = NativeMethods.GetForegroundWindow();
        if (foreground == new WindowInteropHelper(this).Handle)
        {
            _hadForeground = true;
            return;
        }
        // 切換視窗的瞬間會沒有前景視窗，等下一次再判斷。
        if (_hadForeground && foreground != 0 && !_menu.IsOpen)
        {
            Dismiss();
            return;
        }
        if (!pressed)
            return;
        var cursor = NativeMethods.CursorPosition();
        if (!NativeMethods.IsOwnWindowAt(cursor))
            Dismiss();
    }

    private nint OnMessage(nint window, int message, nint wParam, nint lParam, ref bool handled)
    {
        // 底板的空白處和陰影也算「外面」；WPF 在那裡不會產生滑鼠事件，所以直接看視窗訊息。
        if (message is NativeMethods.LeftButtonDown or NativeMethods.RightButtonDown or NativeMethods.MiddleButtonDown
            && !_menu.IsOpen)
        {
            var point = new Point((short)(lParam & 0xFFFF) / _frame.Scale, (short)((lParam >> 16) & 0xFFFF) / _frame.Scale);
            if (!_view.IsOverItem(point))
                Collapse();
        }
        return 0;
    }

    private void StartMoving(string action)
    {
        FrameTrace? trace = null;
        if (FrameTrace.Enabled)
        {
            var opening = _phase == Phase.Opening;
            _traces.Add(trace = new FrameTrace($"{Group.Id} {_settings.Style} {_settings.Feel} {(IsRehearsal ? "預演" : "")}{action}",
                _anchor.Screen.RefreshMs, opening ? _requested : null, opening ? Launched : null));
        }
        if (_moving)
        {
            // 展開途中改成收合：畫面間隔已經穩定，接著上一格的時間算，才不會停頓。
            _startedAt = _lastFrame;
            trace?.Frame(_lastFrameAt);
            return;
        }
        if (_warmUp is null)
            CompositionTarget.Rendering += OnFrame;
        _warmUp = new WarmUp(_anchor.Screen.RefreshMs);
        _warmingSince = Stopwatch.GetTimestamp();
    }

    /// <summary>靜止時不接收畫面通知，否則 WPF 會一直重畫，閒置也耗 CPU。</summary>
    private void StopMoving()
    {
        CompositionTarget.Rendering -= OnFrame;
        _warmUp = null;
        _moving = false;
        // 寫檔會拖慢畫面，所以等動完才寫。
        foreach (var trace in _traces)
            trace.Save();
        _traces.Clear();
    }

    private void OnFrame(object? sender, EventArgs e)
    {
        var now = ((RenderingEventArgs)e).RenderingTime;
        // 同一格畫面可能會通知兩次。
        if (now == _lastFrame)
            return;
        var previous = _lastFrame;
        _lastFrame = now;
        _lastFrameAt = Stopwatch.GetTimestamp();
        var trace = _traces.Count > 0 ? _traces[^1] : null;

        if (_warmUp is { } warmUp)
        {
            var warmed = Stopwatch.GetElapsedTime(_warmingSince, _lastFrameAt).TotalMilliseconds;
            if (!warmUp.Frame(warmed))
            {
                _view.Nudge();
                return;
            }
            _view.EndNudging();
            _warmUp = null;
            _moving = true;
            // 從前一格起算，這一格就已經在動。
            _startedAt = previous;
            if (trace is not null)
                trace.WarmUpMs = warmed;
        }
        trace?.Frame(_lastFrameAt);

        var elapsed = (now - _startedAt).TotalSeconds;
        // 剛開始的幾格，項目還在視窗下緣外；畫面沒有變化時 WPF 會放慢更新，第三格就會停頓。
        if (_phase == Phase.Opening && elapsed < NudgeSeconds)
            _view.Nudge();
        else
            _view.EndNudging();
        if (_phase == Phase.Closing)
        {
            _view.PoseClosing(elapsed);
            if (elapsed >= PopSpring.CloseSeconds)
                Finish();
        }
        else
        {
            _view.PoseOpening(elapsed);
            if (elapsed >= PopSpring.OpenSeconds(_settings.Feel))
            {
                StopMoving();
                _phase = Phase.Open;
                if (IsRehearsal)
                    Collapse();
            }
        }
    }
}
