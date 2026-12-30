#Requires -Version 7.3

<#
.SYNOPSIS
用暫存設定檔實際操作 TaskbarPop：量反應時間，再檢查三種手感、展開、收合、啟動、切換到開著的視窗、從選單選視窗、開新視窗、停留提示與選單。約需一分半鐘，過程中會短暫出現兩個檢查用的小視窗，請不要動滑鼠和鍵盤。等電腦閒置 10 秒、前景也不是全螢幕程式才開始；等 5 分鐘還等不到就不執行，用結束代碼 2 離開（檢查有失敗是 1）。在看不見的桌面執行時不等，也不送出按鍵與滑鼠，需要它們的項目會失敗，只用來先試腳本。
.PARAMETER Exe
要檢查的 TaskbarPop.exe。
.PARAMETER Screenshot
展開畫面的截圖要存到哪裡；不填就不截圖。
.PARAMETER ClickTarget
腳本自己用的：只開一個給「點外面」檢查用的視窗，把可以點的位置和收到的點擊寫進這個檔案。
#>
param(
    [string]$Exe = (Join-Path $PSScriptRoot '..\target\release\TaskbarPop.exe'),
    [string]$Screenshot,
    [string]$ClickTarget
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'verify-common.ps1')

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
function Write-Settings([string]$json) { [IO.File]::WriteAllText((Join-Path $temp 'settings.json'), $json) }
# 在第一個 App 上按選單鍵；按鍵會送到前景視窗，確定是自己的才送。
function Open-Menu([string]$name) {
    $window = Find-Pop $name
    if (-not $window -or [PopVerify]::GetForegroundWindow() -ne [IntPtr]$window.Current.NativeWindowHandle) { return $false }
    @(Get-Items $name)[0].SetFocus()
    [PopVerify]::Key(93, 0, 1)
    [PopVerify]::Key(93, 0, 3)
    Wait-Until { @(Get-MenuItems).Count -gt 0 }
}
function Get-Checked { $menu = Get-Menu; @('圓形底', '共用底板', '只有圖示' | Where-Object { $menu -ne [IntPtr]::Zero -and [PopVerify]::MenuChecked($menu, $_) }) -join ',' }
function Write-Groups([string[]]$names, [object[]]$more = @()) {
    $items = $names | ForEach-Object {
        $cmd = Join-Path $temp "$_.cmd"
        Set-Content $cmd "@echo ok> `"%~dp0$_.marker`"" -Encoding ascii
        @{ name = "App $_"; path = $cmd }
    }
    $groups = @(@{ id = 'dev'; name = '開發'; items = @($items) + $more }, @{ id = 'chat'; name = '通訊'; items = @($items[0]) })
    [IO.File]::WriteAllText((Join-Path $temp 'groups.json'), (@{ groups = $groups } | ConvertTo-Json -Depth 5))
}

# ---- 切換到開著的視窗 ----
$probe = Join-Path $temp 'Probe.exe'
$probeHandles = Join-Path $temp 'probe-windows.txt'
$probeLaunches = Join-Path $temp 'probe-launches.txt'
# 檢查用的小程式：帶 --windows 時開兩個標題不同的視窗；由群組啟動時不帶參數，只記下一次就結束。
# 兩個視窗的標題，順序和 probe-windows.txt 裡的代號相同；要和下面小程式裡寫的一樣。
$probeTitles = 'TaskbarPop 檢查甲', 'TaskbarPop 檢查乙'
function Build-Probe {
    $source = Join-Path $temp 'Probe.cs'
    [IO.File]::WriteAllText($source, @'
using System;
using System.Drawing;
using System.IO;
using System.Windows.Forms;
static class Probe {
    static Form Open(int left, string title) {
        var form = new Form { Text = title, StartPosition = FormStartPosition.Manual, Bounds = new Rectangle(left, 60, 260, 160) };
        form.Show();
        return form;
    }
    [STAThread] static void Main(string[] args) {
        string folder = AppDomain.CurrentDomain.BaseDirectory;
        if (args.Length == 0) { File.AppendAllText(Path.Combine(folder, "probe-launches.txt"), "launch\n"); return; }
        Form first = Open(60, "TaskbarPop 檢查甲"), second = Open(340, "TaskbarPop 檢查乙");
        File.WriteAllText(Path.Combine(folder, "probe-windows.txt"), first.Handle.ToInt64() + "," + second.Handle.ToInt64());
        // 平常由檢查腳本關掉；腳本意外中斷時最多留兩分鐘。
        var life = new Timer { Interval = 120000 };
        life.Tick += delegate { Application.Exit(); };
        life.Start();
        Application.Run();
    }
}
'@)
    # PowerShell 7 的 Add-Type 不能產生 exe，改用 Windows 內建的編譯器。
    $output = & (Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe') /nologo /target:winexe /codepage:65001 "/out:$probe" /reference:System.Drawing.dll /reference:System.Windows.Forms.dll $source
    if ($LASTEXITCODE -ne 0) { throw "檢查用的程式編譯失敗：$output" }
}
function Get-Front { [PopVerify]::GetForegroundWindow().ToInt64() }
function Wait-Front([long[]]$wanted) { Wait-Until { $wanted -contains (Get-Front) } 3000 }
function Get-Launches { if (Test-Path $probeLaunches) { @(Get-Content $probeLaunches).Count } else { 0 } }
# 等到啟動後再多等一下，才看得出是不是只啟動一次。
function Wait-Launched([int]$before) {
    $launched = Wait-Until { (Get-Launches) -gt $before }
    Start-Sleep -Milliseconds 500
    $launched -and (Get-Launches) -eq $before + 1
}
function Get-Probe { if (Find-Pop '開發') { Get-Items '開發' | Where-Object { $_.Current.Name -eq 'App Probe' } } }
# 小程式開著兩個視窗，狀態要連數量一起說。
function Wait-Marked($item) { $item -and (Wait-Until { try { $item.Current.ItemStatus -ceq '執行中，2 個視窗' } catch { $false } }) }
# 小程式的視窗由前到後的代號與標題；選單的視窗清單要照這個順序。
function Get-ProbeOrder { @([PopVerify]::FrontToBack($own)) }
function Get-ProbeTitle([long]$window) { $probeTitles[[Array]::IndexOf($own, $window)] }
function Test-PopFocused {
    $window = Find-Pop '開發'
    $window -and [PopVerify]::GetForegroundWindow() -eq [IntPtr]$window.Current.NativeWindowHandle
}
function Find-Hint {
    $window = Find-Pop '開發'
    $condition = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::NameProperty), '按住 Shift 點可開新視窗'
    if ($window) { $window.FindFirst('Descendants', $condition) }
}
# 展開群組，等小點出現後用滑鼠點它，或按 Enter；回傳有沒有收合。按鍵與點擊都要確定會送到自己的視窗才送，否則重來。
# $Mouse 是滑鼠要做的事，收到小程式的中心位置，回傳有沒有成功；做完滑鼠會移回原位。
function Invoke-Probe([switch]$Enter, [switch]$Shift, [scriptblock]$Mouse = { param($x, $y) [PopVerify]::Click($x, $y); Wait-Closed '開發' }) {
    for ($try = 1; $try -le 3; $try++) {
        $null = Open-Pop '開發' { $null = Start-Pop '--group', 'dev' }
        $item = Get-Probe
        $marked = Wait-Marked $item
        $focused = Test-PopFocused
        $onTop = $false
        if ($marked -and $focused -and $Enter) {
            $item.SetFocus()
            if ((Wait-Until { try { $item.Current.HasKeyboardFocus } catch { $false } } 1000) -and (Test-PopFocused)) {
                [PopVerify]::Key(13, 0, 0)
                [PopVerify]::Key(13, 0, 2)
                return Wait-Closed '開發'
            }
        }
        elseif ($marked -and $focused) {
            $at = $item.Current.BoundingRectangle
            $x, $y = [int]($at.X + $at.Width / 2), [int]($at.Y + $at.Height / 2)
            $onTop = [PopVerify]::ProcessAt($x, $y) -eq $item.Current.ProcessId
            if ($onTop) {
                $cursor = [Windows.Forms.Cursor]::Position
                try {
                    if ($Shift) { [PopVerify]::Key(0x10, 0x2A, 0) }
                    return & $Mouse $x $y
                }
                finally {
                    # 中途出錯或被中斷也要放開，否則使用者的鍵盤會像一直按著 Shift。
                    if ($Shift) { [PopVerify]::Key(0x10, 0x2A, 2) }
                    [PopVerify]::SetCursor($cursor.X, $cursor.Y)
                }
            }
        }
        Write-Host "  第 $try 次還不能操作：有小點=$marked，有焦點=$focused，滑鼠點得到=$onTop"
        Close-Pop '開發'
    }
    $false
}

# 還沒建立暫存資料夾、改環境變數或啟動程式，等不到就直接離開。
Wait-Idle
$null = New-Item -ItemType Directory $temp
# 語言固定用繁體中文，比對的文字才不會跟著電腦的語言變。
Write-Settings '{ "language": "zh-Hant" }'

$startMenu = Get-StartMenu
$previous = $env:TASKBARPOP_HOME, $env:TASKBARPOP_TRACE
$env:TASKBARPOP_HOME = $temp
$env:TASKBARPOP_TRACE = '1'
$outside = $probeWindows = $null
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

    Start-Sleep -Seconds 2
    $memory = (Get-Resident)[0].PrivateMemorySize64 / 1MB
    Check '閒置時的私有記憶體在 20 MB 以內' ($memory -le 20) ('{0:0.0} MB' -f $memory)

    Write-Host '--- 三種手感（用畫面最多的共用底板）'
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
    if ($Screenshot -and [PopVerify]::OnScreen()) {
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
        [PopVerify]::Key(27, 0, 0)
        [PopVerify]::Key(27, 0, 2)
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
        [PopVerify]::SetCursor($cursor.X, $cursor.Y)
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

    Write-Host '--- 切換到開著的視窗'
    Build-Probe
    Write-Settings '{ "language": "zh-Hant" }'
    Write-Groups A, B -more @{ name = 'App Probe'; path = $probe }
    $probeWindows = Start-Process $probe -ArgumentList '--windows' -PassThru
    $own = [long[]]@()
    if (Wait-Until { (Test-Path $probeHandles) -and (Get-Content $probeHandles -Raw) -match '^\d+,\d+$' } 10000) {
        $own = [long[]]((Get-Content $probeHandles -Raw) -split ',')
    }
    $null = Open-Pop '開發' { $null = Start-Pop '--group', 'dev' }
    $null = Wait-Marked (Get-Probe)
    $states = @(Get-Items '開發' | ForEach-Object { "$($_.Current.Name)=$($_.Current.ItemStatus)" }) -join ','
    Check '開著的 App 才有小點，兩個視窗的狀態是「執行中，2 個視窗」' ($states -ceq 'App A=,App B=,App Probe=執行中，2 個視窗') $states
    Close-Pop '開發'

    # 收合後 Windows 會回到原本的前景視窗，所以每次都要換到不同的視窗才算切換成功。
    $before = Get-Front
    $closed = Invoke-Probe
    $front = Wait-Front ($own -ne $before)
    Check '用滑鼠點開著的 App 會切換到它的視窗，不會再啟動' ($closed -and $front -and (Get-Launches) -eq 0) "收合=$closed，在最前面=$front，啟動 $(Get-Launches) 次"

    $before = Get-Front
    $closed = Invoke-Probe -Enter
    $front = $own -contains $before -and (Wait-Front ($own -ne $before))
    Check '已經在最前面時，按 Enter 會換到它的另一個視窗' ($closed -and $front -and (Get-Launches) -eq 0) "收合=$closed，換到另一個=$front，啟動 $(Get-Launches) 次"

    # 從自己的兩個視窗裡挑，不會動到使用者的視窗。
    $hidden = [IntPtr][long]@($own -ne (Get-Front))[0]
    $null = [PopVerify]::Minimize($hidden)
    $minimized = Wait-Until { [PopVerify]::IsIconic($hidden) }
    $closed = Invoke-Probe
    $front = Wait-Front $hidden.ToInt64()
    $restored = -not [PopVerify]::IsIconic($hidden)
    Check '最小化的視窗會還原並切換過去' ($minimized -and $closed -and $front -and $restored -and (Get-Launches) -eq 0) "先最小化=$minimized，收合=$closed，在最前面=$front，已還原=$restored，啟動 $(Get-Launches) 次"

    $before = Get-Launches
    $closed = Invoke-Probe -Shift
    $launched = Wait-Launched $before
    Check '按住 Shift 點開著的 App 會多啟動一次' ($closed -and $launched) "收合=$closed，啟動 $((Get-Launches) - $before) 次"

    $before = Get-Launches
    $closed = Invoke-Probe -Mouse { param($x, $y) [PopVerify]::MiddleClick($x, $y); Wait-Closed '開發' }
    $launched = Wait-Launched $before
    Check '用中鍵點開著的 App 會多啟動一次' ($closed -and $launched) "收合=$closed，啟動 $((Get-Launches) - $before) 次"
    Close-Pop '開發'

    $before = Get-Launches
    $script:menuNames = $script:menuWanted = ''
    $closed = Invoke-Probe -Mouse {
        param($x, $y)
        [PopVerify]::RightClick($x, $y)
        if (-not (Wait-Until { @(Get-MenuItems).Count -gt 0 })) { return $false }
        # 選單剛出現就選，收合會掉格；人的手沒這麼快，所以停一下再選。
        Start-Sleep -Milliseconds 300
        $script:menuNames = @(Get-MenuItems) -join ','
        $script:menuWanted = (@(Get-ProbeOrder | ForEach-Object { Get-ProbeTitle $_ }) + '開新視窗,以系統管理員身分執行,永遠以系統管理員身分執行,全部開啟（2 個）,圓形底,共用底板,只有圖示,設定…') -join ','
        if ($script:menuNames -cne $script:menuWanted) { return $false }
        $null = Select-MenuItem '開新視窗'
        Wait-Closed '開發'
    }
    $launched = Wait-Launched $before
    Check '開著的 App 的右鍵選單先由前到後列出兩個視窗，再來是「開新視窗」，選了會多啟動一次' ($closed -and $launched) "選單=$($script:menuNames)，預期=$($script:menuWanted)，收合=$closed，啟動 $((Get-Launches) - $before) 次"
    Close-Pop '開發'

    # 清單的第二個排在後面，不會是目前最前面的視窗，所以切過去才看得出來。
    $before = Get-Launches
    $script:picked = 0L
    $script:pickedTitle = ''
    $closed = Invoke-Probe -Mouse {
        param($x, $y)
        [PopVerify]::RightClick($x, $y)
        if (-not (Wait-Until { @(Get-MenuItems).Count -gt 0 })) { return $false }
        # 選單剛出現就選，收合會掉格；人的手沒這麼快，所以停一下再選。
        Start-Sleep -Milliseconds 300
        $order = Get-ProbeOrder
        if ($order.Count -ne 2) { return $false }
        $script:picked = $order[1]
        $script:pickedTitle = Get-ProbeTitle $order[1]
        if (@(Get-MenuItems)[1] -cne $script:pickedTitle) { return $false }
        $null = Select-MenuItem $script:pickedTitle
        Wait-Closed '開發'
    }
    $front = $script:picked -ne 0 -and (Wait-Front $script:picked)
    # 多等一下，才看得出沒有另外啟動。
    Start-Sleep -Milliseconds 500
    Check '從選單選第二個視窗會切過去，不會啟動' ($closed -and $front -and (Get-Launches) -eq $before) "選了=$($script:pickedTitle)，收合=$closed，在最前面=$front，啟動 $((Get-Launches) - $before) 次"
    Close-Pop '開發'

    $before = Get-Launches
    $script:hintEarly = $null
    $shown = Invoke-Probe -Mouse {
        param($x, $y)
        $script:hintEarly = [bool](Find-Hint)
        [PopVerify]::MoveTo($x, $y)
        Wait-Until { try { $hint = Find-Hint; $hint -and -not $hint.Current.IsOffscreen } catch { $false } }
    }
    Check '滑鼠停在開著的 App 上會出現「按住 Shift 點可開新視窗」' ($shown -and $script:hintEarly -eq $false -and (Get-Launches) -eq $before) "移過去之前就有=$($script:hintEarly)，停留後看得到=$shown，啟動 $((Get-Launches) - $before) 次"
    Close-Pop '開發'

    Write-Settings '{ "language": "zh-Hant", "whenRunning": "launch" }'
    $before = Get-Launches
    $closed = Invoke-Probe
    $launched = Wait-Launched $before
    Check 'whenRunning 是 launch 時照樣有小點，點了會啟動' ($closed -and $launched) "收合=$closed，啟動 $((Get-Launches) - $before) 次"
    Stop-Process -InputObject $probeWindows -ErrorAction SilentlyContinue
    Write-Groups A, B, C, D

    $settings = '{ "style": "circle", "feel": "bouncy", "note": 1, "language": "zh-Hant" }'
    Write-Settings $settings
    $null = Open-Pop '開發' { $null = Start-Pop '--group', 'dev' }
    if (Open-Menu '開發') {
        $names = @(Get-MenuItems) -join ','
        Check '選單有系統管理員身分的兩項、全部開啟、三種風格與設定' ($names -ceq '以系統管理員身分執行,永遠以系統管理員身分執行,全部開啟（4 個）,圓形底,共用底板,只有圖示,設定…') $names
        $null = Select-MenuItem '圓形底'
        $menuClosed = Wait-Until { @(Get-MenuItems).Count -eq 0 }
        $checked = if (Open-Menu '開發') { Get-Checked } else { '選單沒有再打開' }
        $unchanged = [IO.File]::ReadAllText((Join-Path $temp 'settings.json')) -eq $settings
        Check '點目前的風格會關閉選單，勾選留著，設定不變' ($menuClosed -and $checked -eq '圓形底' -and $unchanged) "關閉=$menuClosed，勾選=$checked，設定不變=$unchanged"
        # 選單剛關掉就重開、又在 150ms 內點下去，收合會掉格；人的手沒這麼快，所以停一下再點。
        Start-Sleep -Milliseconds 300
        $open = Select-MenuItem '設定…'
        Check '點「設定…」會收合' ($open -and (Wait-Closed '開發'))
        # 詳細檢查在 verify-settings.ps1；視窗留著，下面的 --exit 要把兩個都結束。
        Check '點「設定…」會打開設定視窗' (Wait-Until { (Get-SettingsProcess).Count -eq 1 })
    }
    else { Check '打開右鍵選單' $false '展開的視窗沒有拿到焦點，或選單沒有出現' }
    Close-Pop '開發'

    $exit = Start-Pop '--exit'
    $null = $exit.Handle
    $exit.WaitForExit()
    Check '--exit 會結束常駐程式與設定視窗' ($exit.ExitCode -eq 0 -and ((Get-Resident).Count + (Get-SettingsProcess).Count) -eq 0)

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
    if ($probeWindows) {
        if (-not $probeWindows.HasExited) { Stop-Process -InputObject $probeWindows }
        # 還沒結束時不能刪掉它的執行檔。
        $probeWindows.WaitForExit()
    }
    $exit = Start-Pop '--exit'
    $exit.WaitForExit()
    $env:TASKBARPOP_HOME, $env:TASKBARPOP_TRACE = $previous
    if ($script:failed -eq 0) { Remove-Item $temp -Recurse -Force }
    else { Write-Host "記錄留在 $temp" }
}
Check '真的開始功能表前後相同' ($startMenu -ceq (Get-StartMenu)) ("{0} 個檔案" -f @($startMenu -split "`n" | Where-Object { $_ -match ' [0-9A-F]{64}$' }).Count)
Write-Host "失敗 $($script:failed) 項"
exit $(if ($script:failed) { 1 } else { 0 })
