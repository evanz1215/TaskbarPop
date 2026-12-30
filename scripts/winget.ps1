#Requires -Version 7.3

<#
.SYNOPSIS
從已經做好的安裝檔產生 WinGet 的三個上架檔（版本、安裝檔、英文說明），放在 artifacts\winget\<版本>，再用 winget validate 檢查。只在本機產生，不會送審，也不連網路。
.PARAMETER Version
版本號，預設是 Cargo.toml 裡的 version。
.PARAMETER Installer
安裝檔的位置，預設是 artifacts\TaskbarPop-Setup-<版本>.exe。送審前要用真正發布的那一個，雜湊才會相同。
#>
param(
    [ValidatePattern('^\d+\.\d+\.\d+\z')][string]$Version,
    [string]$Installer
)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$artifacts = Join-Path $root 'artifacts'

if (-not $Version) {
    $Version = [regex]::Match((Get-Content (Join-Path $root 'Cargo.toml') -Raw), '(?m)^version = "(\d+\.\d+\.\d+)"').Groups[1].Value
    if (-not $Version) { throw '讀不到 Cargo.toml 的版本號。' }
}
$name = "TaskbarPop-Setup-$Version.exe"
if (-not $Installer) { $Installer = Join-Path $artifacts $name }
if (-not (Test-Path -LiteralPath $Installer -PathType Leaf)) { throw "找不到安裝檔 $Installer。請先執行 pack.ps1，或用 -Installer 指定。" }
$setup = Get-Item -LiteralPath $Installer
# 下載網址用的是這個檔名；測試版的檔名結尾是 -test，也在這裡擋下。
if ($setup.Name -ne $name) { throw "安裝檔的檔名是 $($setup.Name)，不是 $name。" }
# Inno Setup 會在後面補空白。
$found = "$($setup.VersionInfo.ProductVersion)".Trim()
if ($found -ne $Version) { throw "安裝檔的版本是 $found，不是 $Version。" }

$identifier = 'evanz1215.TaskbarPop'
$repository = 'https://github.com/evanz1215/TaskbarPop'
$schema = '1.10.0'
$hash = (Get-FileHash -LiteralPath $setup.FullName -Algorithm SHA256).Hash

function Get-Header([string]$Type) { "# yaml-language-server: `$schema=https://aka.ms/winget-manifest.$Type.$schema.schema.json`n" }

# 發行者與 ProductCode 要和 setup.iss 的 AppPublisher、AppId 相同，winget 才認得已經安裝的那一份。
$files = [ordered]@{
    "$identifier.yaml" = (Get-Header 'version') + @"
PackageIdentifier: $identifier
PackageVersion: $Version
DefaultLocale: en-US
ManifestType: version
ManifestVersion: $schema
"@
    "$identifier.installer.yaml" = (Get-Header 'installer') + @"
PackageIdentifier: $identifier
PackageVersion: $Version
Platform:
- Windows.Desktop
MinimumOSVersion: 10.0.19045.0
InstallerType: inno
Scope: user
InstallModes:
- interactive
- silent
- silentWithProgress
UpgradeBehavior: install
ProductCode: TaskbarPop_is1
Installers:
- Architecture: x64
  InstallerUrl: $repository/releases/download/v$Version/$name
  InstallerSha256: $hash
ManifestType: installer
ManifestVersion: $schema
"@
    "$identifier.locale.en-US.yaml" = (Get-Header 'defaultLocale') + @"
PackageIdentifier: $identifier
PackageVersion: $Version
PackageLocale: en-US
Publisher: TaskbarPop
PublisherUrl: https://github.com/evanz1215
PublisherSupportUrl: $repository/issues
PackageName: TaskbarPop
PackageUrl: $repository
License: MIT
LicenseUrl: $repository/blob/v$Version/LICENSE
ShortDescription: Groups apps, files, folders and websites behind a few taskbar icons.
Description: |-
  TaskbarPop puts up to 12 apps, files, folders or websites behind one taskbar icon. Click the icon and they pop up above it, ready to open or switch to.
  You can drag files in from the desktop, drag icons to reorder them, and drop a file on an app to open it.
  It runs on 64-bit Windows 11 and Windows 10 version 22H2, and installs without administrator rights.
Moniker: taskbarpop
Tags:
- app-launcher
- launcher
- productivity
- taskbar
ReleaseNotesUrl: $repository/releases/tag/v$Version
ManifestType: defaultLocale
ManifestVersion: $schema
"@
}

$output = Join-Path $artifacts "winget\$Version"
# winget 會讀整個資料夾，不能留下上一次的檔案。
if (Test-Path $output) { Remove-Item $output -Recurse -Force }
$null = New-Item $output -ItemType Directory -Force
foreach ($file in $files.Keys) {
    [IO.File]::WriteAllText((Join-Path $output $file), $files[$file].Replace("`r`n", "`n") + "`n", [Text.UTF8Encoding]::new($false))
}
Write-Host "完成：$output"

if (Get-Command winget -ErrorAction SilentlyContinue) {
    winget validate --manifest $output --disable-interactivity
    if ($LASTEXITCODE -ne 0) { throw "winget validate 沒有通過（結束代碼 $LASTEXITCODE），原因請看上面的訊息。" }
}
else { Write-Warning '找不到 winget，所以沒有檢查產生的檔案。' }
Write-Host "還不能送審，要先發布 v$Version，而且發布的安裝檔就是這一個。"
