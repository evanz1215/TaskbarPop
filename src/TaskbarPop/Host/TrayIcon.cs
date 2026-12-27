using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Interop;
using TaskbarPop.Settings;
using TaskbarPop.UI;

namespace TaskbarPop.Host;

/// <summary>檔案總管管理的右下角圖示。每個動作都可能要等檔案總管，不能在 UI 執行緒呼叫。</summary>
internal interface ITrayShell
{
    /// <summary>已經有圖示，或檔案總管還沒準備好時回 false。</summary>
    bool Add();

    /// <summary>改用版本 4 的訊息格式；每次重新放圖示之後都要再設定。</summary>
    bool UseVersion4();

    void Delete();

    /// <summary>把鍵盤焦點還給通知區。</summary>
    void Focus();

    /// <summary>圖示的位置，實體像素；查不到時是 null。</summary>
    Rect? Bounds();
}

/// <summary>右下角的圖示。只在 UI 執行緒使用。</summary>
internal sealed class TrayIcon
{
    public const int CallbackMessage = NativeMethods.FirstOwnMessage + 1;
    public const int MaxAttempts = 30;

    // 版本 4 的 NIN_SELECT 與 NIN_KEYSELECT：左鍵點選，以及用鍵盤選取。
    private const int Selected = 0x400;
    private const int KeySelected = 0x401;
    private const int Popup = unchecked((int)0x80000000);
    private const int ToolWindow = 0x80;

    private static readonly TimeSpan RetryDelay = TimeSpan.FromSeconds(2);
    private static readonly TimeSpan RemoveTimeout = TimeSpan.FromSeconds(1);

    private readonly HwndSource _window;
    private readonly ITrayShell _shell;
    private readonly Func<Action, Task> _run;
    private readonly TimeProvider _clock;
    private readonly int _taskbarCreated = NativeMethods.RegisterWindowMessage("TaskbarCreated");
    private CancellationTokenSource _placing = new();
    private ContextMenu? _menu;
    private bool _removed;

    /// <param name="shell">由隱藏視窗的代碼建立；測試時換成假的，才不會動到使用者的工作列。</param>
    /// <param name="run">照順序在背景執行。</param>
    public TrayIcon(Func<nint, ITrayShell>? shell = null, Func<Action, Task>? run = null, TimeProvider? clock = null)
    {
        // 純訊息視窗收不到 TaskbarCreated，所以是一般視窗，只是不顯示。
        _window = new HwndSource(new HwndSourceParameters("TaskbarPop.Tray", 0, 0)
        {
            WindowStyle = Popup,
            ExtendedWindowStyle = ToolWindow,
        })
        { RootVisual = new Border() };
        _window.AddHook(OnMessage);
        _shell = shell is null ? new TrayShell(_window.Handle) : shell(_window.Handle);
        _run = run ?? RunInBackground();
        _clock = clock ?? TimeProvider.System;
    }

    public event Action? SettingsRequested;

    /// <summary>參數是圖示送來的位置，實體像素。</summary>
    public event Action<Point>? MenuRequested;

    public nint Handle => _window.Handle;

    /// <summary>放上圖示，已經有的會先移除；失敗時自己再試。</summary>
    public async void Place()
    {
        _placing.Cancel();
        if (_removed)
            return;
        var stop = (_placing = new CancellationTokenSource()).Token;
        for (var attempt = 1; ; attempt++)
        {
            var placed = false;
            await _run(() => placed = Put());
            if (placed || attempt == MaxAttempts)
                return;
            await Task.Delay(RetryDelay, _clock, stop)
                .ConfigureAwait(ConfigureAwaitOptions.SuppressThrowing | ConfigureAwaitOptions.ContinueOnCapturedContext);
            if (stop.IsCancellationRequested)
                return;
        }
    }

    /// <summary>移除圖示，之後不會再放。檔案總管沒有回應時最多等 1 秒。</summary>
    public async Task RemoveAsync()
    {
        _removed = true;
        _placing.Cancel();
        try
        {
            // 照順序執行，所以正在放的圖示也會被移除。
            await _run(_shell.Delete).WaitAsync(RemoveTimeout, _clock);
        }
        catch (TimeoutException)
        {
        }
    }

    /// <summary>在滑鼠旁邊打開選單；用鍵盤打開時在圖示旁邊。</summary>
    /// <param name="anchor">MenuRequested 的位置。</param>
    public async void ShowMenu(ContextMenu menu, Point anchor)
    {
        Rect? icon = null;
        await _run(() => icon = _shell.Bounds());
        if (_removed)
            return;
        if (_menu is { } open)
            open.IsOpen = false;

        // 選單跟著隱藏視窗的位置，不用自己換算每個螢幕的縮放。
        var at = MenuPosition(NativeMethods.CursorPosition(), anchor, icon);
        NativeMethods.Place(_window.Handle, new Int32Rect((int)at.X, (int)at.Y, 0, 0));
        // 不是前景視窗就收不到 Esc，點別處時也不會收起。
        NativeMethods.SetForegroundWindow(_window.Handle);
        var escaped = false;
        menu.PreviewKeyDown += (_, e) => escaped |= e.Key == Key.Escape;
        menu.Closed += (_, _) =>
        {
            if (_menu == menu)
                _menu = null;
            if (escaped)
                _ = _run(_shell.Focus);
        };
        menu.PlacementTarget = (UIElement)_window.RootVisual;
        menu.Placement = PlacementMode.RelativePoint;
        _menu = menu;
        menu.IsOpen = true;
    }

    /// <summary>用鍵盤打開時，圖示送來的是圖示的位置，滑鼠則在別的地方。</summary>
    internal static Point MenuPosition(Point cursor, Point anchor, Rect? icon) =>
        icon is { } bounds && bounds.Contains(anchor) && !bounds.Contains(cursor) ? bounds.TopLeft : cursor;

    private bool Put()
    {
        // 檔案總管太慢時，回報失敗的圖示其實可能已經放上去了，所以每次都先移除。
        _shell.Delete();
        if (!_shell.Add())
            return false;
        if (_shell.UseVersion4())
            return true;
        _shell.Delete();
        return false;
    }

    private nint OnMessage(nint window, int message, nint wParam, nint lParam, ref bool handled)
    {
        if (message == _taskbarCreated)
        {
            Place();
        }
        else if (message == NativeMethods.ActivateApp && wParam == 0)
        {
            if (_menu is { } open)
                open.IsOpen = false;
        }
        else if (message == CallbackMessage)
        {
            handled = true;
            switch (LowWord(lParam))
            {
                case Selected or KeySelected:
                    SettingsRequested?.Invoke();
                    break;
                case NativeMethods.ContextMenu:
                    // 座標可能是負的：螢幕在主螢幕的左邊或上面。
                    MenuRequested?.Invoke(new Point((short)LowWord(wParam), (short)LowWord(wParam >> 16)));
                    break;
            }
        }
        return 0;
    }

    private static int LowWord(nint value) => (int)(value & 0xFFFF);

    private static Func<Action, Task> RunInBackground()
    {
        var thread = new StaThread("TaskbarPop 右下角圖示");
        return work => thread.Run(() =>
        {
            work();
            return true;
        });
    }
}

/// <summary>真的檔案總管。圖示用視窗加編號辨識，不用 GUID：GUID 會綁定執行檔的路徑。</summary>
internal sealed class TrayShell(nint window) : ITrayShell
{
    private const uint Id = 1;
    private const uint Version = 4;

    public bool Add()
    {
        var icon = NativeMethods.LoadSmallIcon(Environment.ProcessPath!);
        if (icon == 0)
            return false;
        try
        {
            var data = Data();
            (data.Fields, data.CallbackMessage, data.Icon, data.Tip) =
                (NativeMethods.TrayFields, TrayIcon.CallbackMessage, icon, "TaskbarPop");
            return NativeMethods.Shell_NotifyIcon(NativeMethods.TrayAdd, ref data);
        }
        finally
        {
            // 檔案總管留的是自己的一份。
            NativeMethods.DestroyIcon(icon);
        }
    }

    public bool UseVersion4()
    {
        var data = Data();
        data.Version = Version;
        return NativeMethods.Shell_NotifyIcon(NativeMethods.TraySetVersion, ref data);
    }

    public void Delete() => Send(NativeMethods.TrayDelete);

    public void Focus() => Send(NativeMethods.TraySetFocus);

    public Rect? Bounds() => NativeMethods.TrayIconRect(window, Id);

    private void Send(uint message)
    {
        var data = Data();
        NativeMethods.Shell_NotifyIcon(message, ref data);
    }

    private NativeMethods.TrayIconData Data() =>
        new() { Size = Marshal.SizeOf<NativeMethods.TrayIconData>(), Window = window, Id = Id };
}
