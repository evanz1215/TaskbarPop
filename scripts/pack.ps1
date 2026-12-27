<#
.SYNOPSIS
把 TaskbarPop 連同 .NET 一起做成一個安裝檔 artifacts\TaskbarPop-Setup-<版本>.exe。不會安裝，也不會動到正在執行的程式。
.PARAMETER Version
版本號，預設是 TaskbarPop.csproj 裡的 Version。
.PARAMETER Test
做測試版：解除安裝的登錄和正式版分開，不放開始功能表的捷徑，只能裝到環境變數 TASKBARPOP_HOME 指定的資料夾。
#>
param(
    [ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [switch]$Test
)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$project = Join-Path $root 'src\TaskbarPop\TaskbarPop.csproj'
$artifacts = Join-Path $root 'artifacts'
$app = Join-Path $artifacts 'app'

# 社群維護的 NuGet 套件，內含官方的 Inno Setup 編譯器。換版本時雜湊要一起換，nuget.org 的目錄查得到。
$innoVersion = '7.1.1'
$innoHash = 'nEGxmRgeZPlRS5Y7h7RBzpLd3UDW9cXHZVMrOKUxc7zlkn3zvvLre/6FbSBlKClYUPrya/4yVIS7AGIXEu4tbQ=='

function Get-InnoCompiler {
    $folder = Join-Path $artifacts "inno-$innoVersion"
    $compiler = Join-Path $folder 'tools\ISCC.exe'
    if (Test-Path $compiler) { return $compiler }

    Write-Host "下載 Inno Setup $innoVersion"
    $null = New-Item $artifacts -ItemType Directory -Force
    $package = "$folder.zip"
    # 有進度列時 Windows PowerShell 會慢很多。
    $ProgressPreference = 'SilentlyContinue'
    Invoke-WebRequest "https://api.nuget.org/v3-flatcontainer/tools.innosetup/$innoVersion/tools.innosetup.$innoVersion.nupkg" -OutFile $package -UseBasicParsing
    $hash = (Get-FileHash $package -Algorithm SHA512).Hash
    $expected = -join ([Convert]::FromBase64String($innoHash) | ForEach-Object { $_.ToString('X2') })
    if ($hash -ne $expected) {
        Remove-Item $package
        throw 'Inno Setup 套件的雜湊不對，沒有使用它。'
    }
    # 解壓縮到一半中斷時，不能留下看起來完整的資料夾。
    $partial = "$folder.partial"
    if (Test-Path $partial) { Remove-Item $partial -Recurse -Force }
    Expand-Archive $package $partial
    Move-Item $partial $folder
    Remove-Item $package
    $compiler
}

if (-not (Get-Command dotnet -ErrorAction SilentlyContinue)) {
    throw '找不到 dotnet。請先安裝 .NET 10 SDK：https://dotnet.microsoft.com/download'
}
$compiler = Get-InnoCompiler

if (-not $Version) {
    $Version = dotnet msbuild $project -getProperty:Version
    if ($LASTEXITCODE -ne 0) { throw '讀不到 TaskbarPop.csproj 的版本號。' }
}

# 安裝檔會收進整個資料夾，不能混到上一次的檔案。
if (Test-Path $app) { Remove-Item $app -Recurse -Force }
dotnet publish $project -c Release -r win-x64 --self-contained true -p:PublishReadyToRun=true "-p:Version=$Version" -o $app --nologo
if ($LASTEXITCODE -ne 0) { throw '建置失敗，原因請看上面的訊息。' }

# 少了任何一份就不能散布。
foreach ($license in 'TaskbarPop\LICENSE.txt', 'Microsoft.NETCore.App\LICENSE.txt', 'Microsoft.NETCore.App\THIRD-PARTY-NOTICES.txt', 'Microsoft.WindowsDesktop.App\LICENSE.txt') {
    if (-not (Test-Path (Join-Path $app "licenses\$license"))) { throw "缺少授權聲明 licenses\$license，沒有製作安裝檔。" }
}

$name = "TaskbarPop-Setup-$Version"
$options = @('/Qp', "/DAppVersion=$Version", "/DSource=$app", "/O$artifacts")
if ($Test) {
    $name += '-test'
    $options += '/DTest'
}
& $compiler @options "/F$name" (Join-Path $PSScriptRoot 'setup.iss')
if ($LASTEXITCODE -ne 0) { throw '安裝檔製作失敗，原因請看上面的訊息。' }

$setup = Get-Item (Join-Path $artifacts "$name.exe")
Write-Host ('完成：{0}（{1:N1} MB）' -f $setup.FullName, ($setup.Length / 1MB))
