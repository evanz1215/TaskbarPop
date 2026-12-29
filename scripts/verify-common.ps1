# verify.ps1 與 verify-settings.ps1 共用的部分，用 . 載入。呼叫的人要先設定 $Exe、$temp、$trace 與 $script:failed。

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms, System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class PopVerify {
    [StructLayout(LayoutKind.Sequential)] struct Mouse { public int X, Y; public uint Data, Flags, Time; public IntPtr Extra; }
    [StructLayout(LayoutKind.Sequential)] struct Input { public int Type; public Mouse Mouse; }
    [DllImport("user32.dll")] static extern uint SendInput(uint count, Input[] inputs, int size);
    [DllImport("user32.dll")] static extern int GetSystemMetrics(int index);
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(long point);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr value);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern IntPtr OpenInputDesktop(uint flags, bool inherit, uint access);
    [DllImport("user32.dll")] static extern bool CloseDesktop(IntPtr desktop);
    [DllImport("user32.dll")] static extern IntPtr GetThreadDesktop(uint thread);
    [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool GetUserObjectInformation(IntPtr handle, int index, System.Text.StringBuilder text, int size, IntPtr needed);
    static string NameOf(IntPtr desktop) { var name = new System.Text.StringBuilder(256); GetUserObjectInformation(desktop, 2, name, 512, IntPtr.Zero); return name.ToString(); }
    // 只有在使用者看得到的桌面上才送按鍵與滑鼠，否則會送到使用者正在用的程式。
    public static bool OnScreen() {
        IntPtr input = OpenInputDesktop(0, false, 1);
        if (input == IntPtr.Zero) return false;
        try { return NameOf(input) == NameOf(GetThreadDesktop(GetCurrentThreadId())); } finally { CloseDesktop(input); }
    }
    public static void Key(byte key, byte scan, uint flags) { if (OnScreen()) keybd_event(key, scan, flags, UIntPtr.Zero); }
    public static void SetCursor(int x, int y) { if (OnScreen()) SetCursorPos(x, y); }
    // Windows 的選單：打勾的狀態向它的視窗問，選項目用送給它的訊息，不受滑鼠影響。
    [DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll")] static extern uint GetMenuState(IntPtr menu, uint item, uint flags);
    [DllImport("user32.dll")] static extern int GetMenuItemCount(IntPtr menu);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetMenuString(IntPtr menu, uint item, System.Text.StringBuilder text, int size, uint flags);
    static int Position(IntPtr menu, string name) {
        for (int i = GetMenuItemCount(menu) - 1; i >= 0; i--) {
            var text = new System.Text.StringBuilder(256); GetMenuString(menu, (uint)i, text, text.Capacity, 0x400);
            if (text.ToString().Split('\t')[0] == name) return i;
        }
        return -1;
    }
    public static bool MenuChecked(IntPtr window, string name) {
        IntPtr menu = SendMessage(window, 0x1E1, IntPtr.Zero, IntPtr.Zero);
        int at = Position(menu, name);
        return at >= 0 && (GetMenuState(menu, (uint)at, 0x400) & 8) != 0;
    }
    public static bool MenuChoose(IntPtr window, string name) {
        int at = Position(SendMessage(window, 0x1E1, IntPtr.Zero, IntPtr.Zero), name);
        if (at < 0) return false;
        SendMessage(window, 0x1E5, new IntPtr(at), IntPtr.Zero);
        PostMessage(window, 0x100, new IntPtr(13), IntPtr.Zero);
        return true;
    }
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] static extern bool ShowWindowAsync(IntPtr window, int command);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr window);
    // 7 是最小化，而且不讓別的視窗變成前景。
    public static bool Minimize(IntPtr window) { return ShowWindowAsync(window, 7); }
    // 以隱藏方式啟動的程序，第一次 ShowWindow 會被啟動設定換成隱藏；SetWindowPos 不受影響。
    public static bool Reveal(IntPtr window) { return SetWindowPos(window, new IntPtr(-1), 0, 0, 0, 0, 0x1 | 0x2 | 0x10 | 0x40); }
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr window, System.Text.StringBuilder name, int size);
    public static string Describe(IntPtr window) {
        uint process; GetWindowThreadProcessId(window, out process);
        var name = new System.Text.StringBuilder(256); GetClassName(window, name, name.Capacity);
        return "程序 " + process + "，類別 " + name;
    }
    public static IntPtr WindowAt(int x, int y) { return WindowFromPoint(((long)y << 32) | (uint)x); }
    public static int ProcessAt(int x, int y) { uint process; GetWindowThreadProcessId(WindowAt(x, y), out process); return (int)process; }
    [StructLayout(LayoutKind.Sequential)] struct LastInput { public uint Size, Time; }
    [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref LastInput info);
    public static double IdleSeconds() {
        var info = new LastInput { Size = 8 }; GetLastInputInfo(ref info);
        return unchecked((uint)Environment.TickCount - info.Time) / 1000.0;
    }
    // 2 全螢幕程式、3 全螢幕遊戲、4 簡報模式；用手把玩遊戲或看影片時沒有鍵盤滑鼠輸入，只看閒置會誤判。
    [DllImport("shell32.dll", PreserveSig = false)] static extern void SHQueryUserNotificationState(out int state);
    public static bool FullScreen() { int state; SHQueryUserNotificationState(out state); return state >= 2 && state <= 4; }
    // 移動和點擊一次送出，中間不會插進使用者的滑鼠動作，才不會點到別的地方。
    public static void Click(int x, int y) { Send(x, y, 0x2, 0x4); }
    public static void RightClick(int x, int y) { Send(x, y, 0x8, 0x10); }
    public static void MiddleClick(int x, int y) { Send(x, y, 0x20, 0x40); }
    public static void MoveTo(int x, int y) { Send(x, y); }
    static void Send(int x, int y, params uint[] buttons) {
        if (!OnScreen()) return;
        const uint Absolute = 0x1 | 0x4000 | 0x8000;
        int left = GetSystemMetrics(76), top = GetSystemMetrics(77), width = GetSystemMetrics(78), height = GetSystemMetrics(79);
        int px = (int)(((x - left) * 65535L + width / 2) / (width - 1)), py = (int)(((y - top) * 65535L + height / 2) / (height - 1));
        var inputs = new Input[buttons.Length + 1];
        for (int i = 0; i < inputs.Length; i++) inputs[i].Mouse = new Mouse { X = px, Y = py, Flags = Absolute | (i == 0 ? 0 : buttons[i - 1]) };
        SendInput((uint)inputs.Length, inputs, Marshal.SizeOf(typeof(Input)));
    }
    // 看得到的範圍，不含系統留給拖曳用的透明邊。
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr window, int attribute, int[] value, int size);
    public static int[] Bounds(IntPtr window) { var r = new int[4]; DwmGetWindowAttribute(window, 9, r, 16); return r; }
    [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr window);
    public static double Scale(IntPtr window) { return GetDpiForWindow(window) / 96.0; }
    // 按住滑鼠往下拖一段距離再放開。
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, int x, int y, uint data, UIntPtr extra);
    public static void Drag(int x, int y, int distance) {
        if (!OnScreen()) return;
        SetCursorPos(x, y); System.Threading.Thread.Sleep(50);
        mouse_event(0x2, 0, 0, 0, UIntPtr.Zero);
        for (int i = 1; i <= 5; i++) { SetCursorPos(x, y + distance * i / 5); System.Threading.Thread.Sleep(30); }
        mouse_event(0x4, 0, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(50);
    }
    // 右下角的圖示由隱藏視窗加編號辨識。只找指定的程序，使用者正在用的那一份不算。
    delegate bool WindowCallback(IntPtr window, IntPtr value);
    [DllImport("user32.dll")] static extern bool EnumWindows(WindowCallback callback, IntPtr value);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string type, string text);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr window, System.Text.StringBuilder text, int size);
    static IntPtr Find(int process, string type, bool visible) {
        var found = IntPtr.Zero;
        EnumWindows((window, value) => {
            uint id; GetWindowThreadProcessId(window, out id);
            if (id != process || visible && !IsWindowVisible(window)) return true;
            var name = new System.Text.StringBuilder(64); GetClassName(window, name, name.Capacity);
            if (name.ToString() == type) found = window;
            return found == IntPtr.Zero;
        }, IntPtr.Zero);
        return found;
    }
    // 這些視窗由前到後的順序；TaskbarPop 列視窗用的也是 EnumWindows。
    public static long[] FrontToBack(long[] windows) {
        var found = new System.Collections.Generic.List<long>();
        EnumWindows((window, value) => {
            if (Array.IndexOf(windows, window.ToInt64()) >= 0) found.Add(window.ToInt64());
            return true;
        }, IntPtr.Zero);
        return found.ToArray();
    }
    public static IntPtr TrayWindow(int process) { return Find(process, "TaskbarPop.Tray", false); }
    public static IntPtr MenuWindow(int process) { return Find(process, "#32768", true); }
    public static string[] MenuNames(IntPtr window) {
        IntPtr menu = SendMessage(window, 0x1E1, IntPtr.Zero, IntPtr.Zero);
        var names = new System.Collections.Generic.List<string>();
        for (int i = 0; i < GetMenuItemCount(menu); i++) {
            var text = new System.Text.StringBuilder(256); GetMenuString(menu, (uint)i, text, text.Capacity, 0x400);
            if (text.Length > 0) names.Add(text.ToString().Split('\t')[0]);
        }
        return names.ToArray();
    }
    // 訊息視窗的內容；沒有出現時是 null。
    public static string Message(int process) {
        IntPtr window = Find(process, "#32770", true), part = IntPtr.Zero;
        if (window == IntPtr.Zero) return null;
        var all = "";
        while ((part = FindWindowEx(window, part, "Static", null)) != IntPtr.Zero) {
            var text = new System.Text.StringBuilder(4096); GetWindowText(part, text, text.Capacity);
            all += text;
        }
        return all;
    }
    public static void CloseMessage(int process) { PostMessage(Find(process, "#32770", true), 0x10, IntPtr.Zero, IntPtr.Zero); }
    [StructLayout(LayoutKind.Sequential)] struct IconId { public int Size; public IntPtr Window; public uint Id; public Guid Guid; }
    [DllImport("shell32.dll")] static extern int Shell_NotifyIconGetRect(ref IconId icon, int[] rect);
    // 程式結束而沒有移除圖示時，檔案總管仍然查得到，所以殘留的圖示也算有。
    public static bool HasIcon(IntPtr window) {
        var icon = new IconId { Size = Marshal.SizeOf(typeof(IconId)), Window = window, Id = 1 };
        return Shell_NotifyIconGetRect(ref icon, new int[4]) == 0;
    }
    // 和檔案總管送來的訊息相同，不用去點使用者的工作列。
    public static void TellIcon(IntPtr window, int notification) { PostMessage(window, 0x8001, IntPtr.Zero, new IntPtr((1 << 16) | notification)); }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern uint RegisterWindowMessage(string name);
    public static void TellTaskbarCreated(IntPtr window) { PostMessage(window, RegisterWindowMessage("TaskbarCreated"), IntPtr.Zero, IntPtr.Zero); }
    // 刪除時只看大小、視窗與編號，其餘欄位留空；64 位元的 NOTIFYICONDATAW 是 976 個位元組。
    [DllImport("shell32.dll", EntryPoint = "Shell_NotifyIconW")] static extern bool NotifyIcon(uint message, byte[] data);
    public static void DeleteIcon(IntPtr window) {
        var data = new byte[976];
        BitConverter.GetBytes(data.Length).CopyTo(data, 0);
        BitConverter.GetBytes(window.ToInt64()).CopyTo(data, 8);
        BitConverter.GetBytes(1).CopyTo(data, 16);
        NotifyIcon(2, data);
    }
    // 關掉打開中的選單，和按 Esc 相同。
    public static void CloseMenu(IntPtr window) { PostMessage(window, 0x100, new IntPtr(27), IntPtr.Zero); }
}
'@
$null = [PopVerify]::SetThreadDpiAwarenessContext([IntPtr]-4)

function Check([string]$name, [bool]$ok, [string]$detail = '') {
    if (-not $ok) { $script:failed++ }
    Write-Host ("{0} {1} {2}" -f $(if ($ok) { '[通過]' } else { '[失敗]' }), $name, $detail)
}
function Wait-Until([scriptblock]$condition, [int]$ms = 5000) {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    while ($watch.ElapsedMilliseconds -lt $ms) {
        if (& $condition) { return $true }
        Start-Sleep -Milliseconds 15
    }
    $false
}
# 真的開始功能表裡的檔名與雜湊；用暫存資料夾執行時完全不能碰它。
function Get-StartMenu {
    $folder = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\TaskbarPop'
    if (-not (Test-Path $folder)) { return '沒有這個資料夾' }
    @(Get-ChildItem $folder -Recurse -Force -File | Sort-Object FullName | ForEach-Object { "$($_.FullName) $((Get-FileHash $_.FullName).Hash)" }) -join "`n"
}
function Start-Pop([string[]]$arguments) { Start-Process $Exe -ArgumentList $arguments -PassThru }
function Get-Resident { @(Get-Process TaskbarPop -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $Exe }) }
function Get-SettingsProcess { @(Get-Process TaskbarPopSettings -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq (Join-Path (Split-Path $Exe) 'TaskbarPopSettings.exe') }) }
# 選單是 Windows 原生的，直接向它問。沒有開著時，視窗是 0、項目是空的。
function Get-Menu { $resident = @(Get-Resident)[0]; if ($resident) { [PopVerify]::MenuWindow($resident.Id) } else { [IntPtr]::Zero } }
function Get-MenuItems { $menu = Get-Menu; if ($menu -ne [IntPtr]::Zero) { [PopVerify]::MenuNames($menu) } }
function Select-MenuItem([string]$name) { $menu = Get-Menu; $menu -ne [IntPtr]::Zero -and [PopVerify]::MenuChoose($menu, $name) }
function Wait-Idle {
    Write-Host '等電腦閒置 10 秒、前景也不是全螢幕程式（最多等 5 分鐘）'
    if ([PopVerify]::OnScreen() -and -not (Wait-Until { [PopVerify]::IdleSeconds() -ge 10 -and -not [PopVerify]::FullScreen() } 300000)) {
        Write-Host '有人在用電腦，這次沒有執行檢查。'
        exit 2
    }
}
