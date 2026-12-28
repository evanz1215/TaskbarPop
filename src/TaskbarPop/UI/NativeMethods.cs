using System.Runtime.InteropServices;
using System.Windows;
using Microsoft.Win32.SafeHandles;

namespace TaskbarPop.UI;

/// <summary>螢幕資訊，座標都是實體像素。</summary>
internal sealed record ScreenInfo(Rect Bounds, Rect Work, double Scale, double RefreshMs);

internal static class NativeMethods
{
    public const int LeftButtonDown = 0x201;
    public const int RightButtonDown = 0x204;
    public const int MiddleButtonDown = 0x207;
    public const int ContextMenu = 0x7B;
    public const int ActivateApp = 0x1C;
    /// <summary>WM_APP：從這裡開始的訊息編號由程式自己使用。</summary>
    public const int FirstOwnMessage = 0x8000;

    public const uint TrayAdd = 0;
    public const uint TrayDelete = 2;
    /// <summary>NIM_SETFOCUS：把焦點還給通知區。</summary>
    public const uint TraySetFocus = 3;
    public const uint TraySetVersion = 4;
    /// <summary>NIF_MESSAGE、NIF_ICON、NIF_TIP 與 NIF_SHOWTIP；版本 4 沒有最後一個就不顯示提示文字。</summary>
    public const uint TrayFields = 0x1 | 0x2 | 0x4 | 0x80;

    /// <summary>建立或刪除下一層的機碼。</summary>
    public const uint NotifySubkeys = 0x1;
    /// <summary>機碼的值變動。</summary>
    public const uint NotifyValues = 0x4;
    /// <summary>登記的執行緒結束後仍然有效。</summary>
    public const uint NotifyThreadAgnostic = 0x10000000;
    /// <summary>ERROR_KEY_DELETED：打開之後，機碼被刪掉了。</summary>
    public const int KeyDeleted = 1018;

    private const int NearestMonitor = 2;
    private const int CurrentSettings = -1;
    private const int ExtendedStyle = -20;
    private const int ToolWindow = 0x80;
    private const int NoActivate = 0x08000000;
    private const int VirtualScreenLeft = 76;
    private const int SmallIconWidth = 49;
    private const uint NoZOrderNoActivate = 0x4 | 0x10;

    public static Point CursorPosition()
    {
        GetCursorPos(out var point);
        return new Point(point.X, point.Y);
    }

    public static ScreenInfo ScreenAt(Point point)
    {
        var monitor = MonitorFromPoint(new NativePoint { X = (int)point.X, Y = (int)point.Y }, NearestMonitor);
        var info = new MonitorInfo { Size = Marshal.SizeOf<MonitorInfo>() };
        GetMonitorInfo(monitor, ref info);
        var scale = GetDpiForMonitor(monitor, 0, out var dpi, out _) == 0 ? dpi / 96.0 : 1;
        var mode = new DeviceMode { Size = (short)Marshal.SizeOf<DeviceMode>() };
        // 0 和 1 代表「硬體預設」，不是真的頻率。
        var hertz = EnumDisplaySettings(info.Device, CurrentSettings, ref mode) && mode.Frequency > 1 ? mode.Frequency : 60;
        return new ScreenInfo(ToRect(info.Bounds), ToRect(info.Work), scale, 1000.0 / hertz);
    }

    /// <summary>滑鼠下方是不是這個程式自己的視窗，例如右鍵選單。</summary>
    public static bool IsOwnWindowAt(Point point)
    {
        var window = WindowFromPoint(new NativePoint { X = (int)point.X, Y = (int)point.Y });
        GetWindowThreadProcessId(window, out var process);
        return process == Environment.ProcessId;
    }

    public static void Place(nint window, Int32Rect pixels) =>
        SetWindowPos(window, 0, pixels.X, pixels.Y, pixels.Width, pixels.Height, NoZOrderNoActivate);

    public static void HideFromAltTab(nint window) =>
        SetWindowLongPtr(window, ExtendedStyle, GetWindowLongPtr(window, ExtendedStyle) | ToolWindow);

    public static void PreventActivation(nint window) =>
        SetWindowLongPtr(window, ExtendedStyle, GetWindowLongPtr(window, ExtendedStyle) | NoActivate);

    /// <summary>標題列用深色或淺色。這個屬性要 Windows 10 2004 以上。</summary>
    public static void UseDarkTitleBar(nint window, bool dark)
    {
        const int immersiveDarkMode = 20;
        const int nonClientActivate = 0x86;
        var value = dark ? 1 : 0;
        if (DwmSetWindowAttribute(window, immersiveDarkMode, ref value, sizeof(int)) != 0)
            return;
        // Windows 10 要等標題列的狀態改變才會重畫，所以換過去再換回來。
        var active = GetForegroundWindow() == window;
        SendMessage(window, nonClientActivate, active ? 0 : 1, 0);
        SendMessage(window, nonClientActivate, active ? 1 : 0, 0);
    }

    /// <summary>移到所有螢幕的左邊，大小不變。</summary>
    public static Int32Rect OffScreen(Int32Rect pixels) =>
        new(GetSystemMetrics(VirtualScreenLeft) - pixels.Width, pixels.Y, pixels.Width, pixels.Height);

    /// <summary>從執行檔取出主螢幕縮放下的小圖示；用完要 DestroyIcon，取不到時是 0。</summary>
    public static nint LoadSmallIcon(string exe)
    {
        // 主螢幕的左上角一定是 (0,0)。GetSystemMetrics 只知道程式啟動時的縮放，所以自己查。
        var dpi = (uint)Math.Round(ScreenAt(default).Scale * 96);
        var size = GetSystemMetricsForDpi(SmallIconWidth, dpi);
        var icons = new nint[1];
        return PrivateExtractIcons(exe, 0, size, size, icons, null, 1, 0) == 1 ? icons[0] : 0;
    }

    /// <summary>右下角圖示的位置；查不到時是 null。</summary>
    public static Rect? TrayIconRect(nint window, uint id)
    {
        var identifier = new TrayIconIdentifier { Size = Marshal.SizeOf<TrayIconIdentifier>(), Window = window, Id = id };
        return Shell_NotifyIconGetRect(ref identifier, out var rect) == 0 ? ToRect(rect) : null;
    }

    [DllImport("user32.dll")]
    public static extern short GetAsyncKeyState(int key);

    [DllImport("shell32.dll", CharSet = CharSet.Unicode, EntryPoint = "Shell_NotifyIconW")]
    public static extern bool Shell_NotifyIcon(uint message, ref TrayIconData data);

    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "RegisterWindowMessageW")]
    public static extern int RegisterWindowMessage(string name);

    [DllImport("user32.dll")]
    public static extern bool DestroyIcon(nint icon);

    [DllImport("user32.dll")]
    public static extern nint GetForegroundWindow();

    [DllImport("user32.dll")]
    public static extern bool SetForegroundWindow(nint window);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern nint FindWindowEx(nint parent, nint after, string className, string? title);

    /// <returns>錯誤碼，0 是成功。</returns>
    [DllImport("advapi32.dll")]
    public static extern int RegNotifyChangeKeyValue(
        SafeRegistryHandle key, bool watchSubtree, uint filter, SafeWaitHandle signal, bool asynchronous);

    /// <summary>NOTIFYICONDATAW。</summary>
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    public struct TrayIconData
    {
        public int Size;
        public nint Window;
        public uint Id;
        public uint Fields;
        public int CallbackMessage;
        public nint Icon;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)]
        public string Tip;
        public uint State;
        public uint StateMask;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)]
        public string Info;
        public uint Version;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)]
        public string InfoTitle;
        public uint InfoFlags;
        public Guid Guid;
        public nint BalloonIcon;
    }

    private static Rect ToRect(NativeRect r) => new(r.Left, r.Top, r.Right - r.Left, r.Bottom - r.Top);

    [StructLayout(LayoutKind.Sequential)]
    private struct NativePoint
    {
        public int X;
        public int Y;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeRect
    {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct MonitorInfo
    {
        public int Size;
        public NativeRect Bounds;
        public NativeRect Work;
        public int Flags;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)]
        public string Device;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct TrayIconIdentifier
    {
        public int Size;
        public nint Window;
        public uint Id;
        public Guid Guid;
    }

    /// <summary>DEVMODEW，只宣告用得到的欄位名稱，其餘以保留空間帶過。</summary>
    [StructLayout(LayoutKind.Explicit, Size = 220)]
    private struct DeviceMode
    {
        [FieldOffset(68)] public short Size;
        [FieldOffset(184)] public int Frequency;
    }

    [DllImport("dwmapi.dll")]
    private static extern int DwmSetWindowAttribute(nint window, int attribute, ref int value, int size);

    [DllImport("user32.dll", EntryPoint = "SendMessageW")]
    private static extern nint SendMessage(nint window, int message, nint first, nint second);

    [DllImport("user32.dll")]
    private static extern int GetSystemMetrics(int index);

    [DllImport("user32.dll")]
    private static extern int GetSystemMetricsForDpi(int index, uint dpi);

    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "PrivateExtractIconsW")]
    private static extern uint PrivateExtractIcons(
        string file, int index, int width, int height, [Out] nint[] icons, [Out] uint[]? ids, uint count, uint flags);

    [DllImport("shell32.dll")]
    private static extern int Shell_NotifyIconGetRect(ref TrayIconIdentifier identifier, out NativeRect rect);

    [DllImport("user32.dll")]
    private static extern bool GetCursorPos(out NativePoint point);

    [DllImport("user32.dll")]
    private static extern nint MonitorFromPoint(NativePoint point, int flags);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern bool GetMonitorInfo(nint monitor, ref MonitorInfo info);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern bool EnumDisplaySettings(string device, int mode, ref DeviceMode settings);

    [DllImport("shcore.dll")]
    private static extern int GetDpiForMonitor(nint monitor, int type, out uint x, out uint y);

    [DllImport("user32.dll")]
    private static extern nint WindowFromPoint(NativePoint point);

    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(nint window, out int process);

    [DllImport("user32.dll")]
    private static extern bool SetWindowPos(nint window, nint after, int x, int y, int width, int height, uint flags);

    [DllImport("user32.dll")]
    private static extern nint GetWindowLongPtr(nint window, int index);

    [DllImport("user32.dll")]
    private static extern nint SetWindowLongPtr(nint window, int index, nint value);
}
