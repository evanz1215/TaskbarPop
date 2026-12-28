<#
.SYNOPSIS
把 TaskbarPop 連同 .NET 一起做成一個安裝檔 TaskbarPop-Setup-<版本>.exe，再簽出自動更新用的 TaskbarPop-update.json。不會安裝，也不會動到正在執行的程式。
.PARAMETER Version
版本號，預設是 TaskbarPop.csproj 裡的 Version。
.PARAMETER Test
做測試版：解除安裝的登錄和正式版分開，不放開始功能表的捷徑，只能裝到環境變數 TASKBARPOP_HOME 指定的資料夾。沒有指定 PrivateKey 就不簽章。
.PARAMETER Output
安裝檔放在哪個資料夾，預設是 artifacts。裡面的 app 資料夾會整個換掉。
.PARAMETER PrivateKey
簽章用的私鑰，預設是 new-update-key.ps1 產生的位置。沒有私鑰時照樣做出安裝檔，但是不能發布。
.PARAMETER PublicKey
測試版要內嵌的公鑰。正式版一律用 src\TaskbarPop\Update\update-key.pub。
#>
param(
    [ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [switch]$Test,
    [string]$Output,
    [string]$PrivateKey,
    [string]$PublicKey
)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$project = Join-Path $root 'src\TaskbarPop\TaskbarPop.csproj'
$artifacts = Join-Path $root 'artifacts'

# .NET 與 Inno Setup 不知道 PowerShell 目前在哪個資料夾，所以先換成完整路徑。
function Get-FullPath([string]$Path) { $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Path) }

if ($PublicKey -and -not $Test) { throw '只有測試版可以指定公鑰。' }
$sign = -not $Test -or $PrivateKey
$PublicKey = if ($PublicKey) { Get-FullPath $PublicKey } else { Join-Path $root 'src\TaskbarPop\Update\update-key.pub' }
$PrivateKey = if ($PrivateKey) { Get-FullPath $PrivateKey } else { Join-Path $HOME '.taskbarpop-release\update-key.pem' }
$Output = if ($Output) { Get-FullPath $Output } else { $artifacts }
$app = Join-Path $Output 'app'
$manifest = Join-Path $Output 'TaskbarPop-update.json'
if (-not (Test-Path $PublicKey)) { throw "找不到公鑰 $PublicKey。" }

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

# 後面不管停在哪一步，都不能留下和安裝檔不符的小檔。
if (Test-Path $manifest) { Remove-Item $manifest }

# 安裝檔會收進整個資料夾，不能混到上一次的檔案。
if (Test-Path $app) { Remove-Item $app -Recurse -Force }
$properties = @('-p:PublishReadyToRun=true', "-p:Version=$Version", "-p:UpdatePublicKey=$PublicKey")
if ($Test) { $properties += '-p:UpdateTest=true' }
dotnet publish $project -c Release -r win-x64 --self-contained true @properties -o $app --nologo
if ($LASTEXITCODE -ne 0) { throw '建置失敗，原因請看上面的訊息。' }

# 內嵌錯的公鑰發布出去，裝了那一版的人就再也收不到更新。
$latin1 = [Text.Encoding]::GetEncoding(28591)
$library = $latin1.GetString([IO.File]::ReadAllBytes((Join-Path $app 'TaskbarPop.dll')))
if (-not $library.Contains($latin1.GetString([IO.File]::ReadAllBytes($PublicKey)))) { throw '程式裡的公鑰不對，沒有製作安裝檔。' }

# 少了任何一份就不能散布。
foreach ($license in 'TaskbarPop\LICENSE.txt', 'Microsoft.NETCore.App\LICENSE.txt', 'Microsoft.NETCore.App\THIRD-PARTY-NOTICES.txt', 'Microsoft.WindowsDesktop.App\LICENSE.txt') {
    if (-not (Test-Path (Join-Path $app "licenses\$license"))) { throw "缺少授權聲明 licenses\$license，沒有製作安裝檔。" }
}

$name = "TaskbarPop-Setup-$Version"
$options = @('/Qp', "/DAppVersion=$Version", "/DSource=$app", "/O$Output")
if ($Test) {
    $name += '-test'
    $options += '/DTest'
}
& $compiler @options "/F$name" (Join-Path $PSScriptRoot 'setup.iss')
if ($LASTEXITCODE -ne 0) { throw '安裝檔製作失敗，原因請看上面的訊息。' }

$setup = Get-Item (Join-Path $Output "$name.exe")
Write-Host ('完成：{0}（{1:N1} MB）' -f $setup.FullName, ($setup.Length / 1MB))

if (-not $sign) { return }
$reason = if ($PSVersionTable.PSVersion.Major -lt 7) { '簽章要用 PowerShell 7（pwsh）執行這個腳本' }
    elseif (-not (Test-Path $PrivateKey)) { "找不到私鑰 $PrivateKey" }
if ($reason) {
    Write-Warning "$reason，所以沒有 TaskbarPop-update.json。這個安裝檔不能發布，否則已經安裝的人不能自動更新。"
    return
}
& (Join-Path $PSScriptRoot 'sign-update.ps1') -Installer $setup.FullName -Version $Version -PrivateKey $PrivateKey -PublicKey $PublicKey -Output $manifest
