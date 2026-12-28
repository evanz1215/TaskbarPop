#Requires -Version 7.3

<#
.SYNOPSIS
用暫存設定檔實際操作設定視窗與背景啟動：背景啟動後第一次點擊的反應時間、打開設定視窗的各個入口、--exit、拖曳與鍵盤操作、主題的實際顏色、設定視窗開著時展開的流暢度、右下角的圖示，以及換語言。各頁面的細節由 cargo test 檢查。約需兩分鐘，過程中右下角會暫時多一個 TaskbarPop 圖示，請不要動滑鼠和鍵盤。等電腦閒置 10 秒、前景也不是全螢幕程式才開始；等 5 分鐘還等不到就不執行，用結束代碼 2 離開（檢查有失敗是 1）。在看不見的桌面執行時不等，也不送出按鍵與滑鼠，需要它們的項目會失敗，只用來先試腳本。
.PARAMETER Exe
要檢查的 TaskbarPop.exe，旁邊要有 TaskbarPopSettings.exe。
.PARAMETER Screenshots
設定視窗的截圖要存到哪個資料夾；不填就不截圖。
.PARAMETER BackgroundOnly
只檢查右下角的圖示會不會出現、重新放上與消失，約需十秒。不開視窗、不碰前景，所以不等電腦閒置，執行時可以照常用電腦。
.PARAMETER LanguageOnly
只檢查換語言。會開視窗、搶走前景，所以一樣等電腦閒置。
#>
param(
    [string]$Exe = (Join-Path $PSScriptRoot '..\target\release\TaskbarPop.exe'),
    [string]$Screenshots,
    [switch]$BackgroundOnly,
    [switch]$LanguageOnly
)

$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path $Exe).Path
$temp = Join-Path ([IO.Path]::GetTempPath()) "taskbarpop-settings-$([guid]::NewGuid().ToString('N'))"
$trace = Join-Path $temp 'trace.log'
$groupsFile = Join-Path $temp 'groups.json'
$settingsFile = Join-Path $temp 'settings.json'
$script:failed = 0
$settingsName = 'TaskbarPop 設定'
. (Join-Path $PSScriptRoot 'verify-common.ps1')
$automation = [Windows.Automation.AutomationElement]
$controlType = [Windows.Automation.ControlType]

function Get-All { @(Get-Resident) + @(Get-SettingsProcess) }
function Invoke-Pop([string[]]$arguments) {
    $process = Start-Pop $arguments
    $null = $process.Handle # 先取得 Handle，結束後才讀得到 ExitCode
    $process.WaitForExit()
    $process.ExitCode
}
function Get-SettingsLine { @(Get-CimInstance Win32_Process -Filter "Name = 'TaskbarPopSettings.exe'" | Where-Object { (Get-SettingsProcess).Id -contains $_.ProcessId } | ForEach-Object CommandLine) -join '' }
# 只看這次啟動的程序，使用者自己的視窗不算。
function Get-OwnWindow([string]$name) {
    $ids = @(Get-All | ForEach-Object Id)
    $condition = New-Object Windows.Automation.PropertyCondition $automation::NameProperty, $name
    # 查到一半有視窗關閉時會丟出例外，當成沒有查到，由呼叫的人再查一次。
    try { @($automation::RootElement.FindAll('Children', $condition) | Where-Object { $ids -contains $_.Current.ProcessId })[0] } catch { }
}
function Test-Focused($window) { $window -and [PopVerify]::GetForegroundWindow() -eq [IntPtr]$window.Current.NativeWindowHandle }
function Get-Window { Get-OwnWindow $settingsName }
# 標題出現後還要等它畫好，裡面的控制項才查得到。
function Wait-Settings { (Wait-Until { Get-Window } 10000) -and (Wait-Until { Find-Named '群組' 'ListItem' } 5000) -and ((-not [PopVerify]::OnScreen()) -or (Wait-Until { Test-Focused (Get-Window) })) }
function Close-Window($window) { if ($window) { $window.GetCurrentPattern([Windows.Automation.WindowPattern]::Pattern).Close() } }
function Close-Settings { Close-Window (Wait-Found { Get-Window }); $null = Wait-Until { @(Get-SettingsProcess).Count -eq 0 } }
# 訊息視窗的內容，沒有出現時是空的。正在轉交指令的程序也查得到，它沒有訊息，要濾掉，否則兩個空值會被當成有訊息。
function Get-Message { Get-Resident | ForEach-Object { [PopVerify]::Message($_.Id) } | Where-Object { $_ } }
function Close-Message { Get-Resident | ForEach-Object { [PopVerify]::CloseMessage($_.Id) } }
function Get-Trace([string]$pattern) { if (Test-Path $trace) { @(Get-Content $trace -Encoding UTF8 | Where-Object { $_ -match $pattern }) } }
function Get-Number([string]$line, [string]$name) { [double]([regex]::Match($line, "(?:^| )$name=([\d.]+)").Groups[1].Value) }
function Find-Named([string]$name, [string]$type) {
    $window = Get-Window
    if (-not $window) { return $null }
    $condition = New-Object Windows.Automation.AndCondition (New-Object Windows.Automation.PropertyCondition $automation::NameProperty, $name), (New-Object Windows.Automation.PropertyCondition $automation::ControlTypeProperty, $controlType::$type)
    $window.FindFirst('Descendants', $condition)
}
# 應該要在的視窗或控制項。Windows 偶爾有一瞬間列不出任何視窗，所以等到拿到為止，等不到就停下。
function Wait-Found([scriptblock]$find) {
    $found = [pscustomobject]@{ Element = $null }
    if (-not (Wait-Until { $found.Element = & $find; $found.Element })) { throw "找不到：$find" }
    $found.Element
}
# 選項、開關與按鈕給輔助工具的操作方式不同，有哪一種就用哪一種。
function Use-Named([string]$name, [string]$type) {
    $element = Wait-Found { Find-Named $name $type }
    $pattern = $null
    if ($element.TryGetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern, [ref]$pattern)) { $pattern.Select() }
    elseif ($element.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern, [ref]$pattern)) { $pattern.Invoke() }
    else { $element.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle() }
}
function Send-Key([byte]$key, $window = (Get-Window)) {
    # 按鍵會送到前景視窗，確定是自己的才送。
    if (-not (Test-Focused $window)) { return $false }
    [PopVerify]::Key($key, 0, 1)
    [PopVerify]::Key($key, 0, 3)
    $true
}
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
# 語言一律寫明，比對的文字才不會跟著電腦的語言變。
function Write-Settings([string]$json) { [IO.File]::WriteAllText($settingsFile, $json) }
# 讀的時候不能擋住設定視窗存檔；剛好正在取代檔案時當成讀不到，等一下會再讀。
function Get-Groups {
    try { $stream = [IO.File]::Open($groupsFile, 'Open', 'Read', 'ReadWrite, Delete') } catch { return }
    $reader = New-Object IO.StreamReader $stream
    try { @(($reader.ReadToEnd() | ConvertFrom-Json).groups) } catch { } finally { $reader.Dispose() }
}
function Get-Names($items) { @($items | ForEach-Object { $_.name }) -join ',' }
function Write-Groups([object[]]$more = @()) {
    $items = 'A', 'B', 'C' | ForEach-Object { Set-Content "$temp\$_.cmd" '@exit' -Encoding ascii; @{ name = "App $_"; path = "$temp\$_.cmd" } }
    $groups = @(@{ id = 'dev'; name = '開發'; items = @($items) }, @{ id = 'empty'; name = '空的'; items = @() }) + $more
    [IO.File]::WriteAllText($groupsFile, (@{ groups = $groups } | ConvertTo-Json -Depth 5))
}
# 展開後失去焦點就會收合，所以被別的操作打斷時再開一次。
function Open-Group([string]$group, [string]$name) {
    for ($try = 0; $try -lt 3; $try++) {
        $null = Start-Pop '--group', $group
        $null = Wait-Until { Get-OwnWindow "TaskbarPop - $name" } 10000
        Start-Sleep -Milliseconds 800
        $fan = Get-OwnWindow "TaskbarPop - $name"
        if ($fan) { return $fan }
    }
}
function Close-Group([string]$group, [string]$name) {
    if (Get-OwnWindow "TaskbarPop - $name") { $null = Start-Pop '--group', $group }
    $null = Wait-Until { -not (Get-OwnWindow "TaskbarPop - $name") }
}
function Copy-Window {
    if (-not (Test-Focused (Get-Window))) { return $null }
    $left, $top, $right, $bottom = [PopVerify]::Bounds([IntPtr](Get-Window).Current.NativeWindowHandle)
    $bitmap = New-Object Drawing.Bitmap ($right - $left), ($bottom - $top)
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($left, $top, 0, 0, $bitmap.Size)
    $graphics.Dispose()
    $bitmap
}
function Save-Shot([string]$name) {
    if (-not $Screenshots) { return }
    $bitmap = Copy-Window
    if (-not $bitmap) { Write-Host "  設定視窗不在最前面，沒有截圖：$name"; return }
    $null = New-Item -ItemType Directory $Screenshots -Force
    $bitmap.Save((Join-Path (Resolve-Path $Screenshots).Path "$name.png"))
    $bitmap.Dispose()
}
# 設定視窗的平均亮度（0 到 255），每個方向取 60 點；沒辦法拍時回 -1。
function Get-Shade {
    $bitmap = Copy-Window
    if (-not $bitmap) { return -1 }
    $sum = 0
    foreach ($i in 0..59) {
        foreach ($j in 0..59) {
            $c = $bitmap.GetPixel([int][Math]::Floor(($i + 0.5) * $bitmap.Width / 60), [int][Math]::Floor(($j + 0.5) * $bitmap.Height / 60))
            $sum += 0.299 * $c.R + 0.587 * $c.G + 0.114 * $c.B
        }
    }
    $bitmap.Dispose()
    [Math]::Round($sum / 3600)
}

# ---- 右下角的圖示 ----
# 等這個程序的圖示出現；Ms 從程序建立算起，沒有出現時是 -1。
function Wait-Icon($process) {
    $found = [pscustomobject]@{ Window = [IntPtr]::Zero; Ms = -1 }
    $null = Wait-Until {
        $found.Window = [PopVerify]::TrayWindow($process.Id)
        if ($found.Window -eq [IntPtr]::Zero -or -not [PopVerify]::HasIcon($found.Window)) { return $false }
        $found.Ms = [Math]::Round(((Get-Date) - $process.StartTime).TotalMilliseconds)
        $true
    } 8000
    $found
}
function Read-Menu {
    $null = Wait-Until { @(Get-MenuItems).Count -gt 0 }
    Start-Sleep -Milliseconds 200
    @(Get-MenuItems) -join ','
}
function Close-Menu { $menu = Get-Menu; if ($menu -ne [IntPtr]::Zero) { [PopVerify]::CloseMenu($menu) }; Wait-Until { (Get-Menu) -eq [IntPtr]::Zero } }
function Read-IconMenu($icon) { [PopVerify]::TellIcon($icon.Window, 0x7B); Read-Menu }
function Test-Gone($icon) { @(Get-All).Count -eq 0 -and -not [PopVerify]::HasIcon($icon.Window) }

function Check-Icon {
    Write-Host '--- 右下角的圖示'
    Write-Groups
    $env:TASKBARPOP_TRAY = $null
    $process = Start-Pop '--background'
    $null = Wait-Until { [PopVerify]::TrayWindow($process.Id) -ne [IntPtr]::Zero } 5000
    Start-Sleep 2
    Check '用暫存資料夾執行時不放圖示' ((Get-Resident).Count -eq 1 -and -not [PopVerify]::HasIcon([PopVerify]::TrayWindow($process.Id)))
    $null = Invoke-Pop '--exit'

    $env:TASKBARPOP_TRAY = '1'
    $icon = Wait-Icon (Start-Pop '--background')
    Check '背景啟動後 3 秒內出現圖示' ($icon.Ms -ge 0 -and $icon.Ms -le 3000) "$($icon.Ms)ms"

    # 和檔案總管重新啟動時一樣：圖示已經不在，才收到 TaskbarCreated。
    [PopVerify]::DeleteIcon($icon.Window)
    $cleared = -not [PopVerify]::HasIcon($icon.Window)
    [PopVerify]::TellTaskbarCreated($icon.Window)
    $back = Wait-Until { [PopVerify]::HasIcon($icon.Window) }
    Check '圖示被清掉後收到 TaskbarCreated，會重新放上去' ($icon.Ms -ge 0 -and $cleared -and $back) "清掉=$cleared，重新出現=$back"

    $code = Invoke-Pop '--exit'
    Check '--exit：圖示也消失' ($icon.Ms -ge 0 -and $code -eq 0 -and (Test-Gone $icon)) "結束碼 $code"
}
# 會打開選單、設定視窗、展開的群組與訊息視窗，都會搶走前景。
function Check-IconMenu {
    $icon = Wait-Icon (Start-Pop '--background')
    $names = Read-IconMenu $icon
    Check '圖示的選單' ($names -ceq '設定…,結束') $names
    Check '圖示的選單可以收起來' (Close-Menu)

    [PopVerify]::TellIcon($icon.Window, 0x400)
    $opened = Wait-Settings
    $first = @(Get-SettingsProcess)[0].Id
    # 先讓展開的群組拿走前景，才看得出設定視窗有沒有被帶回來。
    $null = Open-Group 'dev' '開發'
    [PopVerify]::TellIcon($icon.Window, 0x400)
    $focused = Wait-Settings
    $single = Wait-Until { $running = @(Get-SettingsProcess); $running.Count -eq 1 -and $running[0].Id -eq $first }
    Check '點圖示打開設定視窗；已經開著時帶到最前面，仍然只有一個' ($opened -and $focused -and $single) "打開=$opened，在最前面=$focused，只有原本那一個=$single"

    $null = Read-IconMenu $icon
    $null = Select-MenuItem '結束'
    Check '選「結束」：圖示、常駐程式與設定視窗都結束' (Wait-Until { Test-Gone $icon })

    $icon = Wait-Icon (Start-Pop '--group', 'dev')
    $null = Wait-Until { @(Get-Trace ' 展開 ').Count -gt 0 }
    $moved = Get-Number @(Get-Trace ' 展開 ')[-1] '反應時間'
    Check '由群組啟動時，展開動畫的前 1.5 秒沒有圖示，5 秒內出現' ($moved -gt 0 -and $icon.Ms - $moved -ge 1500 -and $icon.Ms -le 5000) ('動畫 {0:0}ms 開始，圖示 {1}ms 出現' -f $moved, $icon.Ms)
    Close-Group 'dev' '開發'

    $null = Start-Pop '--group', 'gone'
    $shown = Wait-Until { Get-Message }
    $code = Invoke-Pop '--exit'
    # 訊息關閉後原本會打開設定視窗，等一下確定沒有。
    Start-Sleep -Milliseconds 500
    Check '訊息還開著時 --exit：圖示不殘留，也不會再打開設定視窗' ($shown -and $code -eq 0 -and (Test-Gone $icon)) "結束碼 $code"
}

# ---- 換語言 ----
# 設定視窗與背景程式都不重新啟動。
function Check-Language {
    Write-Host '--- 換語言'
    $env:TASKBARPOP_TRAY = '1'
    Write-Groups
    Write-Settings '{ "language": "zh-Hant" }'
    # 本來就有設定捷徑時，換語言才會改它的名稱。
    $null = Invoke-Pop '--install', '--no-open'
    $process = Start-Pop '--background'
    $icon = Wait-Icon $process
    # 背景程式要先用過中文，之後的英文才看得出是重讀來的。
    $null = Read-IconMenu $icon
    $null = Close-Menu
    $null = Start-Pop '--settings'
    $null = Wait-Settings
    $languages = [ordered]@{
        'en' = 'TaskbarPop Settings', 'Groups', 'Settings…,Exit'
        'de' = 'TaskbarPop-Einstellungen', 'Gruppen', 'Einstellungen…,Beenden'
        'ja' = 'TaskbarPop の設定', 'グループ', '設定…,終了'
        'zh-Hant' = 'TaskbarPop 設定', '群組', '設定…,結束'
    }
    foreach ($language in $languages.Keys) {
        $title, $page, $menu = $languages[$language]
        $old = $settingsName
        Write-Settings "{ `"language`": `"$language`" }"
        $script:settingsName = $title
        $titled = Wait-Until { (Get-Window) -and (Find-Named $page 'ListItem') }
        $renamed = Wait-Until { (Test-Path "$temp\shortcuts\$title.lnk") -and -not (Test-Path "$temp\shortcuts\$old.lnk") }
        $names = Read-IconMenu $icon
        $null = Close-Menu
        Check "換成 ${language}：視窗、捷徑與右下角的選單都跟著換" ($titled -and $renamed -and $names -ceq $menu) "視窗=$titled，捷徑=$renamed，選單「$names」"
    }
    $same = (Get-Resident).Count -eq 1 -and (Get-Resident)[0].Id -eq $process.Id
    $code = Invoke-Pop '--exit'
    Check '換語言時背景程式沒有重新啟動；結束後不留圖示與程序' ($same -and $code -eq 0 -and (Test-Gone $icon)) "同一個程序=$same，結束碼 $code"
}

function Check-Start {
    Write-Groups
    $installed = Invoke-Pop '--install', '--no-open'
    $links = @(Get-ChildItem (Join-Path $temp 'shortcuts') | ForEach-Object Name)
    Check '安裝產生群組與設定的捷徑，空群組沒有' ($installed -eq 0 -and $links.Count -eq 2 -and $links -contains "$settingsName.lnk" -and $links -contains '開發.lnk') ($links -join ', ')

    Write-Host '--- 背景啟動後第一次點擊的反應時間'
    $times = @()
    $visible = 0
    for ($i = 0; $i -lt 5; $i++) {
        $process = Start-Pop '--background'
        $null = Wait-Until { [PopVerify]::TrayWindow($process.Id) -ne [IntPtr]::Zero } 15000
        Start-Sleep 1
        $process.Refresh()
        if ($process.MainWindowHandle -ne 0) { $visible++ }
        if ($i -eq 0) { $again = Invoke-Pop '--background'; Check '已經在背景時再執行一次會直接結束' ($again -eq 0 -and (Get-Resident).Count -eq 1) }
        $null = Start-Pop '--group', 'dev'
        $null = Wait-Until { @(Get-Trace ' Circle Soft 展開').Count -gt $i } 10000
        $times += Get-Number @(Get-Trace ' Circle Soft 展開')[$i] '反應時間'
        $null = Invoke-Pop '--exit'
    }
    $sorted = @($times | Sort-Object)
    Check '中位數 300ms 以內' ($sorted.Count -eq 5 -and $sorted[0] -gt 0 -and $sorted[2] -le 300) "各次 $($times -join ', ')ms，中位數 $($sorted[2])ms"
    Check '背景啟動不出現視窗' ($visible -eq 0)
}

function Check-Entries {
    Write-Host '--- 只有一個設定視窗'
    Start-Process (Join-Path $temp "shortcuts\$settingsName.lnk")
    Check '從捷徑打開設定視窗，拿到焦點' (Wait-Settings)
    $first = @(Get-SettingsProcess)[0].Id
    (Wait-Found { Get-Window }).GetCurrentPattern([Windows.Automation.WindowPattern]::Pattern).SetWindowVisualState('Minimized')
    Start-Sleep -Milliseconds 500
    $second = Invoke-Pop '--settings', 'dev'
    $focused = (Wait-Settings) -and -not [PopVerify]::IsIconic([IntPtr](Wait-Found { Get-Window }).Current.NativeWindowHandle)
    Check '再開一次會把原本的視窗帶回最前面' ($second -eq 0 -and $focused -and @(Get-SettingsProcess).Count -eq 1 -and @(Get-SettingsProcess)[0].Id -eq $first)
    $code = Invoke-Pop '--exit'
    Check '--exit：只有設定視窗' ($code -eq 0 -and @(Get-All).Count -eq 0) "結束碼 $code"

    Write-Host '--- 從群組打開'
    $fan = Open-Group 'dev' '開發'
    if (Test-Focused $fan) {
        $fan.FindFirst('Descendants', (New-Object Windows.Automation.PropertyCondition $automation::NameProperty, 'App A')).SetFocus()
        $null = Send-Key 93 $fan
        $names = Read-Menu
        $chosen = Select-MenuItem '設定…'
        $focused = Wait-Settings
        $line = Get-SettingsLine
        Check '選單的「設定…」打開設定視窗，拿到焦點，展開的群組收合' ($chosen -and $focused -and $line -match ' --settings dev$' -and -not (Get-OwnWindow 'TaskbarPop - 開發')) "$names｜$line"
    }
    else { Check '選單的「設定…」' $false '展開的視窗沒有拿到焦點，沒有送按鍵' }
    $code = Invoke-Pop '--exit'
    Check '--exit：兩個都在執行' ($code -eq 0 -and @(Get-All).Count -eq 0) "結束碼 $code"

    $null = Start-Pop '--group', 'empty'
    $focused = Wait-Settings
    $line = Get-SettingsLine
    Check '點空群組直接打開設定視窗並指定那一組' ($focused -and $line -match ' --settings empty$' -and $null -eq (Get-Message)) $line
    Close-Settings

    $null = Start-Pop '--group', 'gone'
    $null = Wait-Until { Get-Message } 10000
    $text = Get-Message
    $before = @(Get-SettingsProcess).Count
    Close-Message
    Check '不存在的群組：先顯示訊息，關閉後打開設定視窗' ($text -eq '找不到群組「gone」。' -and $before -eq 0 -and (Wait-Settings)) $text
    Close-Settings

    Write-Groups @(@{ id = 'BAD'; name = '壞的'; items = @(@{ name = 'x'; path = 'x' }) })
    $opened = Open-Group 'dev' '開發'
    $early = Get-Message
    Close-Group 'dev' '開發'
    $null = Wait-Until { Get-Message }
    $text = Get-Message
    $before = @(Get-SettingsProcess).Count
    Close-Message
    Check '設定檔有錯：照樣展開，收合並關閉訊息後打開設定視窗' ($opened -and $null -eq $early -and $text -match '第 3 個群組的 id「BAD」不能用' -and $before -eq 0 -and (Wait-Settings)) $text
    Close-Settings
    $null = Open-Group 'dev' '開發'
    Close-Group 'dev' '開發'
    Start-Sleep 1
    Check '同一份錯誤只處理一次' ($null -eq (Get-Message) -and @(Get-SettingsProcess).Count -eq 0)
    $null = Invoke-Pop '--exit'
}

function Check-Pages {
    Write-Host '--- 群組頁'
    Write-Groups
    $null = Start-Pop '--settings', 'dev'
    $null = Wait-Settings
    Save-Shot '群組'
    $at = (Wait-Found { Find-Named '調整「App A」的順序' 'Button' }).Current.BoundingRectangle
    $front = Test-Focused (Get-Window)
    if ($front) {
        $cursor = [Windows.Forms.Cursor]::Position
        [PopVerify]::Drag([int]($at.X + $at.Width / 2), [int]($at.Y + $at.Height / 2), [int]($at.Height * 1.4))
        [PopVerify]::SetCursor($cursor.X, $cursor.Y)
    }
    Check '用滑鼠拖曳把手調整順序' ($front -and (Wait-Until { (Get-Names @(Get-Groups)[0].items) -eq 'App B,App A,App C' })) (Get-Names @(Get-Groups)[0].items)

    $step1 = Move-Focus { param($now) $now.Name -eq '新增群組' }
    $null = Send-Key 32
    $step2 = Wait-Until { (Get-Names (Get-Groups)) -eq '開發,空的,新群組' }
    $step3 = Move-Focus { param($now) $now.Name -eq '加入 App' }
    $null = Send-Key 32
    $null = Wait-Until { Find-Named '搜尋已安裝的 App' 'Edit' }
    Start-Sleep 1
    Save-Shot '加入 App'
    # 從搜尋欄到清單，選第一個，再到「加入」。
    $null = Send-Key 9
    $null = Send-Key 32
    $step4 = Wait-Until { Find-Named '加入 1 個' 'Button' }
    $step5 = Move-Focus { param($now) $now.Name -eq '加入 1 個' }
    $null = Send-Key 32
    $step6 = Wait-Until { Get-Names @(Get-Groups)[2].items }
    Check '只用鍵盤新增群組並加入 App' ($step1 -and $step2 -and $step3 -and $step4 -and $step5 -and $step6) "$step1,$step2,$step3,$step4,$step5,$step6，加入「$(Get-Names @(Get-Groups)[2].items)」"

    Write-Host '--- 外觀頁'
    Use-Named '外觀' 'ListItem'
    $null = Wait-Until { Find-Named '再播一次' 'Button' }
    foreach ($theme in @('深色', 'dark', $false), @('淺色', 'light', $true)) {
        $name, $stored, $light = $theme
        Use-Named $name 'RadioButton'
        $saved = Wait-Until { (Get-Content $settingsFile -Raw) -match "`"theme`": `"$stored`"" }
        $changed = Wait-Until { $script:shade = Get-Shade; if ($light) { $script:shade -gt 180 } else { $script:shade -ge 0 -and $script:shade -lt 80 } }
        Start-Sleep 1
        Save-Shot "外觀 $name"
        Check "選「$name」：存檔，視窗馬上換顏色" ($saved -and $changed) "存檔=$saved，平均亮度 $script:shade"
    }
    Use-Named '扇形底板' 'RadioButton'
    Use-Named 'Q 彈' 'RadioButton'
    Start-Sleep 1.5
    # 量的時候不用 UI Automation 查視窗，否則會拖慢動畫。
    for ($i = 0; $i -lt 5; $i++) {
        $null = Start-Pop '--group', 'dev'
        $null = Wait-Until { @(Get-Trace ' Fan Bouncy 展開').Count -gt $i } 10000
        Close-Group 'dev' '開發'
        Start-Sleep -Milliseconds 300
    }
    $lines = @(Get-Trace ' Fan Bouncy 展開')
    $p95 = @($lines | ForEach-Object { Get-Number $_ 'p95' })
    $limit = if ($lines) { 1.5 * (Get-Number $lines[0] '更新週期') } else { 0 }
    Check '設定視窗開著時展開 5 次都流暢' ($p95.Count -eq 5 -and @($p95 | Where-Object { $_ -gt $limit }).Count -eq 0) ('p95 {0}ms，上限 {1:0.0}ms' -f ($p95 -join ', '), $limit)

    # 改名後馬上結束，這時還沒寫入。
    $null = Invoke-Pop '--settings', 'dev'
    $null = Wait-Settings
    Use-Named '群組' 'ListItem'
    $box = Wait-Found { Find-Named '名稱' 'Edit' }
    $box.SetFocus()
    $box.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue('馬上結束')
    $code = Invoke-Pop '--exit'
    Check '改名後立刻 --exit，改動先存好，捷徑也做好' ($code -eq 0 -and @(Get-All).Count -eq 0 -and @(Get-Groups)[0].name -eq '馬上結束' -and (Test-Path "$temp\shortcuts\馬上結束.lnk")) "結束碼 $code，$(Get-Names (Get-Groups))"
}

# 還沒建立暫存資料夾、改環境變數或啟動程式，等不到就直接離開。
if (-not $BackgroundOnly) { Wait-Idle }
$null = New-Item -ItemType Directory $temp
Write-Settings '{ "language": "zh-Hant" }'
$startMenu = Get-StartMenu
$previous = $env:TASKBARPOP_HOME, $env:TASKBARPOP_TRACE, $env:TASKBARPOP_TRAY
$env:TASKBARPOP_HOME = $temp
$env:TASKBARPOP_TRACE = '1'
# 檢查圖示時才放。
$env:TASKBARPOP_TRAY = $null
try {
    if (-not $BackgroundOnly -and -not $LanguageOnly) {
        Check-Start
        Check-Entries
        Check-Pages
        Write-Settings '{ "language": "zh-Hant" }'
    }
    if (-not $LanguageOnly) { Check-Icon }
    if (-not $BackgroundOnly -and -not $LanguageOnly) { Check-IconMenu }
    if (-not $BackgroundOnly) { Check-Language }
    Check '沒有錯誤記錄' (-not (Test-Path (Join-Path $temp 'error.log')))
}
finally {
    $null = Invoke-Pop '--exit'
    $env:TASKBARPOP_HOME, $env:TASKBARPOP_TRACE, $env:TASKBARPOP_TRAY = $previous
    if ($script:failed -eq 0) { Remove-Item $temp -Recurse -Force }
    else { Write-Host "記錄留在 $temp" }
}
Check '真的開始功能表前後相同' ($startMenu -ceq (Get-StartMenu)) ("{0} 個檔案" -f @($startMenu -split "`n" | Where-Object { $_ -match ' [0-9A-F]{64}$' }).Count)
Write-Host "失敗 $($script:failed) 項"
exit $(if ($script:failed) { 1 } else { 0 })
