<#
.SYNOPSIS
用暫存設定檔實際操作設定視窗與背景啟動：先量 --background 之後第一次點擊的反應時間，再檢查打開設定視窗的各個入口、--exit、三個頁面的操作、三種主題的實際顏色，設定視窗開著時展開的流暢度、右下角的圖示，以及換語言。約需三分鐘，過程中右下角會暫時多一個 TaskbarPop 圖示。過程中請不要動滑鼠和鍵盤。等電腦閒置 10 秒、前景也不是全螢幕程式才開始；等 5 分鐘還等不到就不執行，用結束代碼 2 離開（檢查有失敗是 1）。
.PARAMETER Exe
要檢查的 TaskbarPop.exe。
.PARAMETER Screenshots
設定視窗的截圖要存到哪個資料夾；不填就不截圖。
.PARAMETER BackgroundOnly
只檢查右下角的圖示會不會出現、重新放上與消失，約需十秒。不開視窗、不碰前景，所以不等電腦閒置，執行時可以照常用電腦。
.PARAMETER LanguageOnly
只檢查換語言。會打開視窗、搶走前景，所以和完整執行一樣要等電腦閒置，等不到用結束代碼 2 離開。
#>
param(
    [string]$Exe = (Join-Path $PSScriptRoot '..\src\TaskbarPop\bin\Release\net10.0-windows\TaskbarPop.exe'),
    [string]$Screenshots,
    [switch]$BackgroundOnly,
    [switch]$LanguageOnly
)

$ErrorActionPreference = 'Stop'
if ($BackgroundOnly -and $LanguageOnly) { throw '-BackgroundOnly 和 -LanguageOnly 只能選一個。' }
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Threading;
using System.Runtime.InteropServices;
public static class SettingsVerify {
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr value);
    [DllImport("user32.dll")] static extern bool GetCursorPos(out long point);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, int x, int y, uint data, UIntPtr extra);
    // 按住滑鼠往下拖一段距離再放開，最後把滑鼠放回原位。
    public static void Drag(int x, int y, int distance) {
        long before; GetCursorPos(out before);
        SetCursorPos(x, y); Thread.Sleep(50);
        mouse_event(0x2, 0, 0, 0, UIntPtr.Zero);
        for (int i = 1; i <= 5; i++) { SetCursorPos(x, y + distance * i / 5); Thread.Sleep(30); }
        mouse_event(0x4, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(50);
        SetCursorPos((int)before, (int)(before >> 32));
    }
    // 看得到的範圍，不含系統留給拖曳用的透明邊。
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr window, int attribute, int[] value, int size);
    public static int[] Bounds(IntPtr window) { var r = new int[4]; DwmGetWindowAttribute(window, 9, r, 16); return r; }
    [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr window);
    public static double Scale(IntPtr window) { return GetDpiForWindow(window) / 96.0; }
    [StructLayout(LayoutKind.Sequential)] struct LastInput { public uint Size, Time; }
    [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref LastInput info);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    public static double IdleSeconds() {
        var info = new LastInput { Size = 8 }; GetLastInputInfo(ref info);
        return unchecked((uint)Environment.TickCount - info.Time) / 1000.0;
    }
    // 2 全螢幕程式、3 全螢幕遊戲、4 簡報模式；用手把玩遊戲或看影片時沒有鍵盤滑鼠輸入，只看閒置會誤判。
    [DllImport("shell32.dll", PreserveSig = false)] static extern void SHQueryUserNotificationState(out int state);
    public static bool FullScreen() { int state; SHQueryUserNotificationState(out state); return state >= 2 && state <= 4; }
    // 記下前景換成測試以外的程式的時間，只記程式名稱，失敗時才看得出是不是有人在操作。
    static readonly List<string> strangers = new List<string>();
    public static void WatchForeground(string exe) {
        var thread = new Thread(() => {
            uint last = 0;
            while (true) {
                uint id; GetWindowThreadProcessId(GetForegroundWindow(), out id);
                if (id != last && id != 0) {
                    last = id;
                    try {
                        using (var process = Process.GetProcessById((int)id)) {
                            string path = null;
                            try { path = process.MainModule.FileName; } catch (Exception) { }
                            if (!string.Equals(path, exe, StringComparison.OrdinalIgnoreCase))
                                lock (strangers) strangers.Add(process.ProcessName + " " + DateTime.Now.ToString("HH:mm:ss.fff"));
                        }
                    }
                    catch (Exception) { }
                }
                Thread.Sleep(50);
            }
        });
        thread.IsBackground = true;
        thread.Start();
    }
    // 右下角的圖示由隱藏視窗加編號辨識。只找指定的程序，使用者正在用的那一份不算。
    delegate bool WindowCallback(IntPtr window, IntPtr value);
    [DllImport("user32.dll")] static extern bool EnumWindows(WindowCallback callback, IntPtr value);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr window, System.Text.StringBuilder text, int size);
    public static IntPtr TrayWindow(int process) {
        var found = IntPtr.Zero;
        EnumWindows((window, value) => {
            uint id; GetWindowThreadProcessId(window, out id);
            if (id != process) return true;
            var text = new System.Text.StringBuilder(64); GetWindowText(window, text, text.Capacity);
            if (text.ToString() == "TaskbarPop.Tray") found = window;
            return found == IntPtr.Zero;
        }, IntPtr.Zero);
        return found;
    }
    [StructLayout(LayoutKind.Sequential)] struct IconId { public int Size; public IntPtr Window; public uint Id; public Guid Guid; }
    [DllImport("shell32.dll")] static extern int Shell_NotifyIconGetRect(ref IconId icon, int[] rect);
    // 程式結束而沒有移除圖示時，檔案總管仍然查得到，所以殘留的圖示也算有。
    public static bool HasIcon(IntPtr window) {
        var icon = new IconId { Size = Marshal.SizeOf(typeof(IconId)), Window = window, Id = 1 };
        return Shell_NotifyIconGetRect(ref icon, new int[4]) == 0;
    }
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr window, int message, IntPtr wParam, IntPtr lParam);
    // 和檔案總管送來的訊息相同，不用去點使用者的工作列。
    public static void TellIcon(IntPtr window, int notification) { PostMessage(window, 0x8001, IntPtr.Zero, new IntPtr((1 << 16) | notification)); }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int RegisterWindowMessage(string name);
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
    // 切換到別的程式時 Windows 送來的 WM_ACTIVATEAPP；直接送，不用真的去點別的程式。
    public static void TellDeactivated(IntPtr window) { PostMessage(window, 0x1C, IntPtr.Zero, IntPtr.Zero); }
    public static uint ForegroundProcess() { uint id; GetWindowThreadProcessId(GetForegroundWindow(), out id); return id; }
    [DllImport("user32.dll")] static extern IntPtr MonitorFromRect(int[] rect, uint flags);
    [DllImport("user32.dll")] static extern bool GetMonitorInfo(IntPtr monitor, int[] info);
    // 這個範圍所在的螢幕，左、上、右、下；MONITORINFO 是大小、整個螢幕、工作區與旗標，共 40 個位元組。
    public static int[] ScreenOf(int[] rect) {
        var info = new int[10]; info[0] = 40;
        GetMonitorInfo(MonitorFromRect(rect, 2), info);
        return new[] { info[1], info[2], info[3], info[4] };
    }
    // 把滑鼠移到主螢幕的右下角，回傳原本的位置。
    public static long MoveToCorner() {
        long before; GetCursorPos(out before);
        var screen = ScreenOf(new[] { 0, 0, 1, 1 });
        SetCursorPos(screen[2] - 1, screen[3] - 1);
        return before;
    }
    public static void MoveBack(long before) { SetCursorPos((int)before, (int)(before >> 32)); }
    public static string[] TakeStrangers() { lock (strangers) { var all = strangers.ToArray(); strangers.Clear(); return all; } }
}
'@

$null = [SettingsVerify]::SetThreadDpiAwarenessContext([IntPtr]-4)

$Exe = (Resolve-Path $Exe).Path
$temp = Join-Path ([IO.Path]::GetTempPath()) "taskbarpop-settings-$([guid]::NewGuid().ToString('N'))"
$trace = Join-Path $temp 'trace.log'
$script:failed = 0
$settingsName = 'TaskbarPop 設定'

function Check([string]$name, [bool]$ok, [string]$detail = '') {
    if (-not $ok) { $script:failed++ }
    Write-Host ("{0} {1} {2}" -f $(if ($ok) { '[通過]' } else { '[失敗]' }), $name, $detail)
    $strangers = [SettingsVerify]::TakeStrangers()
    if (-not $ok -and $strangers) { Write-Host "  上一項之後拿到前景的其他程式：$($strangers -join '、')" }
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
function Invoke-Pop([string[]]$arguments) {
    $process = Start-Pop $arguments
    $null = $process.Handle # 先取得 Handle，結束後才讀得到 ExitCode
    $process.WaitForExit()
    $process.ExitCode
}
function Get-Pop { @(Get-CimInstance Win32_Process -Filter "Name = 'TaskbarPop.exe'" | Where-Object { $_.ExecutablePath -eq $Exe }) }
function Get-SettingsProcess { @(Get-Pop | Where-Object { $_.CommandLine -match ' --settings' }) }
# 只看這次啟動的程序，使用者自己的視窗不算。
function Get-OwnWindows([string]$name) {
    $ids = @(Get-Process TaskbarPop -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $Exe } | ForEach-Object { $_.Id })
    $condition = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::NameProperty), $name
    @([Windows.Automation.AutomationElement]::RootElement.FindAll('Children', $condition) | Where-Object { $ids -contains $_.Current.ProcessId })
}
function Test-Focused($window) { $window -and [SettingsVerify]::GetForegroundWindow() -eq [IntPtr]$window.Current.NativeWindowHandle }
function Wait-Settings { Wait-Until { Test-Focused @(Get-OwnWindows $settingsName)[0] } 10000 }
function Close-Settings {
    $window = @(Get-OwnWindows $settingsName)[0]
    if ($window) { $window.GetCurrentPattern([Windows.Automation.WindowPattern]::Pattern).Close() }
    Wait-Until { @(Get-SettingsProcess).Count -eq 0 }
}
# 訊息視窗的標題是「TaskbarPop」；回傳內容，沒有出現時回 null。
function Get-Message {
    $window = @(Get-OwnWindows 'TaskbarPop')[0]
    if (-not $window) { return $null }
    $text = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::ControlTypeProperty), ([Windows.Automation.ControlType]::Text)
    (@($window.FindAll('Descendants', $text)) | ForEach-Object { $_.Current.Name }) -join ''
}
function Close-Message { @(Get-OwnWindows 'TaskbarPop')[0].GetCurrentPattern([Windows.Automation.WindowPattern]::Pattern).Close() }
function Get-Trace([string]$pattern) { if (Test-Path $trace) { @(Get-Content $trace -Encoding UTF8 | Where-Object { $_ -match $pattern }) } }
function Get-MenuItems {
    $process = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::ProcessIdProperty), ([int]@(Get-Pop | Where-Object { $_.CommandLine -notmatch ' --settings' })[0].ProcessId)
    $menuItem = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::ControlTypeProperty), ([Windows.Automation.ControlType]::MenuItem)
    foreach ($window in [Windows.Automation.AutomationElement]::RootElement.FindAll('Children', $process)) { $window.FindAll('Descendants', $menuItem) }
}
# ---- 群組頁 ----
$automation = [Windows.Automation.AutomationElement]
$groupsFile = Join-Path $temp 'groups.json'
$settingsFile = Join-Path $temp 'settings.json'
function Get-Window { @(Get-OwnWindows $settingsName)[0] }
function Find-Named([string]$name, [string]$type) {
    $condition = New-Object Windows.Automation.PropertyCondition $automation::NameProperty, $name
    if ($type) { $condition = New-Object Windows.Automation.AndCondition $condition, (New-Object Windows.Automation.PropertyCondition $automation::ControlTypeProperty, ([Windows.Automation.ControlType]::$type)) }
    (Get-Window).FindFirst('Descendants', $condition)
}
function Find-All([string]$type) {
    @((Get-Window).FindAll('Descendants', (New-Object Windows.Automation.PropertyCondition $automation::ControlTypeProperty, ([Windows.Automation.ControlType]::$type))))
}
# 加入 App 面板裡的勾選方塊；後面群組頁的「顯示在工作列」不算。
function Find-Apps { @(Find-All 'CheckBox' | Where-Object { $_.Current.Name -ne '顯示在工作列' }) }
function Press([string]$name) {
    $button = Find-Named $name 'Button'
    if (-not $button) { throw "找不到按鈕「$name」" }
    $button.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
}
function Set-Text($box, [string]$text) { $box.SetFocus(); $box.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue($text) }
function Get-Text($box) { $box.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value }
function Send-Key([byte]$key) {
    # 按鍵會送到前景視窗，確定是自己的才送。
    if (-not (Test-Focused (Get-Window))) { return $false }
    [SettingsVerify]::keybd_event($key, 0, 1, [UIntPtr]::Zero)
    [SettingsVerify]::keybd_event($key, 0, 3, [UIntPtr]::Zero)
    $true
}
# 讀的時候不能擋住設定視窗存檔；剛好正在取代檔案時當成讀不到，等一下會再讀。
function Get-File {
    try { $stream = [IO.File]::Open($groupsFile, 'Open', 'Read', 'ReadWrite, Delete') } catch { return $null }
    $reader = New-Object IO.StreamReader $stream
    try { $reader.ReadToEnd() } finally { $reader.Dispose() }
}
# 語言一律寫明，比對的文字才不會跟著電腦的語言變。
function Write-Settings([string]$json) { [IO.File]::WriteAllText($settingsFile, $json) }
function Get-Groups { $text = Get-File; if ($text) { try { @(($text | ConvertFrom-Json).groups) } catch { @() } } }
function Get-Names($items) { @($items | ForEach-Object { $_.name }) -join ',' }
# 畫面上看得到的文字、控制項的名稱與提示文字；標題列是系統的，不算。
function Get-Words {
    $request = New-Object Windows.Automation.CacheRequest
    $request.TreeFilter = [Windows.Automation.Automation]::RawViewCondition
    $active = $request.Activate()
    try {
        $wpf = New-Object Windows.Automation.PropertyCondition $automation::FrameworkIdProperty, 'WPF'
        $words = foreach ($e in (Get-Window).FindAll('Descendants', $wpf)) {
            $now = $e.Current
            if ($now.IsOffscreen -or $now.ClassName -in 'RepeatButton', 'Thumb', 'ScrollBar') { continue }
            if ($now.ControlType -in [Windows.Automation.ControlType]::Text, [Windows.Automation.ControlType]::Button, [Windows.Automation.ControlType]::Edit, [Windows.Automation.ControlType]::CheckBox) { $now.Name; $now.HelpText }
        }
    }
    finally { $active.Dispose() }
    # 內建搜尋欄的清除鈕只有圖示字型的符號，不是文字。
    @($words | Where-Object { $_ -and $_ -notmatch '^[\uE000-\uF8FF]$' } | Select-Object -Unique)
}
function Check-Words([string]$name, [string[]]$expected, [string[]]$actual) {
    $missing = @($expected | Where-Object { $actual -cnotcontains $_ })
    $extra = @($actual | Where-Object { $expected -cnotcontains $_ })
    Check "文字：$name" ($actual.Count -gt 0 -and $missing.Count -eq 0 -and $extra.Count -eq 0) $(if ($missing -or $extra) { "少了「$($missing -join '｜')」，多了「$($extra -join '｜')」" } else { "$($actual.Count) 項" })
}

function Copy-Screen([int]$left, [int]$top, [int]$width, [int]$height) {
    $bitmap = New-Object Drawing.Bitmap $width, $height
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($left, $top, 0, 0, $bitmap.Size)
    $graphics.Dispose()
    $bitmap
}
# 設定視窗目前的畫面；不在最前面時可能拍到別的視窗，所以不拍。
function Copy-Window {
    if (-not (Test-Focused (Get-Window))) { return $null }
    $left, $top, $right, $bottom = [SettingsVerify]::Bounds([IntPtr](Get-Window).Current.NativeWindowHandle)
    Copy-Screen $left $top ($right - $left) ($bottom - $top)
}
function Save-Shot([string]$name) {
    if (-not $Screenshots) { return }
    $bitmap = Copy-Window
    if (-not $bitmap) { Write-Host "  設定視窗不在最前面，沒有截圖：$name"; return }
    $null = New-Item -ItemType Directory $Screenshots -Force
    $bitmap.Save((Join-Path (Resolve-Path $Screenshots).Path "$name.png"))
    $bitmap.Dispose()
}
# ---- 主題 ----
# 設定視窗的平均亮度（0 到 255），每個方向取 60 點；沒辦法拍時回 -1。
function Get-Shade {
    $bitmap = Copy-Window
    if (-not $bitmap) { return -1 }
    $sum = 0
    for ($i = 0; $i -lt 60; $i++) {
        for ($j = 0; $j -lt 60; $j++) {
            $c = $bitmap.GetPixel([int][Math]::Floor(($i + 0.5) * $bitmap.Width / 60), [int][Math]::Floor(($j + 0.5) * $bitmap.Height / 60))
            $sum += 0.299 * $c.R + 0.587 * $c.G + 0.114 * $c.B
        }
    }
    $bitmap.Dispose()
    [Math]::Round($sum / 3600)
}
function Test-Shade([double]$shade, [bool]$light) { if ($light) { $shade -gt 180 } else { $shade -ge 0 -and $shade -lt 80 } }
function Get-Pixel([double]$x, [double]$y) { $bitmap = Copy-Screen ([int]$x) ([int]$y) 1 1; $bitmap.GetPixel(0, 0); $bitmap.Dispose() }
function Test-Gray($color, [int]$want) { $color -and @($color.R, $color.G, $color.B | Where-Object { [Math]::Abs($_ - $want) -gt 6 }).Count -eq 0 }
function Format-Color($color) { if ($color) { '#{0:X2}{1:X2}{2:X2}' -f $color.R, $color.G, $color.B } else { '沒有讀到' } }
# 讀預覽裡的一點，位置從「再播一次」的左上角算起；預覽的下緣在它上方 8，寬 372，最下面 48 是工作列。
function Get-Preview([double]$x, [double]$y) {
    if (-not (Test-Focused (Get-Window))) { return $null }
    $at = (Find-Named '再播一次' 'Button').Current.BoundingRectangle
    $scale = [SettingsVerify]::Scale([IntPtr](Get-Window).Current.NativeWindowHandle)
    Get-Pixel ($at.X + $x * $scale) ($at.Y + $y * $scale)
}
function Set-Scroll([double]$percent) {
    $viewer = (Get-Window).FindFirst('Descendants', (New-Object Windows.Automation.PropertyCondition $automation::ClassNameProperty, 'ScrollViewer'))
    $scroll = $viewer.GetCurrentPattern([Windows.Automation.ScrollPattern]::Pattern)
    if ($scroll.Current.VerticallyScrollable) { $scroll.SetScrollPercent(-1, $percent) }
    Start-Sleep -Milliseconds 200
}
# 展開後失去焦點就會收合，所以被別的操作打斷時再開一次。
function Open-Group([string]$group, [string]$name) {
    for ($try = 0; $try -lt 3; $try++) {
        $null = Start-Pop '--group', $group
        $null = Wait-Until { @(Get-OwnWindows "TaskbarPop - $name").Count -eq 1 } 10000
        Start-Sleep -Milliseconds 800
        $fan = @(Get-OwnWindows "TaskbarPop - $name")[0]
        if ($fan) { return $fan }
    }
}
# 展開後讀底板與右鍵選單的底色，再收合。
function Check-Pop([string]$name, [bool]$light) {
    $want = if ($light) { 0xFB } else { 0x2C }
    $plate = $menu = $null
    $fan = Open-Group $id '工作'
    if (Test-Focused $fan) {
        $app = $fan.FindFirst('Descendants', (New-Object Windows.Automation.PropertyCondition $automation::NameProperty, '檔案'))
        $at = $app.Current.BoundingRectangle
        # 圖示的上緣和底板的邊之間；項目的直徑是 58。
        $scale = $at.Width / 58
        $plate = Get-Pixel ($at.X + $at.Width / 2) ($at.Y + 5 * $scale)
        $app.SetFocus()
        if (Test-Focused $fan) {
            [SettingsVerify]::keybd_event(93, 0, 1, [UIntPtr]::Zero)
            [SettingsVerify]::keybd_event(93, 0, 3, [UIntPtr]::Zero)
            # 使用者的檔案總管開著視窗時，最上面會多「開新視窗」，所以是 4 或 5 項；最後一項都是「設定…」。
            if (Wait-Until { @(Get-MenuItems).Count -in 4, 5 }) {
                Start-Sleep -Milliseconds 300
                # 選項右邊的留白，滑鼠剛好在選單上也不會變色。
                $at = @(Get-MenuItems)[-1].Current.BoundingRectangle
                $menu = Get-Pixel ($at.Right + 2 * $scale) ($at.Y + $at.Height / 2)
            }
        }
    }
    if (@(Get-OwnWindows 'TaskbarPop - 工作').Count -gt 0) { $null = Start-Pop '--group', $id }
    $closed = Wait-Until { @(Get-OwnWindows 'TaskbarPop - 工作').Count -eq 0 }
    Check "展開的底板與右鍵選單：$name" ($closed -and (Test-Gray $plate $want) -and (Test-Gray $menu $want)) ("底板 {0}，選單 {1}，應為 #{2:X2}{2:X2}{2:X2}" -f (Format-Color $plate), (Format-Color $menu), $want)
}
# 在外觀頁選一個主題，不重開就檢查存檔、設定視窗、預覽與展開的畫面。
function Check-Theme([string]$name, [string]$stored, [bool]$apps, [bool]$taskbar) {
    $null = Invoke-Pop '--settings'
    $null = Wait-Settings
    Set-Scroll 100
    Select-Named $name 'RadioButton'
    $text = [IO.File]::ReadAllText($settingsFile).Trim()
    Check "選「$name」只改主題" ($text -eq ('{ "style": "fan", "note": 1, "language": "zh-Hant", "feel": "smooth", "theme": "' + $stored + '" }')) $text
    # 等預覽播完，顏色也換好。
    Start-Sleep -Milliseconds 1500
    $shade = Get-Shade
    # 工作列靠左的空白處，以及兩個 App 中間的扇形底板（弧的最高點在工作列上方 150）；沒播完就讀不到底板的顏色。
    $bar = Get-Preview 20 -32
    $arc = Get-Preview 186 -206
    Check "設定視窗與預覽馬上換：$name" ((Test-Shade $shade $apps) -and (Test-Gray $bar $(if ($taskbar) { 0xEE } else { 0x20 })) -and (Test-Gray $arc $(if ($taskbar) { 0xFB } else { 0x2C }))) "視窗平均亮度 $shade，預覽的工作列 $(Format-Color $bar)、底板 $(Format-Color $arc)"
    Save-Shot "外觀 $name"
    Check-Pop $name $taskbar
}
function Select-Named([string]$name, [string]$type) { (Find-Named $name $type).GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern).Select() }
function Get-Look { (@(Find-All 'RadioButton') | Where-Object { $_.GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern).Current.IsSelected } | ForEach-Object { $_.Current.Name }) -join '+' }
# 一直按 Tab，直到焦點走到符合條件的控制項。
function Move-Focus([scriptblock]$wanted) {
    for ($i = 0; $i -lt 30; $i++) {
        $now = $automation::FocusedElement.Current
        if (& $wanted $now) { return $true }
        if (-not (Send-Key 9)) { return $false }
        Start-Sleep -Milliseconds 60
    }
    $false
}
# 展開五次再收合；量的時候不用 UI Automation 查視窗，否則會拖慢動畫。
function Measure-Open([string]$label) {
    for ($i = 0; $i -lt 5; $i++) {
        $null = Start-Pop '--group', $id
        $null = Wait-Until { @(Get-Trace " $label 展開").Count -gt $i } 10000
        if (@(Get-OwnWindows 'TaskbarPop - 工作').Count -gt 0) { $null = Start-Pop '--group', $id }
        $null = Wait-Until { @(Get-Trace " $label 收合").Count -gt $i } 10000
        Start-Sleep -Milliseconds 300
    }
    $p95 = @(Get-Trace " $label 展開" | ForEach-Object { [double]([regex]::Match($_, ' p95=([\d.]+)').Groups[1].Value) })
    $limit = 1.5 * [double]([regex]::Match(@(Get-Trace " $label 展開")[0], ' 更新週期=([\d.]+)').Groups[1].Value)
    Check "設定視窗開著時展開 5 次都流暢：$label" ($p95.Count -eq 5 -and $limit -gt 0 -and @($p95 | Where-Object { $_ -gt $limit }).Count -eq 0) ("p95 {0}ms，上限 {1:0.0}ms" -f ($p95 -join ', '), $limit)
}

function Write-Groups([object[]]$more = @()) {
    $cmd = Join-Path $temp 'A.cmd'
    Set-Content $cmd '@exit' -Encoding ascii
    $groups = @(@{ id = 'dev'; name = '開發'; items = @(@{ name = 'App A'; path = $cmd }) }, @{ id = 'empty'; name = '空的'; items = @() }) + $more
    [IO.File]::WriteAllText((Join-Path $temp 'groups.json'), (@{ groups = $groups } | ConvertTo-Json -Depth 5))
}

function Check-Install {
    Write-Groups
    $installed = Invoke-Pop '--install', '--no-open'
    $links = @(Get-ChildItem (Join-Path $temp 'shortcuts') | ForEach-Object { $_.Name })
    Check '安裝產生群組與設定的捷徑，空群組沒有' ($installed -eq 0 -and $links.Count -eq 2 -and $links -contains "$settingsName.lnk" -and $links -contains '開發.lnk') ($links -join ', ')
}

# ---- 右下角的圖示 ----
# 等這個程序的圖示出現；Ms 從程序建立算起，沒有出現時是 -1。
function Wait-Icon($process) {
    $found = [pscustomobject]@{ Window = [IntPtr]::Zero; Ms = -1 }
    $null = Wait-Until {
        $found.Window = [SettingsVerify]::TrayWindow($process.Id)
        if ($found.Window -eq [IntPtr]::Zero -or -not [SettingsVerify]::HasIcon($found.Window)) { return $false }
        $found.Ms = [Math]::Round(((Get-Date) - $process.StartTime).TotalMilliseconds)
        $true
    } 8000
    $found
}
# 訊息視窗的標題列也有一個選單項目，不算。
function Get-IconItems { Get-MenuItems | Where-Object { $_.Current.FrameworkId -eq 'WPF' } }
function Open-IconMenu($icon) {
    [SettingsVerify]::TellIcon($icon.Window, 0x7B)
    Wait-Until { @(Get-IconItems).Count -eq 2 }
}
# 查到一半選單剛好關閉時會丟例外，下一次再查。
function Wait-IconMenuClosed { Wait-Until { try { @(Get-IconItems).Count -eq 0 } catch { $false } } }
# 換主題後打開圖示的選單，讀底色與位置；Open 是讀完後選單還開著。
function Read-IconMenu($icon, [string]$theme) {
    $result = [pscustomobject]@{ Open = $false; Color = $null; Menu = $null; Screen = $null }
    Write-Settings ('{ "theme": "' + $theme + '", "language": "zh-Hant" }')
    if (-not (Open-IconMenu $icon)) { return $result }
    Start-Sleep -Milliseconds 300
    $items = @(Get-IconItems)
    if ($items.Count -ne 2) { return $result }
    # 選項右邊的留白，滑鼠剛好在選單上也不會變色。
    $at = $items[0].Current.BoundingRectangle
    $result.Color = Get-Pixel ($at.Right + 2 * [SettingsVerify]::Scale($icon.Window)) ($at.Y + $at.Height / 2)
    $menu = [Windows.Automation.TreeWalker]::ControlViewWalker.GetParent($items[0]).Current.BoundingRectangle
    $result.Menu = [int[]]($menu.Left, $menu.Top, $menu.Right, $menu.Bottom)
    $result.Screen = [SettingsVerify]::ScreenOf($result.Menu)
    $result.Open = @(Get-IconItems).Count -eq 2
    $result
}
function Test-Inside([int[]]$menu, [int[]]$screen) {
    $menu -and $screen -and $menu[2] -gt $menu[0] -and $menu[3] -gt $menu[1] -and
        $menu[0] -ge $screen[0] -and $menu[1] -ge $screen[1] -and $menu[2] -le $screen[2] -and $menu[3] -le $screen[3]
}
# 從圖示的選單選「結束」，回傳圖示消失與程序全部結束各花多久；沒有等到是 -1。
function Exit-FromIcon($icon, [scriptblock]$before = {}) {
    $result = [pscustomobject]@{ Names = ''; Gone = -1; Ended = -1 }
    $null = Open-IconMenu $icon
    $items = @(Get-IconItems)
    $result.Names = @($items | ForEach-Object { $_.Current.Name }) -join ','
    if ($result.Names -ne '設定…,結束') { return $result }
    $choose = $items[1].GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern)
    & $before
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $choose.Invoke()
    if (Wait-Until { -not [SettingsVerify]::HasIcon($icon.Window) }) { $result.Gone = $watch.ElapsedMilliseconds }
    if (Wait-Until { @(Get-Process TaskbarPop -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $Exe }).Count -eq 0 } 8000) { $result.Ended = $watch.ElapsedMilliseconds }
    $result
}
function Test-Exited($result) { $result.Gone -ge 0 -and $result.Gone -le 1000 -and $result.Ended -ge 0 -and $result.Ended -le 5000 -and @(Get-Pop).Count -eq 0 }
function Format-Exited($result) { "選單「$($result.Names)」，圖示 $($result.Gone)ms 消失，程序 $($result.Ended)ms 全部結束" }

# 不開視窗、不碰前景，使用者照常用電腦時也能執行。
function Check-Icon {
    Write-Host '--- 右下角的圖示'
    Write-Groups
    $env:TASKBARPOP_TRAY = $null
    $process = Start-Pop '--background'
    $shown = Wait-Until { [SettingsVerify]::TrayWindow($process.Id) -ne [IntPtr]::Zero } 3000
    Check '用暫存資料夾執行時不放圖示' (-not $shown -and @(Get-Pop).Count -eq 1)
    $null = Invoke-Pop '--exit'

    $env:TASKBARPOP_TRAY = '1'
    $icon = Wait-Icon (Start-Pop '--background')
    Check '背景啟動後 3 秒內出現圖示' ($icon.Ms -ge 0 -and $icon.Ms -le 3000) "$($icon.Ms)ms"
    # Windows 只記第一次看到這個執行檔時的提示文字，之後改了也不會更新，所以只列出來，不判定。
    $tip = (Get-ChildItem 'HKCU:\Control Panel\NotifyIconSettings' -ErrorAction SilentlyContinue | Get-ItemProperty | Where-Object { $_.ExecutablePath -eq $Exe }).InitialTooltip
    Write-Host "  Windows 第一次看到這個執行檔時記下的提示文字：「$tip」"

    # 和檔案總管重新啟動時一樣：圖示已經不在，才收到 TaskbarCreated。
    [SettingsVerify]::DeleteIcon($icon.Window)
    $cleared = -not [SettingsVerify]::HasIcon($icon.Window)
    [SettingsVerify]::TellTaskbarCreated($icon.Window)
    $back = Wait-Until { [SettingsVerify]::HasIcon($icon.Window) }
    Check '圖示被清掉後收到 TaskbarCreated，會重新放上去' ($icon.Ms -ge 0 -and $cleared -and $back) "清掉=$cleared，重新出現=$back"

    $code = Invoke-Pop '--exit'
    Check '--exit：圖示也消失' ($icon.Ms -ge 0 -and $code -eq 0 -and @(Get-Pop).Count -eq 0 -and -not [SettingsVerify]::HasIcon($icon.Window)) "結束碼 $code"
}
# 會打開選單、設定視窗、展開的群組與訊息視窗，都會搶走前景。
function Check-IconMenu {
    $rehearsed = @(Get-Trace ' 預演收合').Count
    $process = Start-Pop '--background'
    $icon = Wait-Icon $process
    $null = Wait-Until { @(Get-Trace ' 預演收合').Count -gt $rehearsed } 15000
    # 滑鼠在螢幕的右下角時，選單最容易超出去。
    $cursor = [SettingsVerify]::MoveToCorner()
    try { $menu = Read-IconMenu $icon 'light' } finally { [SettingsVerify]::MoveBack($cursor) }
    Check '滑鼠在螢幕角落時，圖示的選單不超出螢幕' (Test-Inside $menu.Menu $menu.Screen) "選單 $($menu.Menu -join ',')，螢幕 $($menu.Screen -join ',')"
    Check '圖示的選單底色：淺色' (Test-Gray $menu.Color 0xFB) "$(Format-Color $menu.Color)，應為 #FBFBFB"
    [SettingsVerify]::TellDeactivated($icon.Window)
    Check '切換到別的程式時，圖示的選單會收起' ($menu.Open -and (Wait-IconMenuClosed))

    # 先展開群組，背景程式才有前景，Windows 才會讓選單拿到前景；真的點圖示時是由檔案總管讓出來的。
    $null = Start-Pop '--group', 'dev'
    $null = Wait-Until { Test-Focused @(Get-OwnWindows 'TaskbarPop - 開發')[0] } 10000
    $menu = Read-IconMenu $icon 'dark'
    Check '圖示的選單底色：深色' (Test-Gray $menu.Color 0x2C) "$(Format-Color $menu.Color)，應為 #2C2C2C"
    # 按鍵會送到前景視窗，確定是自己的才送。
    $sent = $menu.Open -and [SettingsVerify]::ForegroundProcess() -eq $process.Id
    if ($sent) {
        [SettingsVerify]::keybd_event(0x1B, 0, 0, [UIntPtr]::Zero)
        [SettingsVerify]::keybd_event(0x1B, 0, 2, [UIntPtr]::Zero)
    }
    $closed = $sent -and (Wait-IconMenuClosed)
    Check '按 Esc，圖示的選單會收起' $closed $(if (-not $menu.Open) { '選單沒有開著，沒有送按鍵' } elseif (-not $sent) { '前景不是測試程式，沒有送按鍵' })
    if (-not $closed) { [SettingsVerify]::TellDeactivated($icon.Window); $null = Wait-IconMenuClosed }

    $result = Exit-FromIcon $icon
    Check '選「結束」：設定視窗沒開' (Test-Exited $result) (Format-Exited $result)

    $before = @(Get-Trace ' 展開 ').Count
    $icon = Wait-Icon (Start-Pop '--group', 'dev')
    Check '結束後點群組會重新啟動，圖示再出現' ($icon.Ms -ge 0) "$($icon.Ms)ms"
    $null = Wait-Until { @(Get-Trace ' 展開 ').Count -gt $before } 10000
    $line = @(Get-Trace ' 展開 ')[$before]
    $moved = [double]([regex]::Match($line, ' 反應時間=([\d.]+)').Groups[1].Value)
    Check '由群組啟動時，展開動畫的前 1.5 秒沒有圖示，5 秒內出現' ($moved -gt 0 -and $icon.Ms - $moved -ge 1500 -and $icon.Ms -le 5000) ("動畫 {0:0}ms 開始，圖示 {1}ms 出現，相差 {2:0}ms" -f $moved, $icon.Ms, ($icon.Ms - $moved))
    if (@(Get-OwnWindows 'TaskbarPop - 開發').Count -gt 0) { $null = Start-Pop '--group', 'dev' }
    $null = Wait-Until { @(Get-OwnWindows 'TaskbarPop - 開發').Count -eq 0 }

    [SettingsVerify]::TellIcon($icon.Window, 0x400)
    $opened = Wait-Until { (Get-Window) -and (Find-Named '名稱' 'Edit') } 10000
    $first = @(Get-SettingsProcess)[0].ProcessId
    # 先讓展開的群組拿走前景，才看得出設定視窗有沒有被帶回來。
    $null = Start-Pop '--group', 'dev'
    $covered = Wait-Until { Test-Focused @(Get-OwnWindows 'TaskbarPop - 開發')[0] } 10000
    [SettingsVerify]::TellIcon($icon.Window, 0x400)
    $focused = Wait-Settings
    # 第二個程序把要求交給原本的那一個就會結束。
    $single = Wait-Until { $running = @(Get-SettingsProcess); $running.Count -eq 1 -and $running[0].ProcessId -eq $first }
    Check '設定視窗已經開著時再點圖示，會帶到最前面，仍然只有一個' ($opened -and $covered -and $focused -and $single) "展開的群組先拿到前景=$covered，設定視窗在最前面=$focused，只有原本那一個程序=$single"
    $null = Wait-Until { @(Get-OwnWindows 'TaskbarPop - 開發').Count -eq 0 }

    $script:kept = ''
    # 不設定焦點，否則選單會收起來；改完馬上選「結束」，這時還沒寫入。
    $result = Exit-FromIcon $icon {
        (Find-Named '名稱' 'Edit').GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue('剛改的')
        $script:kept = Get-Names (Get-Groups)
    }
    $names = Get-Names (Get-Groups)
    Check '點圖示打開設定視窗；剛改名就選「結束」，改動先存好，兩個都結束' ($opened -and (Test-Exited $result) -and $script:kept -eq '開發,空的' -and $names -eq '剛改的,空的') "$(Format-Exited $result)，選之前是「$($script:kept)」，之後是「$names」"

    # 由不存在的群組啟動：訊息還沒關，圖示也要出現。
    $icon = Wait-Icon (Start-Pop '--group', 'gone')
    $text = Get-Message
    Check '由不存在的群組啟動，訊息還開著時 5 秒內圖示就出現' ($icon.Ms -ge 0 -and $icon.Ms -le 5000 -and $text -eq '找不到群組「gone」。') "$($icon.Ms)ms，訊息「$text」"
    $null = Invoke-Pop '--exit'

    foreach ($way in '選「結束」', '--exit') {
        $icon = Wait-Icon (Start-Pop '--background')
        $null = Start-Pop '--group', 'gone'
        $shown = Wait-Until { Get-Message } 10000
        if ($way -eq '--exit') { $code = Invoke-Pop '--exit'; $ok = $code -eq 0; $detail = "結束碼 $code" }
        else { $result = Exit-FromIcon $icon; $ok = Test-Exited $result; $detail = Format-Exited $result }
        # 訊息關閉後原本會打開設定視窗，等一下確定沒有。
        Start-Sleep -Milliseconds 500
        Check "訊息還開著時${way}：圖示不殘留，也不會再打開設定視窗" ($icon.Ms -ge 0 -and $shown -and $ok -and @(Get-Pop).Count -eq 0 -and -not [SettingsVerify]::HasIcon($icon.Window)) $detail
    }
}
# ---- 換語言 ----
# 展開「開發」，在 App 上按選單鍵，回傳選單的文字，再收合；沒有拿到焦點就不送按鍵，回傳空的。
function Read-GroupMenu {
    $names = ''
    $fan = Open-Group 'dev' '開發'
    if (Test-Focused $fan) {
        $fan.FindFirst('Descendants', (New-Object Windows.Automation.PropertyCondition $automation::NameProperty, 'App A')).SetFocus()
        if (Test-Focused $fan) {
            [SettingsVerify]::keybd_event(93, 0, 1, [UIntPtr]::Zero)
            [SettingsVerify]::keybd_event(93, 0, 3, [UIntPtr]::Zero)
            if (Wait-Until { @(Get-MenuItems).Count -gt 0 }) {
                Start-Sleep -Milliseconds 300
                $names = @(Get-MenuItems | ForEach-Object { $_.Current.Name }) -join ','
            }
        }
    }
    if (@(Get-OwnWindows 'TaskbarPop - 開發').Count -gt 0) { $null = Start-Pop '--group', 'dev' }
    $null = Wait-Until { @(Get-OwnWindows 'TaskbarPop - 開發').Count -eq 0 }
    $names
}
function Read-IconNames($icon) {
    $null = Open-IconMenu $icon
    @(Get-IconItems | ForEach-Object { $_.Current.Name }) -join ','
    [SettingsVerify]::TellDeactivated($icon.Window)
    $null = Wait-IconMenuClosed
}
function Check-Menus([string]$name, $icon, [string]$wantIcon, [string]$wantGroup) {
    $iconNames = Read-IconNames $icon
    $groupNames = Read-GroupMenu
    Check "背景程式的選單$name" ($iconNames -ceq $wantIcon -and $groupNames -ceq $wantGroup) "右下角「$iconNames」，群組「$groupNames」"
}
$languageNames = '繁體中文', 'English', '简体中文', '日本語', '한국어', 'Español', 'Português (Brasil)', 'Français', 'Deutsch'
# 打開語言的下拉選單，選一個再收起，回傳當時的所有選項，以及捲過去也看不到的。選了之後標題與控制項的名稱都會換，所以從頭到尾用同一個控制項。
function Select-Language($box, [string]$name) {
    $box.SetFocus()
    $list = $box.GetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern)
    $list.Expand()
    $listItem = New-Object Windows.Automation.PropertyCondition $automation::ControlTypeProperty, ([Windows.Automation.ControlType]::ListItem)
    $null = Wait-Until { $box.FindAll('Descendants', $listItem).Count -eq 10 }
    $options = @($box.FindAll('Descendants', $listItem))
    $hidden = foreach ($option in $options) {
        $option.GetCurrentPattern([Windows.Automation.ScrollItemPattern]::Pattern).ScrollIntoView()
        $seen = Wait-Until {
            $at = $option.Current.BoundingRectangle
            if ($option.Current.IsOffscreen -or $at.IsEmpty) { return $false }
            $rect = [int[]]($at.Left, $at.Top, $at.Right, $at.Bottom)
            Test-Inside $rect ([SettingsVerify]::ScreenOf($rect))
        } 1000
        if (-not $seen) { $option.Current.Name }
    }
    [pscustomobject]@{ Names = @($options | ForEach-Object { $_.Current.Name }) -join ','; Hidden = @($hidden) -join ',' }
    ($options | Where-Object { $_.Current.Name -eq $name }).GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern).Select()
    $list.Collapse()
}
# 選單打開過以後，選項可能還查得到；它們在 Switch-Language 已經比對過，這裡不算。
function Get-PageWords { @(Get-Words | Where-Object { $_ -notin (@('跟隨系統', 'Use system setting') + $languageNames) }) }
function Wait-Renamed([string]$new, [string]$old) {
    Wait-Until { (Test-Path (Join-Path $temp "shortcuts\$new.lnk")) -and -not (Test-Path (Join-Path $temp "shortcuts\$old.lnk")) }
}
# 從選單換一種語言。$system 是換之前「跟隨系統」的文字，$value 是存進設定檔的值，$title 是新的視窗標題。
function Switch-Language($box, [string]$name, [string]$system, [string]$value, [string]$title) {
    $old = $settingsName
    # 看過群組的選單後，設定視窗已經不在最前面，先把它帶回來。
    $null = Invoke-Pop '--settings'
    $null = Wait-Settings
    $options = Select-Language $box $name
    $script:settingsName = $title
    $titled = Wait-Settings
    $focused = Wait-Until { $box.Current.HasKeyboardFocus }
    $stored = [IO.File]::ReadAllText($settingsFile).Trim()
    $listed = $options.Names -ceq ((@($system) + $languageNames) -join ',') -and -not $options.Hidden
    Check "選 ${name}：10 個選項都看得到或捲得到，視窗標題馬上換，焦點還在選單上" ($listed -and $titled -and $focused -and $stored -ceq ('{ "language": "' + $value + '" }')) "選項「$($options.Names)」，看不到「$($options.Hidden)」，標題=$titled，焦點=$focused，$stored"
    Check "選 ${name}：設定捷徑的檔名跟著換" (Wait-Renamed $title $old) "$title.lnk"
}
# 換成英文、德文（最後一項）、日文再換回來，設定視窗與背景程式都不重新啟動。會打開視窗、選單與訊息，都會搶走前景；執行前要先安裝，並設定要放圖示。
function Check-Language {
    Write-Host '--- 換語言'
    $watch = [Diagnostics.Stopwatch]::StartNew()
    Write-Groups
    Write-Settings '{ "language": "zh-Hant" }'
    $process = Start-Pop '--background'
    $icon = Wait-Icon $process
    # 背景程式要先用過中文，之後的英文才看得出是重讀來的。
    $first = Read-IconNames $icon
    Check '換語言之前，右下角的選單是繁體中文' ($first -ceq '設定…,結束') $first

    $null = Start-Pop '--settings'
    $null = Wait-Settings
    Select-Named '一般' 'ListItem'
    $null = Wait-Until { Find-Named '語言（Language）' 'ComboBox' }
    $box = Find-Named '語言（Language）' 'ComboBox'
    $before = Get-PageWords
    # 兩個開關都會顯示「開啟」，所以直接讀這一個的狀態。
    $state = if ((Find-Named '開機時自動啟動' 'Button').GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Current.ToggleState -eq 'On') { 'On' } else { 'Off' }
    Switch-Language $box 'English' '跟隨系統' 'en' 'TaskbarPop Settings'
    # ’ 在 PowerShell 裡也是單引號，要寫兩個。
    Check-Words '換成英文的導覽與一般頁' ('Groups', 'Appearance', 'General', 'Changes apply right away', 'Language', 'Changes apply right away. Group and app names aren’’t translated.', 'Start with Windows', 'Makes the first click after startup fast. When off, the first click takes about 1 second.', $state, 'Switch to open windows', 'Clicking an app that’’s already open brings its window to the front. Shift + click launches it again. When off, every click launches the app.', 'On', 'Group shortcuts', 'You can also Shift + right-click a shortcut and choose “Pin to taskbar”.', 'Open folder', 'Settings file', 'For editing the text file yourself. This window updates when you save it.', 'Open groups.json') (Get-PageWords)
    Check-Menus '換成英文' $icon 'Settings…,Exit' 'Run as administrator,Always run as administrator,Circles,Arc,Icons only,Settings…'

    $null = Start-Pop '--group', 'gone'
    $null = Wait-Until { Get-Message } 10000
    $text = Get-Message
    Close-Message
    # 訊息關閉後，原本就開著的設定視窗會回到最前面。
    Check '不存在的群組顯示英文訊息' ((Wait-Settings) -and $text -ceq 'Group “gone” wasn’’t found.') $text

    Switch-Language $box 'Deutsch' 'Use system setting' 'de' 'TaskbarPop-Einstellungen'
    Check-Menus '換成德文' $icon 'Einstellungen…,Beenden' 'Als Administrator ausführen,Immer als Administrator ausführen,Kreise,Bogen,Nur Symbole,Einstellungen…'
    Switch-Language $box '日本語' 'Systemeinstellung verwenden' 'ja' 'TaskbarPop の設定'
    Check-Menus '換成日文' $icon '設定…,終了' '管理者として実行,常に管理者として実行,円形,扇形,アイコンのみ,設定…'

    Switch-Language $box '繁體中文' 'システム設定を使用' 'zh-Hant' 'TaskbarPop 設定'
    Check-Words '換回繁體中文後和原本相同' $before (Get-PageWords)
    Check-Menus '換回繁體中文' $icon '設定…,結束' '以系統管理員身分執行,永遠以系統管理員身分執行,圓形底,扇形底板,只有圖示,設定…'

    $running = @(Get-Pop | Where-Object { $_.CommandLine -notmatch ' --settings' })
    $same = $running.Count -eq 1 -and $running[0].ProcessId -eq $process.Id
    $code = Invoke-Pop '--exit'
    Check '換語言時背景程式沒有重新啟動；結束後不留圖示與程序' ($same -and $code -eq 0 -and @(Get-Pop).Count -eq 0 -and $icon.Ms -ge 0 -and -not [SettingsVerify]::HasIcon($icon.Window)) "同一個程序=$same，結束碼 $code"
    $seconds = $watch.Elapsed.TotalSeconds
    Check '換語言這一段在 30 秒內' ($seconds -le 30) ('{0:0.0} 秒' -f $seconds)
}
function Stop-Test {
    $null = Invoke-Pop '--exit'
    $env:TASKBARPOP_HOME, $env:TASKBARPOP_TRACE, $env:TASKBARPOP_TRAY = $previous
    if ($script:failed -eq 0) { Remove-Item $temp -Recurse -Force }
    else { Write-Host "記錄留在 $temp" }
}
function Exit-Test {
    Check '真的開始功能表前後相同' ($startMenu -ceq (Get-StartMenu)) ("{0} 個檔案" -f @($startMenu -split "`n" | Where-Object { $_ -match ' [0-9A-F]{64}$' }).Count)
    Write-Host "失敗 $($script:failed) 項"
    exit $(if ($script:failed) { 1 } else { 0 })
}

# 還沒建立暫存資料夾、改環境變數或啟動程式，等不到就直接離開。
if (-not $BackgroundOnly) {
    Write-Host '等電腦閒置 10 秒、前景也不是全螢幕程式（最多等 5 分鐘）'
    if (-not (Wait-Until { [SettingsVerify]::IdleSeconds() -ge 10 -and -not [SettingsVerify]::FullScreen() } 300000)) {
        Write-Host '有人在用電腦，這次沒有執行檢查。'
        exit 2
    }
}
$null = New-Item -ItemType Directory $temp
Write-Settings '{ "language": "zh-Hant" }'
[SettingsVerify]::WatchForeground($Exe)

$startMenu = Get-StartMenu
$previous = $env:TASKBARPOP_HOME, $env:TASKBARPOP_TRACE, $env:TASKBARPOP_TRAY
$env:TASKBARPOP_HOME = $temp
$env:TASKBARPOP_TRACE = '1'
# 檢查圖示時才放。
$env:TASKBARPOP_TRAY = $null
if ($BackgroundOnly) {
    try {
        Check-Icon
        Check '沒有錯誤記錄' (-not (Test-Path (Join-Path $temp 'error.log')))
    }
    finally { Stop-Test }
    Exit-Test
}
if ($LanguageOnly) {
    try {
        Check-Install
        $env:TASKBARPOP_TRAY = '1'
        Check-Language
        Check '沒有錯誤記錄' (-not (Test-Path (Join-Path $temp 'error.log')))
    }
    finally { Stop-Test }
    Exit-Test
}
try {
    Check-Install

    Write-Host '--- 背景啟動後第一次點擊的反應時間'
    $times = @()
    $visible = 0
    for ($i = 0; $i -lt 5; $i++) {
        $null = Start-Pop '--background'
        $null = Wait-Until { @(Get-Trace ' 預演收合').Count -gt $i } 15000
        Start-Sleep -Milliseconds 300
        $visible += @(Get-Process TaskbarPop | Where-Object { $_.Path -eq $Exe -and $_.MainWindowHandle -ne 0 }).Count
        if ($i -eq 0) { $again = Invoke-Pop '--background'; Check '已經在背景時再執行一次會直接結束' ($again -eq 0 -and @(Get-Pop).Count -eq 1) }
        $null = Start-Pop '--group', 'dev'
        $null = Wait-Until { @(Get-Trace ' Circle Soft 展開').Count -gt $i } 10000
        $line = @(Get-Trace ' Circle Soft 展開')[$i]
        $times += [double]([regex]::Match($line, ' 反應時間=([\d.]+)').Groups[1].Value)
        $null = Invoke-Pop '--exit'
    }
    $sorted = @($times | Sort-Object)
    Check '中位數 300ms 以內' ($sorted.Count -eq 5 -and $sorted[0] -gt 0 -and $sorted[2] -le 300) ("各次 {0}ms，中位數 {1}ms" -f ($times -join ', '), $sorted[2])
    Check '背景啟動不出現視窗' ($visible -eq 0)

    Write-Host '--- 只有一個設定視窗'
    Start-Process (Join-Path $temp "shortcuts\$settingsName.lnk")
    Check '從捷徑打開設定視窗，拿到焦點' (Wait-Settings)
    $window = @(Get-OwnWindows $settingsName)[0]
    $first = (Get-SettingsProcess)[0].ProcessId
    $window.GetCurrentPattern([Windows.Automation.WindowPattern]::Pattern).SetWindowVisualState('Minimized')
    $null = Wait-Until { -not (Test-Focused $window) }
    $second = Invoke-Pop '--settings', 'dev'
    $focused = Wait-Settings
    $running = @(Get-SettingsProcess)
    Check '再開一次會把原本的視窗帶回最前面' ($second -eq 0 -and $focused -and $running.Count -eq 1 -and $running[0].ProcessId -eq $first -and @(Get-OwnWindows $settingsName).Count -eq 1)

    $code = Invoke-Pop '--exit'
    Check '--exit：只有設定視窗' ($code -eq 0 -and @(Get-Pop).Count -eq 0) "結束碼 $code"

    Write-Host '--- 從群組打開'
    $null = Start-Pop '--group', 'dev'
    $null = Wait-Until { Test-Focused @(Get-OwnWindows 'TaskbarPop - 開發')[0] } 10000
    Start-Sleep -Milliseconds 800
    $fan = @(Get-OwnWindows 'TaskbarPop - 開發')[0]
    # 按鍵會送到前景視窗，確定是自己的才送。
    if (Test-Focused $fan) {
        $button = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::ControlTypeProperty), ([Windows.Automation.ControlType]::Button)
        $fan.FindFirst('Descendants', $button).SetFocus()
        [SettingsVerify]::keybd_event(93, 0, 1, [UIntPtr]::Zero)
        [SettingsVerify]::keybd_event(93, 0, 3, [UIntPtr]::Zero)
        # 最上面有哪幾項依 App 而定，所以用名稱找，才不會按到別的。
        $null = Wait-Until { @(Get-MenuItems).Count -gt 0 }
        Start-Sleep -Milliseconds 300
        @(Get-MenuItems | Where-Object { $_.Current.Name -ceq '設定…' })[0].GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
        $focused = Wait-Settings
        $line = @(Get-SettingsProcess)[0].CommandLine
        Check '選單的「設定…」打開設定視窗，拿到焦點，展開的群組收合' ($focused -and $line -match ' --settings dev$' -and @(Get-OwnWindows 'TaskbarPop - 開發').Count -eq 0) $line
    }
    else { Check '選單的「設定…」' $false '展開的視窗沒有拿到焦點，沒有送按鍵' }

    $code = Invoke-Pop '--exit'
    Check '--exit：兩個都在執行' ($code -eq 0 -and @(Get-Pop).Count -eq 0) "結束碼 $code"

    $null = Start-Pop '--group', 'empty'
    $focused = Wait-Settings
    $line = @(Get-SettingsProcess)[0].CommandLine
    Check '點空群組直接打開設定視窗並指定那一組' ($focused -and $line -match ' --settings empty$' -and $null -eq (Get-Message)) $line
    $null = Close-Settings
    $resident = @(Get-Pop).Count
    $code = Invoke-Pop '--exit'
    Check '--exit：只有常駐' ($resident -eq 1 -and $code -eq 0 -and @(Get-Pop).Count -eq 0) "結束碼 $code"

    $null = Start-Pop '--group', 'gone'
    $null = Wait-Until { Get-Message } 10000
    $text = Get-Message
    $before = @(Get-SettingsProcess).Count
    Close-Message
    Check '不存在的群組：先顯示訊息，關閉後打開設定視窗' ($text -eq '找不到群組「gone」。' -and $before -eq 0 -and (Wait-Settings)) $text
    $null = Close-Settings

    Write-Groups @(@{ id = 'BAD'; name = '壞的'; items = @(@{ name = 'x'; path = 'x' }) })
    $null = Start-Pop '--group', 'dev'
    $opened = Wait-Until { @(Get-OwnWindows 'TaskbarPop - 開發').Count -eq 1 }
    Start-Sleep -Milliseconds 800
    $early = Get-Message
    $null = Start-Pop '--group', 'dev'
    $null = Wait-Until { Get-Message }
    $text = Get-Message
    $before = @(Get-SettingsProcess).Count
    Close-Message
    Check '設定檔有錯：照樣展開，收合並關閉訊息後打開設定視窗' ($opened -and $null -eq $early -and $text -match '第 3 個群組的 id「BAD」不能用' -and $before -eq 0 -and (Wait-Settings)) $text
    $null = Close-Settings
    $null = Start-Pop '--group', 'dev'
    $null = Wait-Until { @(Get-OwnWindows 'TaskbarPop - 開發').Count -eq 1 }
    Start-Sleep -Milliseconds 800
    $null = Start-Pop '--group', 'dev'
    $null = Wait-Until { @(Get-OwnWindows 'TaskbarPop - 開發').Count -eq 0 }
    Start-Sleep -Milliseconds 1000
    Check '同一份錯誤只處理一次' ($null -eq (Get-Message) -and @(Get-SettingsProcess).Count -eq 0)

    $null = Start-Pop '--group', 'gone'
    $null = Wait-Until { Get-Message }
    $code = Invoke-Pop '--exit'
    Start-Sleep -Milliseconds 500
    Check '--exit：訊息還開著也會結束，不會再打開設定視窗' ($code -eq 0 -and @(Get-Pop).Count -eq 0) "結束碼 $code"

    Write-Host '--- 群組頁'
    Remove-Item $groupsFile
    Remove-Item (Join-Path $temp 'backups') -Recurse -ErrorAction SilentlyContinue
    # 名稱依系統語言而不同，所以從已安裝清單查。
    $apps = @((New-Object -ComObject Shell.Application).Namespace('shell:AppsFolder').Items() | ForEach-Object { [pscustomobject]@{ Name = $_.Name; Id = $_.Path } })
    $explorer = @($apps | Where-Object { $_.Id -eq 'Microsoft.Windows.Explorer' })[0]
    $second = @($apps | Where-Object { $_.Id -match '!' -and $_.Name -ne $explorer.Name } | Group-Object Name | Where-Object { $_.Count -eq 1 })[0].Group[0]
    $frame = '群組', '外觀', '一般', '變更會立即生效', '新增群組'
    $detail = '名稱', '更換群組圖示', '更換圖示', '刪除群組', '顯示在工作列', '加入 App', '瀏覽檔案…'
    $empty = '先加入至少一個 App。', '0／12', '按「加入 App」，或把檔案、捷徑拖進來。', '至少要有一個 App，群組才會出現。'
    $row = '拖曳調整順序，或按上下鍵', '顯示名稱', '從群組移除'

    $null = Start-Pop '--settings'
    $null = Wait-Settings
    Check-Words '沒有群組' ($frame + '還沒有群組，按左邊的「新增群組」開始。') (Get-Words)

    Press '新增群組'
    $created = Wait-Until { (Get-Names (Get-Groups)) -eq '新群組' }
    $id = @(Get-Groups)[0].id
    $box = Find-Named '名稱' 'Edit'
    $selected = $box.GetCurrentPattern([Windows.Automation.TextPattern]::Pattern).GetSelection()[0].GetText(-1)
    Check '新增群組：寫進檔案，名稱全選' ($created -and $id -cmatch '^g-[0-9a-f]{8}$' -and $box.Current.HasKeyboardFocus -and $selected -eq '新群組') "id=$id，選取=$selected"
    Check-Words '空的群組' ($frame + $detail + '新群組' + '還沒有 App' + $empty) (Get-Words)

    Press '加入 App'
    $null = Wait-Until { @(Find-Apps).Count -gt 0 }
    $search = Find-Named '搜尋已安裝的 App' 'Edit'
    $focused = Wait-Until { $search.Current.HasKeyboardFocus }
    $search.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue('沒有這個 App')
    $null = Wait-Until { Find-Named '找不到這個 App，可以改用「瀏覽檔案…」選擇執行檔。' }
    $panel = '加入 App 到「新群組」', '搜尋已安裝的 App', '取消', '加入', '還可以加 12 個', '找不到這個 App，可以改用「瀏覽檔案…」選擇執行檔。'
    # 後面的群組頁還在，只看多出來的。
    $behind = $frame + $detail + '新群組' + '還沒有 App' + $empty
    Check-Words '加入 App 面板' $panel @(Get-Words | Where-Object { $behind -cnotcontains $_ })
    foreach ($app in $second, $explorer) {
        $search.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue($app.Name.ToUpper())
        $null = Wait-Until { Find-Named $app.Name 'CheckBox' }
        (Find-Named $app.Name 'CheckBox').GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle()
    }
    $note = [bool](Find-Named '還可以加 10 個')
    Press '加入 2 個'
    $added = Wait-Until { @(@(Get-Groups)[0].items).Count -eq 2 }
    $items = @(@(Get-Groups)[0].items)
    Check '搜尋並加入兩個 App，順序照勾選的順序' ($focused -and $note -and $added -and $items[0].appId -eq $second.Id -and $items[1].appId -eq $explorer.Id -and (Get-Names $items) -eq "$($second.Name),$($explorer.Name)") (Get-Names $items)

    Press '加入 App'
    $null = Wait-Until { @(Find-Apps).Count -gt 0 }
    (Find-Named '搜尋已安裝的 App' 'Edit').GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue($explorer.Name)
    $null = Wait-Until { (Find-Named $explorer.Name 'CheckBox') -and -not (Find-Named $second.Name 'CheckBox') }
    $check = Find-Named $explorer.Name 'CheckBox'
    $state = "$($check.Current.ItemStatus) $($check.Current.IsEnabled) $($check.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Current.ToggleState)"
    $sent = Send-Key 27
    Check '已經在群組裡的打勾、不能改；按 Esc 關閉面板' ($state -eq '已加入 False On' -and $sent -and (Wait-Until { @(Find-Apps).Count -eq 0 })) $state

    $watch = [Diagnostics.Stopwatch]::StartNew()
    Set-Text (Find-Named '名稱' 'Edit') '工作'
    $renamed = Wait-Until { (Get-Names (Get-Groups)) -eq '工作' }
    $saved = $watch.ElapsedMilliseconds
    $linked = Wait-Until { (Test-Path (Join-Path $temp 'shortcuts\工作.lnk')) -and -not (Test-Path (Join-Path $temp 'shortcuts\新群組.lnk')) }
    $done = $watch.ElapsedMilliseconds - $saved
    Check '改群組名稱：停下來就存檔，1 秒內重建捷徑' ($renamed -and $linked -and $done -le 1000) "存檔 ${saved}ms，捷徑再 ${done}ms"
    $box = Find-Named '名稱' 'Edit'
    Set-Text $box ('長' * 41)
    Start-Sleep -Milliseconds 700
    $typing = Get-Text $box
    $kept = Get-Names (Get-Groups)
    (Find-Named '新增群組' 'Button').SetFocus()
    $back = Wait-Until { (Get-Text $box) -eq '工作' }
    $said = [bool](Find-Named '名稱最多 40 個字。')
    Check '群組名稱太長不會存，離開欄位後還原並提示' ($typing.Length -eq 41 -and $kept -eq '工作' -and $back -and $said -and (Get-Names (Get-Groups)) -eq '工作') "$kept，提示=$said"
    if ($said) { Press '知道了' }
    $names = @(Find-All 'Edit' | Where-Object { $_.Current.Name -eq '顯示名稱' })
    Set-Text $names[1] '檔案'
    $changed = Wait-Until { (Get-Names @(Get-Groups)[0].items) -eq "$($second.Name),檔案" }
    # 離開欄位才算改完，之後清空要還原成新的名稱。
    (Find-Named '新增群組' 'Button').SetFocus()
    Check '改 App 名稱' ($changed -and (Get-Text $names[1]) -eq '檔案') (Get-Names @(Get-Groups)[0].items)
    Set-Text $names[1] ''
    Start-Sleep -Milliseconds 700
    $kept = Get-Names @(Get-Groups)[0].items
    (Find-Named '新增群組' 'Button').SetFocus()
    $back = Wait-Until { (Get-Text $names[1]) -eq '檔案' }
    Check '名稱清空不會存，離開欄位後還原' ($kept -eq "$($second.Name),檔案" -and $back -and (Get-Names @(Get-Groups)[0].items) -eq $kept) $kept

    # 等釘選狀態查完；Windows 支援由程式釘選，所以不會出現說明列。
    Start-Sleep -Milliseconds 1000
    $pin = Find-Named '顯示在工作列' 'CheckBox'
    $state = if ($pin) { "$($pin.Current.IsEnabled) $($pin.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Current.ToggleState)" }
    Check '用暫存資料夾執行時，「顯示在工作列」看得到但不能按' ($state -eq 'False Off') $state
    # 盾牌只有支援的 App 才有，$second 是哪一個 App 依電腦而定。
    $shield = if (Find-Named "永遠以系統管理員身分執行「$($second.Name)」" 'Button') { '永遠以系統管理員身分執行', "永遠以系統管理員身分執行「$($second.Name)」" } else { @() }
    Check-Words '有 App 的群組，捷徑做好但還沒釘選' ($frame + $detail + $row + $shield + '工作' + '2 個 App' + '2／12' + "更換「$($second.Name)」的圖示" + '更換「檔案」的圖示' + "調整「$($second.Name)」的順序" + "移除「$($second.Name)」" + '調整「檔案」的順序' + '移除「檔案」') (Get-Words)

    $grip = Find-Named "調整「$($second.Name)」的順序" 'Button'
    $at = $grip.Current.BoundingRectangle
    $front = Test-Focused (Get-Window)
    if ($front) { [SettingsVerify]::Drag([int]($at.X + $at.Width / 2), [int]($at.Y + $at.Height / 2), [int]($at.Height * 1.3)) }
    Check '用滑鼠拖曳把手調整順序' ($front -and (Wait-Until { (Get-Names @(Get-Groups)[0].items) -eq "檔案,$($second.Name)" })) (Get-Names @(Get-Groups)[0].items)
    (Find-Named "調整「$($second.Name)」的順序" 'Button').SetFocus()
    $sent = Send-Key 38
    $up = Wait-Until { (Get-Names @(Get-Groups)[0].items) -eq "$($second.Name),檔案" }
    $null = Send-Key 38
    Start-Sleep -Milliseconds 600
    $stayed = (Get-Names @(Get-Groups)[0].items) -eq "$($second.Name),檔案"
    $null = Send-Key 40
    $down = Wait-Until { (Get-Names @(Get-Groups)[0].items) -eq "檔案,$($second.Name)" }
    $focus = $automation::FocusedElement.Current.Name
    Check '用鍵盤調整順序，焦點跟著走，到頂就停住' ($sent -and $up -and $stayed -and $down -and $focus -eq "調整「$($second.Name)」的順序") "上移=$up，停住=$stayed，下移=$down，焦點=$focus"

    $before = Get-File
    Press '移除「檔案」'
    $removed = Wait-Until { (Get-Names @(Get-Groups)[0].items) -eq $second.Name }
    $said = [bool](Find-Named '已移除「檔案」。')
    Press '復原'
    Check '移除 App 後復原，檔案和移除前相同' ($removed -and $said -and (Wait-Until { (Get-File) -ceq $before }))

    Press '新增群組'
    $null = Wait-Until { (Get-Names (Get-Groups)) -eq '工作,新群組' }
    (Find-Named '工作' 'ListItem').GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern).Select()
    $null = Wait-Until { (Get-Text (Find-Named '名稱' 'Edit')) -eq '工作' }
    $before = Get-File
    Press '刪除群組'
    $removed = Wait-Until { (Get-Names (Get-Groups)) -eq '新群組' }
    $said = [bool](Find-Named '已刪除「工作」。')
    $unlinked = Wait-Until { -not (Test-Path (Join-Path $temp 'shortcuts\工作.lnk')) }
    Press '復原'
    Check '刪除群組後復原，id、項目與順序和刪除前相同' ($removed -and $said -and $unlinked -and (Wait-Until { (Get-File) -ceq $before }) -and @(Get-Groups)[0].id -eq $id -and (Wait-Until { Test-Path (Join-Path $temp 'shortcuts\工作.lnk') }))

    $fan = Open-Group $id '工作'
    $shown = if ($fan) { @($fan.FindAll('Descendants', (New-Object Windows.Automation.PropertyCondition $automation::ControlTypeProperty, ([Windows.Automation.ControlType]::Button))) | ForEach-Object { $_.Current.Name }) -join ',' }
    Check '展開的名稱與順序和設定檔一致' ($shown -eq (Get-Names @(Get-Groups)[0].items) -and $shown -eq "檔案,$($second.Name)") $shown
    if ($fan) { $null = Start-Pop '--group', $id }
    $null = Wait-Until { @(Get-OwnWindows 'TaskbarPop - 工作').Count -eq 0 }

    Write-Host '--- 外觀頁'
    # 展開時設定視窗已經不在最前面，這裡把它帶回來。
    $null = Invoke-Pop '--settings', $id
    $null = Wait-Settings
    Save-Shot '群組'
    Press '加入 App'
    $null = Wait-Until { @(Find-Apps).Count -gt 0 }
    Start-Sleep -Milliseconds 500
    Save-Shot '加入 App'
    Press '取消'
    Select-Named '外觀' 'ListItem'
    $null = Wait-Until { Find-Named '再播一次' 'Button' }
    $choices = '圓形底', '每個 App 有自己的圓形底板', '扇形底板', '整組共用一條弧形底板', '只有圖示', '沒有底板，圖示較大', '絲滑', '平順停下，不回彈', '絲滑微彈', '停下前輕輕彈一下', 'Q 彈', '回彈比較明顯', '跟隨系統', '和 Windows 的設定一致', '淺色', '一律用淺色', '深色', '一律用深色'
    # 主題在最下面，要捲下去才看得到。
    $words = @(Get-Words)
    Set-Scroll 100
    $words = @($words + (Get-Words) | Select-Object -Unique)
    Set-Scroll 0
    Check-Words '外觀頁' ('群組', '外觀', '一般', '變更會立即生效', '風格', '動畫手感', '主題', '預覽', '再播一次' + $choices) $words
    $default = Get-Look
    Write-Settings '{ "style": "fan", "note": 1, "language": "zh-Hant" }'
    $followed = Wait-Until { (Get-Look) -eq '扇形底板+絲滑微彈+跟隨系統' }
    Select-Named 'Q 彈' 'RadioButton'
    $stored = [IO.File]::ReadAllText($settingsFile).Trim()
    Check '在別處換成扇形底板會跟著更新，再選 Q 彈兩個都留著' ($default -eq '圓形底+絲滑微彈+跟隨系統' -and $followed -and $stored -eq '{ "style": "fan", "note": 1, "language": "zh-Hant", "feel": "bouncy" }' -and (Get-Look) -eq '扇形底板+Q 彈+跟隨系統') $stored
    Start-Sleep -Milliseconds 1500
    Save-Shot '外觀'
    Measure-Open 'Fan Bouncy'
    Select-Named '絲滑' 'RadioButton'
    Start-Sleep -Milliseconds 1500
    Measure-Open 'Fan Smooth'

    Write-Host '--- 主題'
    Check-Theme '淺色' 'light' $true $true
    Check-Theme '深色' 'dark' $false $false
    # 關掉再打開，不進外觀頁。
    $null = Close-Settings
    $null = Start-Pop '--settings'
    $opened = Wait-Settings
    Start-Sleep -Milliseconds 800
    $dark = Get-Shade
    [IO.File]::WriteAllText($settingsFile, [IO.File]::ReadAllText($settingsFile).Replace('"dark"', '"light"'))
    $followed = Wait-Until { Test-Shade (Get-Shade) $true }
    $light = Get-Shade
    Check '重新打開時就是存好的主題；沒進過外觀頁，從檔案改也會跟著換' ($opened -and (Test-Shade $dark $false) -and $followed) "打開時亮度 $dark，從檔案改成淺色後 $light"
    Save-Shot '群組 淺色'
    Select-Named '外觀' 'ListItem'
    $null = Wait-Until { Find-Named '再播一次' 'Button' }
    # 兩個設定分開比對；沒有值時展開端當成深色，設定視窗由 WPF 當成淺色。只讀，不改使用者的設定。
    $personalize = Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
    Write-Host "  Windows 的設定：AppsUseLightTheme=$($personalize.AppsUseLightTheme)，SystemUsesLightTheme=$($personalize.SystemUsesLightTheme)"
    Check-Theme '跟隨系統' 'system' ($personalize.AppsUseLightTheme -ne 0) ($personalize.SystemUsesLightTheme -eq 1)

    Write-Host '--- 一般頁'
    $null = Invoke-Pop '--settings'
    $null = Wait-Settings
    Select-Named '一般' 'ListItem'
    $null = Wait-Until { Find-Named '打開 groups.json' 'Button' }
    $switch = Find-Named '開機時自動啟動' 'Button'
    # 這裡讀到的是使用者真正的狀態，開或關都有可能；用暫存資料夾執行，所以一定不能按。
    $state = if ($switch.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Current.ToggleState -eq 'On') { '開啟' } else { '關閉' }
    Check-Words '一般頁' ('群組', '外觀', '一般', '變更會立即生效', '語言（Language）', '改了會馬上生效。群組和 App 的名稱不會翻譯。', '開機時自動啟動', '開機後第一次點群組就會很快。關閉時，第一次大約要等 1 秒。', $state, '切換到已開的視窗', '點開著的 App 會回到它的視窗；按住 Shift 點會再啟動一次。關閉時，每次點都會啟動。', '開啟', '群組捷徑', '也可以在捷徑上按 Shift + 右鍵，選「釘選到工作列」。', '打開資料夾', '設定檔', '想直接編輯文字檔時使用，存檔後這裡會跟著更新。', '打開 groups.json') (Get-Words)
    Check '用暫存資料夾執行時，開機啟動的開關不能按' (-not $switch.Current.IsEnabled -and (Find-Named '打開 groups.json' 'Button').Current.IsEnabled)
    Save-Shot '一般'

    Write-Host '--- 只用鍵盤'
    (Find-Named '一般' 'ListItem').SetFocus()
    $null = Send-Key 38
    $null = Wait-Until { Find-Named '再播一次' 'Button' }
    $null = Send-Key 38
    $null = Wait-Until { Find-Named '新增群組' 'Button' }
    $step1 = Move-Focus { param($now) $now.Name -eq '新增群組' }
    $null = Send-Key 32
    $step2 = Wait-Until { (Get-Names (Get-Groups)) -eq '工作,新群組,新群組 2' }
    $step3 = Move-Focus { param($now) $now.Name -eq '加入 App' }
    Save-Shot '鍵盤焦點'
    $null = Send-Key 32
    $null = Wait-Until { @(Find-Apps).Count -gt 0 }
    $step4 = Move-Focus { param($now) $now.ControlType -eq [Windows.Automation.ControlType]::CheckBox }
    $picked = $automation::FocusedElement.Current.Name
    $null = Send-Key 32
    $step5 = Move-Focus { param($now) $now.Name -eq '加入 1 個' }
    $null = Send-Key 32
    $step6 = Wait-Until { $picked -and (Get-Names @(Get-Groups)[2].items) -eq $picked }
    Check '只用鍵盤新增群組並加入 App' ($step1 -and $step2 -and $step3 -and $step4 -and $step5 -and $step6) "$step1,$step2,$step3,$step4,$step5,$step6，加入「$picked」"

    # 在別處改檔案，畫面要自己跟上。
    $good = @{ groups = @(@{ id = 'full'; name = '放滿'; items = @(1..12 | ForEach-Object { @{ name = "App $_"; path = "D:\x\$_.exe" } }) }) } | ConvertTo-Json -Depth 5
    [IO.File]::WriteAllText($groupsFile, $good)
    $followed = Wait-Until { Find-Named '已經放滿 12 個' }
    $buttons = @('加入 App', '瀏覽檔案…' | ForEach-Object { (Find-Named $_ 'Button').Current.IsEnabled }) -join ','
    Check '在別處改檔案會跟著更新；放滿 12 個時兩個按鈕不能按' ($followed -and $buttons -eq 'False,False') $buttons
    [IO.File]::WriteAllText($groupsFile, '{ "groups": 1 }')
    $locked = Wait-Until { Find-Named '打開 groups.json' }
    Check-Words '設定檔有錯' ('群組', '外觀', '一般', '變更會立即生效', 'groups.json 有錯，修好前不能在這裡改群組。', 'groups.json 裡沒有 groups 清單。', '打開 groups.json') (Get-Words)
    [IO.File]::WriteAllText($groupsFile, $good)
    Check '設定檔有錯時鎖住，修好後自動恢復' ($locked -and (Wait-Until { Find-Named '已經放滿 12 個' }))

    Set-Text (Find-Named '名稱' 'Edit') '馬上結束'
    $code = Invoke-Pop '--exit'
    Check '改名後立刻 --exit，改動先存好，捷徑也做好' ($code -eq 0 -and @(Get-Pop).Count -eq 0 -and (Get-Names (Get-Groups)) -eq '馬上結束' -and (Test-Path (Join-Path $temp 'shortcuts\馬上結束.lnk'))) "結束碼 $code，$(Get-Names (Get-Groups))"
    $backups = @(Get-ChildItem (Join-Path $temp 'backups') -ErrorAction SilentlyContinue | ForEach-Object { $_.Name })
    Check '改動前有備份' (@($backups | Where-Object { $_ -match '^groups-\d{8}-\d{6}(-\d+)?\.json$' }).Count -ge 1) ($backups -join ', ')

    [IO.File]::WriteAllText((Join-Path $temp 'groups.json'), '{ "groups": [] }')
    $install = Start-Pop '--install', '--no-open'
    $null = $install.Handle
    $null = Wait-Until { Get-Message }
    $text = Get-Message
    Close-Message
    $install.WaitForExit()
    Check '沒有任何群組時安裝會引導到設定' ($install.ExitCode -eq 0 -and $text -eq '還沒有任何群組。請打開「TaskbarPop 設定」加入。') $text

    Start-Process (Join-Path $temp "shortcuts\$settingsName.lnk")
    $opened = (Wait-Settings) -and (Find-Named '還沒有群組，按左邊的「新增群組」開始。')
    $null = Close-Settings
    [IO.File]::WriteAllText($groupsFile, '{ "groups": 1 }')
    Start-Process (Join-Path $temp "shortcuts\$settingsName.lnk")
    Check '沒有群組、設定檔有錯時，都能從捷徑打開設定視窗' ($opened -and (Wait-Settings) -and (Find-Named '打開 groups.json' 'Button'))
    $null = Close-Settings

    Check-Icon
    Check-IconMenu
    Check-Language

    Check '沒有錯誤記錄' (-not (Test-Path (Join-Path $temp 'error.log')))
}
finally { Stop-Test }
Exit-Test
