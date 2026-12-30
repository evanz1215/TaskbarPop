#Requires -Version 7.3

<#
.SYNOPSIS
把 TaskbarPop 做成一個安裝檔 TaskbarPop-Setup-<版本>.exe，再簽出自動更新用的 TaskbarPop-update.json。不會安裝，也不會動到正在執行的程式。
.PARAMETER Version
版本號，預設是 Cargo.toml 裡的 version。只有測試版可以指定。
.PARAMETER Test
做測試版：解除安裝的登錄和正式版分開，不放開始功能表的捷徑，只能裝到環境變數 TASKBARPOP_HOME 指定的資料夾。沒有指定 PrivateKey 就不簽章。
.PARAMETER Output
安裝檔放在哪個資料夾，預設是 artifacts。裡面的 app 資料夾會整個換掉。
.PARAMETER PrivateKey
簽章用的私鑰，預設是 new-update-key.ps1 產生的位置。沒有私鑰時照樣做出安裝檔，但是不能發布；GitHub 的 Package workflow 就是這樣打包。
.PARAMETER PublicKey
測試版要內嵌的公鑰。正式版一律用 crates\update\update-key.pub。
.PARAMETER Fast
測試版用比較快的建置方式，檔案會大一點。
#>
param(
    [ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [switch]$Test,
    [string]$Output,
    [string]$PrivateKey,
    [string]$PublicKey,
    [switch]$Fast
)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$artifacts = Join-Path $root 'artifacts'

# cargo 與 Inno Setup 不知道 PowerShell 目前在哪個資料夾，所以先換成完整路徑。
function Get-FullPath([string]$Path) { $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Path) }

if (($PublicKey -or $Version -or $Fast) -and -not $Test) { throw '只有測試版可以指定公鑰、版本號與比較快的建置方式。' }
$sign = -not $Test -or $PrivateKey
$PublicKey = if ($PublicKey) { Get-FullPath $PublicKey } else { Join-Path $root 'crates\update\update-key.pub' }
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
    $ProgressPreference = 'SilentlyContinue'
    Invoke-WebRequest "https://api.nuget.org/v3-flatcontainer/tools.innosetup/$innoVersion/tools.innosetup.$innoVersion.nupkg" -OutFile $package
    $hash = (Get-FileHash $package -Algorithm SHA512).Hash
    if ($hash -ne [Convert]::ToHexString([Convert]::FromBase64String($innoHash))) {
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

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw '找不到 cargo。請先安裝 Rust：https://rustup.rs' }
$compiler = Get-InnoCompiler

$cargoVersion = [regex]::Match((Get-Content (Join-Path $root 'Cargo.toml') -Raw), '(?m)^version = "(\d+\.\d+\.\d+)"').Groups[1].Value
if (-not $cargoVersion) { throw '讀不到 Cargo.toml 的版本號。' }
if (-not $Version) { $Version = $cargoVersion }

# 後面不管停在哪一步，都不能留下和安裝檔不符的小檔。
if (Test-Path $manifest) { Remove-Item $manifest }

$features = 'taskbarpop-app/official', 'taskbarpop-settings/official'
$variables = @{}
if ($Test) {
    $features += 'taskbarpop-app/update-test', 'taskbarpop-settings/update-test'
    $variables.TASKBARPOP_UPDATE_KEY = Get-Content $PublicKey -Raw
    $variables.TASKBARPOP_VERSION = $Version
}
if ($Fast) {
    $variables.CARGO_PROFILE_RELEASE_LTO = 'off'
    $variables.CARGO_PROFILE_RELEASE_CODEGEN_UNITS = '16'
}
# 每種建置各用一個資料夾，才不會拿到別種的執行檔。
$target = Join-Path $root "target\$(if ($Test) { 'pack-test' } else { 'pack' })"
# cargo 只從目前的資料夾往上找 .cargo\config.toml。
Push-Location $root
try {
    foreach ($name in $variables.Keys) { Set-Item "env:$name" $variables[$name] }
    cargo build --manifest-path (Join-Path $root 'Cargo.toml') --locked --release --target-dir $target -p taskbarpop-app -p taskbarpop-settings --features ($features -join ',')
    if ($LASTEXITCODE -ne 0) { throw '建置失敗，原因請看上面的訊息。' }
}
finally {
    Pop-Location
    foreach ($name in $variables.Keys) { Set-Item "env:$name" $null }
}

# 安裝檔會收進整個資料夾，不能混到上一次的檔案。
if (Test-Path $app) { Remove-Item $app -Recurse -Force }
$licenses = Join-Path $app 'licenses'
$null = New-Item $licenses -ItemType Directory -Force
$programs = 'TaskbarPop.exe', 'TaskbarPopSettings.exe'
Copy-Item ($programs | ForEach-Object { Join-Path $target "release\$_" }) $app
Copy-Item (Join-Path $root 'LICENSE') (Join-Path $licenses 'TaskbarPop.txt')
Copy-Item (Join-Path (rustc --print sysroot) 'share\doc\rust\COPYRIGHT-library.html') (Join-Path $licenses 'rust-std.html')
& (Join-Path $PSScriptRoot 'licenses.ps1') -Output (Join-Path $licenses 'THIRD-PARTY-NOTICES.txt')

# 內嵌錯的公鑰發布出去，裝了那一版的人就再也收不到更新。
$latin1 = [Text.Encoding]::Latin1
$library = $latin1.GetString([IO.File]::ReadAllBytes((Join-Path $app 'TaskbarPop.exe')))
$key = (Get-Content $PublicKey -Raw).Trim().Replace("`r`n", "`n")
if (-not $library.Replace("`r`n", "`n").Contains($key)) { throw '程式裡的公鑰不對，沒有製作安裝檔。' }
foreach ($program in $programs) {
    # 不是每台 Windows 都有 Visual C++ 執行元件，缺少時程式打不開，安裝也會停在錯誤視窗。
    $runtime = [regex]::Match($latin1.GetString([IO.File]::ReadAllBytes((Join-Path $app $program))), '(?i)\b(vcruntime|msvcp|concrt)\d+\w*\.dll').Value
    if ($runtime) { throw "$program 需要 $runtime，沒有製作安裝檔。請確認 .cargo\config.toml 的 crt-static 有生效；環境變數 RUSTFLAGS 會蓋掉它。" }
    $found = (Get-Item (Join-Path $app $program)).VersionInfo.ProductVersion
    if ($found -ne $Version) { throw "$program 的版本是 $found，不是 $Version。" }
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
if (-not (Test-Path $PrivateKey)) {
    Write-Warning "找不到私鑰 $PrivateKey，所以沒有 TaskbarPop-update.json。這個安裝檔不能發布，否則已經安裝的人不能自動更新。"
    return
}
& (Join-Path $PSScriptRoot 'sign-update.ps1') -Installer $setup.FullName -Version $Version -PrivateKey $PrivateKey -PublicKey $PublicKey -Output $manifest
