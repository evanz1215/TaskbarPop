#Requires -Version 7.3

<#
.SYNOPSIS
量 README「大小與資源」要寫的數字：常駐程式的記憶體、閒置時的 CPU、安裝檔大小與安裝後大小，並列出硬體與 Windows 版本。只讀已經安裝、正在執行的那一份：不啟動也不結束任何程式，不開視窗，不改任何檔案。量 CPU 的那段時間可以照常用電腦，但是不要點群組，也不要開設定視窗。
.PARAMETER Seconds
閒置時的 CPU 要量幾秒，預設 60。
.PARAMETER Installer
安裝檔的位置。不填就在 artifacts 裡找和已安裝的版本相同的 TaskbarPop-Setup-<版本>.exe，有好幾個時用最新的。
#>
param(
    [ValidateRange(1, 3600)][int]$Seconds = 60,
    [string]$Installer
)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$app = Join-Path $env:USERPROFILE '.taskbarpop\app'
$exe = Join-Path $app 'TaskbarPop.exe'
if (-not (Test-Path $exe)) { throw "找不到已安裝的 TaskbarPop：$exe" }
$version = (Get-Item $exe).VersionInfo.ProductVersion

# 只看安裝的那一份；從 target 執行的或檢查腳本啟動的不算。
$resident = @(Get-Process TaskbarPop -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe })
if ($resident.Count -ne 1) { throw "已安裝的 TaskbarPop 要正在背景執行，而且只有一份（現在有 $($resident.Count) 份）。這支腳本不會自己啟動它。" }
$resident = $resident[0]

function Format-Size([double]$bytes) { '{0:N1} MB' -f ($bytes / 1MB) }
# 工作管理員「記憶體」欄顯示的是私人工作集。
function Get-PrivateWorkingSet([int]$id) { [double](Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess = $id").WorkingSetPrivate }

Write-Host "量 $Seconds 秒，這段時間請不要點群組，也不要開設定視窗。"
$before = $resident.TotalProcessorTime
$watch = [Diagnostics.Stopwatch]::StartNew()
Start-Sleep -Seconds $Seconds
$resident.Refresh()
if ($resident.HasExited) { throw '常駐程式在量測途中結束了，沒有結果。' }
$elapsed = $watch.Elapsed.TotalMilliseconds
$used = ($resident.TotalProcessorTime - $before).TotalMilliseconds
$private = Get-PrivateWorkingSet $resident.Id

if (-not $Installer) {
    $found = @(Get-ChildItem (Join-Path $root 'artifacts') -Recurse -File -Filter "TaskbarPop-Setup-$version.exe" -ErrorAction SilentlyContinue | Sort-Object LastWriteTime)
    if ($found) { $Installer = $found[-1].FullName }
}
$installerSize = if ($Installer -and (Test-Path $Installer)) { (Get-Item $Installer).Length }
$installed = (Get-ChildItem $app -Recurse -Force -File | Measure-Object Length -Sum).Sum

$windows = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
$windowsName = if ([int]$windows.CurrentBuildNumber -ge 22000) { 'Windows 11' } else { 'Windows 10' }
$processors = @(Get-CimInstance Win32_Processor)
$threads = ($processors | Measure-Object NumberOfLogicalProcessors -Sum).Sum
$memory = (Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory

Write-Host "版本：$version（已經執行 $([Math]::Floor(((Get-Date) - $resident.StartTime).TotalHours)) 小時）"
Write-Host "常駐記憶體：$(Format-Size $private)（私人工作集，工作管理員顯示的數字；工作集 $(Format-Size $resident.WorkingSet64)，私人位元組 $(Format-Size $resident.PrivateMemorySize64)）"
Write-Host ('閒置 {0} 秒的 CPU：用了 {1:N0} 毫秒，平均是一個核心的 {2:N2}%' -f $Seconds, $used, (100 * $used / $elapsed))
Write-Host "安裝檔大小：$(if ($null -ne $installerSize) { "$(Format-Size $installerSize)（$Installer）" } else { "找不到 TaskbarPop-Setup-$version.exe，請用 -Installer 指定" })"
Write-Host "安裝後大小：$(Format-Size $installed)（$app，包含解除安裝程式）"
Write-Host "硬體：$($processors[0].Name.Trim())（$threads 個執行緒），記憶體 $([Math]::Round($memory / 1GB)) GB"
Write-Host "Windows：$windowsName $($windows.DisplayVersion)（組建 $($windows.CurrentBuildNumber).$($windows.UBR)）"
exit $(if ($null -ne $installerSize) { 0 } else { 1 })
