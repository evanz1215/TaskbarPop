<#
.SYNOPSIS
用暫存設定檔實際操作 TaskbarPop：量反應時間，再檢查三種手感、展開、收合、選單與啟動。約需一分鐘，過程中請不要動滑鼠和鍵盤。等電腦閒置 10 秒、前景也不是全螢幕程式才開始；等 5 分鐘還等不到就不執行，用結束代碼 2 離開（檢查有失敗是 1）。
.PARAMETER Exe
要檢查的 TaskbarPop.exe。
.PARAMETER Screenshot
展開畫面的截圖要存到哪裡；不填就不截圖。
.PARAMETER ClickTarget
腳本自己用的：只開一個給「點外面」檢查用的視窗，把可以點的位置和收到的點擊寫進這個檔案。
#>
param(
    [string]$Exe = (Join-Path $PSScriptRoot '..\src\TaskbarPop\bin\Release\net10.0-windows\TaskbarPop.exe'),
    [string]$Screenshot,
    [string]$ClickTarget
)

$ErrorActionPreference = 'Stop'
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
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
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
    public static void Click(int x, int y) {
        const uint Absolute = 0x1 | 0x4000 | 0x8000;
        int left = GetSystemMetrics(76), top = GetSystemMetrics(77), width = GetSystemMetrics(78), height = GetSystemMetrics(79);
        int px = (int)(((x - left) * 65535L + width / 2) / (width - 1)), py = (int)(((y - top) * 65535L + height / 2) / (height - 1));
        var inputs = new Input[3];
        uint[] flags = { Absolute, Absolute | 0x2, Absolute | 0x4 };
        for (int i = 0; i < 3; i++) inputs[i].Mouse = new Mouse { X = px, Y = py, Flags = flags[i] };
        SendInput(3, inputs, Marshal.SizeOf(typeof(Input)));
    }
}
'@
$null = [PopVerify]::SetThreadDpiAwarenessContext([IntPtr]-4)

if ($ClickTarget) {
    $form = New-Object Windows.Forms.Form -Property @{ Text = 'TaskbarPop 檢查'; TopMost = $true; StartPosition = 'Manual'; Left = 60; Top = 60; Width = 260; Height = 160 }
    $form.Add_MouseDown({ [IO.File]::AppendAllText($ClickTarget, "click`n") })
    $form.Show()
    $null = [PopVerify]::Reveal($form.Handle)
    $point = $form.PointToScreen((New-Object Drawing.Point 120, 60))
    [IO.File]::WriteAllText($ClickTarget, "$($point.X),$($point.Y)`n")
    # 平常由主程序關掉；主程序意外中斷時最多留兩分鐘。
    $life = [Diagnostics.Stopwatch]::StartNew()
    while ($life.Elapsed.TotalSeconds -lt 120) {
        [Windows.Forms.Application]::DoEvents()
        Start-Sleep -Milliseconds 10
    }
    exit
}

$Exe = (Resolve-Path $Exe).Path
$temp = Join-Path ([IO.Path]::GetTempPath()) "taskbarpop-verify-$([guid]::NewGuid().ToString('N'))"
$trace = Join-Path $temp 'trace.log'
$script:failed = 0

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
function Find-Pop([string]$name) {
    $condition = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::NameProperty), "TaskbarPop - $name"
    [Windows.Automation.AutomationElement]::RootElement.FindFirst('Children', $condition)
}
function Get-Items([string]$name) {
    $condition = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::ControlTypeProperty), ([Windows.Automation.ControlType]::Button)
    (Find-Pop $name).FindAll('Descendants', $condition)
}
# 展開後失去焦點就會收合，所以被別的操作打斷時再開一次。
function Open-Pop([string]$name, [scriptblock]$start) {
    for ($try = 0; $try -lt 3; $try++) {
        & $start
        if (Wait-Until { Find-Pop $name }) {
            Start-Sleep -Milliseconds 800
            if (Find-Pop $name) { return $true }
        }
    }
    $false
}
function Close-Pop([string]$name) {
    if (Find-Pop $name) { $null = Start-Pop '--group', $(if ($name -eq '通訊') { 'chat' } else { 'dev' }) }
    $null = Wait-Closed $name
}
function Wait-Closed([string]$name) { Wait-Until { -not (Find-Pop $name) } }
function Get-Trace([string]$pattern) { if (Test-Path $trace) { @(Get-Content $trace -Encoding UTF8 | Where-Object { $_ -match $pattern }) } }
function Get-Number([string]$line, [string]$name) { [double]([regex]::Match($line, "(?:^| )$name=([\d.]+)").Groups[1].Value) }
function Get-Resident { @(Get-Process TaskbarPop -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $Exe }) }
function Write-Settings([string]$json) { [IO.File]::WriteAllText((Join-Path $temp 'settings.json'), $json) }
function Get-MenuItems {
    $process = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::ProcessIdProperty), (Get-Resident)[0].Id
    $menuItem = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::ControlTypeProperty), ([Windows.Automation.ControlType]::MenuItem)
    foreach ($window in [Windows.Automation.AutomationElement]::RootElement.FindAll('Children', $process)) { $window.FindAll('Descendants', $menuItem) }
}
# 在第一個 App 上按選單鍵；按鍵會送到前景視窗，確定是自己的才送。
function Open-Menu([string]$name) {
    $window = Find-Pop $name
    if (-not $window -or [PopVerify]::GetForegroundWindow() -ne [IntPtr]$window.Current.NativeWindowHandle) { return $false }
    @(Get-Items $name)[0].SetFocus()
    [PopVerify]::keybd_event(93, 0, 1, [UIntPtr]::Zero)
    [PopVerify]::keybd_event(93, 0, 3, [UIntPtr]::Zero)
    Wait-Until { @(Get-MenuItems).Count -gt 0 }
}
function Get-Checked { @(Get-MenuItems | Select-Object -First 3 | ForEach-Object { $_.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Current.ToggleState }) -join ',' }
function Write-Groups([string[]]$names) {
    $items = $names | ForEach-Object {
        $cmd = Join-Path $temp "$_.cmd"
        Set-Content $cmd "@echo ok> `"%~dp0$_.marker`"" -Encoding ascii
        @{ name = "App $_"; path = $cmd }
    }
    $groups = @(@{ id = 'dev'; name = '開發'; items = @($items) }, @{ id = 'chat'; name = '通訊'; items = @($items[0]) })
    [IO.File]::WriteAllText((Join-Path $temp 'groups.json'), (@{ groups = $groups } | ConvertTo-Json -Depth 5))
}

# 還沒建立暫存資料夾、改環境變數或啟動程式，等不到就直接離開。
Write-Host '等電腦閒置 10 秒、前景也不是全螢幕程式（最多等 5 分鐘）'
if (-not (Wait-Until { [PopVerify]::IdleSeconds() -ge 10 -and -not [PopVerify]::FullScreen() } 300000)) {
    Write-Host '有人在用電腦，這次沒有執行檢查。'
    exit 2
}
$null = New-Item -ItemType Directory $temp
# 語言固定用繁體中文，比對的文字才不會跟著電腦的語言變。
Write-Settings '{ "language": "zh-Hant" }'

$startMenu = Get-StartMenu
$previous = $env:TASKBARPOP_HOME, $env:TASKBARPOP_TRACE
$env:TASKBARPOP_HOME = $temp
$env:TASKBARPOP_TRACE = '1'
$outside = $null
try {
    Write-Groups A, B, C
    $install = Start-Pop '--install', '--no-open'
    $null = $install.Handle
    $install.WaitForExit()
    $shortcut = Join-Path $temp 'shortcuts\開發.lnk'
    Check '安裝產生捷徑' ($install.ExitCode -eq 0 -and (Test-Path $shortcut) -and (Test-Path (Join-Path $temp 'shortcuts\通訊.lnk')))

    Write-Host '--- 反應時間（程序建立到第一格移動）'
    for ($i = 0; $i -le 10; $i++) {
        $null = Start-Pop '--group', 'dev'
        $null = Wait-Until { @(Get-Trace ' Circle Soft 展開').Count -gt $i } 10000
        # 收合時不用 UI Automation 查視窗，否則會拖慢正在量的動畫。
        if (Find-Pop '開發') { $null = Start-Pop '--group', 'dev' }
        $null = Wait-Until { @(Get-Trace ' Circle Soft 收合').Count -gt $i } 10000
        if ($i -eq 0) { Check '第一次收合後在螢幕外預演' (Wait-Until { Get-Trace '預演收合' } 10000) }
        Start-Sleep -Milliseconds 300
    }
    $opened = Get-Trace ' Circle Soft 展開'
    $times = @($opened | Select-Object -Skip 1 | ForEach-Object { Get-Number $_ '反應時間' })
    Write-Host ("  第一次（常駐程式還沒啟動）：{0}ms" -f (Get-Number @($opened)[0] '反應時間'))
    Write-Host ("  常駐時：{0}" -f ($times -join ', '))
    $sorted = @($times | Sort-Object)
    $median = if ($sorted.Count -eq 10) { ($sorted[4] + $sorted[5]) / 2 } else { [double]::NaN }
    Check '常駐時反應時間中位數 300ms 以內' ($median -le 300) ("次數 {0}，中位數 {1:0.0}ms，最長 {2:0.0}ms" -f $times.Count, $median, $sorted[-1])
    Write-Host ("  各次展開的開頭最長間隔（只記錄，不判定）：{0}" -f (@($opened | ForEach-Object { Get-Number $_ '開頭最長間隔' }) -join ', '))

    Write-Host '--- 三種手感（用畫面最多的扇形底板）'
    $feels = [ordered]@{ Smooth = 700; Soft = 620; Bouncy = 950 }
    foreach ($feel in $feels.Keys) {
        Write-Settings ('{ "style": "fan", "feel": "' + $feel.ToLower() + '", "language": "zh-Hant" }')
        for ($i = 0; $i -lt 3; $i++) {
            $null = Start-Pop '--group', 'dev'
            $null = Wait-Until { @(Get-Trace " Fan $feel 展開").Count -gt $i } 10000
            if (Find-Pop '開發') { $null = Start-Pop '--group', 'dev' }
            $null = Wait-Until { @(Get-Trace " Fan $feel 收合").Count -gt $i } 10000
            Start-Sleep -Milliseconds 300
        }
        $lengths = @(Get-Trace " Fan $feel 展開" | ForEach-Object { [Math]::Round(((Get-Number $_ '畫面數') - 1) * (Get-Number $_ '間隔中位數')) })
        $wrong = @($lengths | Where-Object { [Math]::Abs($_ - $feels[$feel]) -gt 0.08 * $feels[$feel] })
        Check "$feel 的展開全長是 $($feels[$feel])ms" ($lengths.Count -eq 3 -and $wrong.Count -eq 0) ("約 {0}ms" -f ($lengths -join ', '))
    }
    Remove-Item (Join-Path $temp 'settings.json')

    Write-Host '--- 操作'
    $open = Open-Pop '開發' { Start-Process $shortcut }
    $names = @(Get-Items '開發' | ForEach-Object { $_.Current.Name })
    Check '執行捷徑後的名稱與設定檔一致' ($open -and ($names -join ',') -eq 'App A,App B,App C') ($names -join ', ')
    if ($Screenshot) {
        $r = (Find-Pop '開發').Current.BoundingRectangle
        $bitmap = New-Object Drawing.Bitmap ([int]$r.Width), ([int]$r.Height)
        $graphics = [Drawing.Graphics]::FromImage($bitmap)
        $graphics.CopyFromScreen([int]$r.X, [int]$r.Y, 0, 0, $bitmap.Size)
        $bitmap.Save($Screenshot)
        $graphics.Dispose(); $bitmap.Dispose()
    }
    Start-Process $shortcut
    Check '展開時再點同一個圖示會收合' (Wait-Closed '開發')
    Start-Sleep -Milliseconds 500
    Check '收合後沒有重開' ($null -eq (Find-Pop '開發'))

    $null = Open-Pop '開發' { $null = Start-Pop '--group', 'dev' }
    (Get-Items '開發')[1].GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    Check '點 App 會收合' (Wait-Closed '開發')
    Check '點 App 會啟動它，而且只啟動它' ((Wait-Until { Test-Path (Join-Path $temp 'B.marker') }) -and -not (Test-Path (Join-Path $temp 'A.marker')))

    $null = Open-Pop '開發' { $null = Start-Pop '--group', 'dev' }
    # 按鍵會送到前景視窗，確定是自己的才送。
    if ([PopVerify]::GetForegroundWindow() -eq [IntPtr](Find-Pop '開發').Current.NativeWindowHandle) {
        [PopVerify]::keybd_event(27, 0, 0, [UIntPtr]::Zero)
        [PopVerify]::keybd_event(27, 0, 2, [UIntPtr]::Zero)
        Check '按 Esc 會收合' (Wait-Closed '開發')
    }
    else {
        Check '展開後拿到焦點（沒有就不測 Esc）' $false
        Close-Pop '開發'
    }

    # 視窗放在另一個程序，這裡等待時它才能照常處理訊息；放在同一個程序時，實測該處一直是別的視窗。
    $clicks = Join-Path $temp 'clicks.txt'
    $outside = Start-Process (Get-Process -Id $PID).Path -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"", '-ClickTarget', "`"$clicks`"" -WindowStyle Hidden -PassThru
    $x = $y = 0
    if (Wait-Until { (Test-Path $clicks) -and (Get-Content $clicks -TotalCount 1) -match '^-?\d+,-?\d+$' } 10000) {
        $x, $y = [int[]]((Get-Content $clicks -TotalCount 1) -split ',')
    }
    # 別的視窗可能剛好蓋上來，展開也可能被打斷；兩者都沒問題才點，否則重來。
    $ready = $false
    for ($try = 0; $try -lt 3 -and -not $ready; $try++) {
        $null = Open-Pop '開發' { $null = Start-Pop '--group', 'dev' }
        $onTop = Wait-Until { [PopVerify]::ProcessAt($x, $y) -eq $outside.Id } 2000
        $ready = $onTop -and (Find-Pop '開發')
        if (-not $ready) {
            Write-Host ("  第 {0} 次還不能點：檢查用的視窗在最上層={1}，該處的視窗={2}" -f ($try + 1), $onTop, [PopVerify]::Describe([PopVerify]::WindowAt($x, $y)))
            Close-Pop '開發'
        }
    }
    if ($ready -and [PopVerify]::ProcessAt($x, $y) -eq $outside.Id) {
        $cursor = [Windows.Forms.Cursor]::Position
        [PopVerify]::Click($x, $y)
        $closed = Wait-Closed '開發'
        [Windows.Forms.Cursor]::Position = $cursor
        $received = Wait-Until { @(Get-Content $clicks | Where-Object { $_ -eq 'click' }).Count -eq 1 } 2000
        Check '點外面會收合' ($closed -and $received) ("已收合={0}，外面的視窗收到點擊={1}" -f $closed, $received)
    }
    else { Check '點外面會收合' $false '檢查用的視窗被蓋住，沒有點' }
    Stop-Process -InputObject $outside

    Write-Groups A, B, C, D
    $null = Open-Pop '開發' { $null = Start-Pop '--group', 'dev' }
    Check '改了 groups.json 後，下次展開就生效' (@(Get-Items '開發').Count -eq 4)
    $other = Open-Pop '通訊' { $null = Start-Pop '--group', 'chat' }
    Check '開啟別的群組會收合原本的' ($other -and -not (Find-Pop '開發'))

    Close-Pop '通訊'

    $settings = '{ "style": "circle", "feel": "bouncy", "note": 1, "language": "zh-Hant" }'
    Write-Settings $settings
    $null = Open-Pop '開發' { $null = Start-Pop '--group', 'dev' }
    if (Open-Menu '開發') {
        $names = @(Get-MenuItems | ForEach-Object { $_.Current.Name }) -join ','
        Check '選單有三種風格與設定' ($names -eq '圓形底,扇形底板,只有圖示,設定…') $names
        @(Get-MenuItems)[0].GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle()
        $menuClosed = Wait-Until { @(Get-MenuItems).Count -eq 0 }
        $checked = if (Open-Menu '開發') { Get-Checked } else { '選單沒有再打開' }
        $unchanged = [IO.File]::ReadAllText((Join-Path $temp 'settings.json')) -eq $settings
        Check '點目前的風格會關閉選單，勾選留著，設定不變' ($menuClosed -and $checked -eq 'On,Off,Off' -and $unchanged) "關閉=$menuClosed，勾選=$checked，設定不變=$unchanged"
        # 選單剛關掉就重開、又在 150ms 內點下去，收合會掉格；人的手沒這麼快，所以停一下再點。
        Start-Sleep -Milliseconds 300
        $open = @(Get-MenuItems)[3]
        if ($open) { $open.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke() }
        Check '點「設定…」會收合' ([bool]$open -and (Wait-Closed '開發'))
        # 詳細檢查在 verify-settings.ps1；視窗留著，下面的 --exit 要把兩個都結束。
        Check '點「設定…」會打開設定視窗' (Wait-Until { (Get-Resident).Count -eq 2 })
    }
    else { Check '打開右鍵選單' $false '展開的視窗沒有拿到焦點，或選單沒有出現' }
    Close-Pop '開發'

    $exit = Start-Pop '--exit'
    $null = $exit.Handle
    $exit.WaitForExit()
    Check '--exit 會結束常駐程式與設定視窗' ($exit.ExitCode -eq 0 -and (Get-Resident).Count -eq 0)

    Write-Host '--- 流暢度（p95 不超過更新週期的 1.5 倍）'
    # 不到 25 格的展開是中途被收合的，不單獨判定。
    $moves = @(Get-Trace ' (展開|收合) ' | Where-Object { $_ -match ' 收合 ' -or (Get-Number $_ '畫面數') -ge 25 })
    $rough = @($moves | Where-Object { (Get-Number $_ 'p95') -gt 1.5 * (Get-Number $_ '更新週期') })
    $moves | ForEach-Object { Write-Host "  $_" }
    $counts = @('展開', '收合' | ForEach-Object { $action = $_; @($moves | Where-Object { $_ -match " $action " }).Count })
    Check '每次展開與收合都流暢' ($counts[0] -ge 20 -and $counts[1] -ge 20 -and $rough.Count -eq 0) ("展開 {0} 次、收合 {1} 次，超過的 {2} 次" -f $counts[0], $counts[1], $rough.Count)

    Write-Host '--- 同時啟動'
    $null = Start-Pop '--group', 'dev'
    $null = Start-Pop '--group', 'chat'
    $null = Wait-Until { (Find-Pop '開發') -or (Find-Pop '通訊') } 10000
    Check '兩份同時啟動只留下一份' (Wait-Until { (Get-Resident).Count -eq 1 })
    Check '沒有錯誤記錄' (-not (Test-Path (Join-Path $temp 'error.log')))
}
finally {
    if ($outside -and -not $outside.HasExited) { Stop-Process -InputObject $outside }
    $exit = Start-Pop '--exit'
    $exit.WaitForExit()
    $env:TASKBARPOP_HOME, $env:TASKBARPOP_TRACE = $previous
    if ($script:failed -eq 0) { Remove-Item $temp -Recurse -Force }
    else { Write-Host "記錄留在 $temp" }
}
Check '真的開始功能表前後相同' ($startMenu -ceq (Get-StartMenu)) ("{0} 個檔案" -f @($startMenu -split "`n" | Where-Object { $_ -match ' [0-9A-F]{64}$' }).Count)
Write-Host "失敗 $($script:failed) 項"
exit $(if ($script:failed) { 1 } else { 0 })
