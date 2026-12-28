#Requires -Version 7.1

<#
.SYNOPSIS
產生自動更新用的 TaskbarPop-update.json：安裝檔的版本、大小、SHA-256 與簽章。簽完用公鑰驗一次，不通過就停止，不留下檔案。
.PARAMETER Installer
要簽的安裝檔。
.PARAMETER Version
安裝檔的版本，x.y.z。
.PARAMETER PrivateKey
new-update-key.ps1 產生的私鑰。
.PARAMETER PublicKey
驗證用的公鑰，要和安裝檔裡的程式內嵌的相同。預設是正式版的公鑰。
.PARAMETER Output
要存到哪裡，預設和安裝檔放在一起。
#>
param(
    [Parameter(Mandatory)][string]$Installer,
    # 規則和 UpdateVersion 相同，否則程式不會接受。
    [Parameter(Mandatory)][ValidatePattern('^(0|[1-9]\d{0,8})(\.(0|[1-9]\d{0,8})){2}\z')][string]$Version,
    [string]$PrivateKey = (Join-Path $HOME '.taskbarpop-release\update-key.pem'),
    [string]$PublicKey = (Join-Path $PSScriptRoot '..\src\TaskbarPop\Update\update-key.pub'),
    [string]$Output
)

$ErrorActionPreference = 'Stop'
$setup = Get-Item -LiteralPath $Installer
if (-not $Output) { $Output = Join-Path $setup.DirectoryName 'TaskbarPop-update.json' }
if (Test-Path -LiteralPath $Output) { Remove-Item -LiteralPath $Output }
# 範圍和 UpdateManifest 相同，否則程式不會接受。
if ($setup.Length -lt 1MB -or $setup.Length -gt 300MB) { throw "安裝檔的大小不對：$($setup.Length) 位元組。" }

function Get-Hash { (Get-FileHash -LiteralPath $setup.FullName -Algorithm SHA256).Hash.ToLowerInvariant() }

# 和 UpdateManifest 驗的內容一字不差。
function Get-SignedBytes($Manifest) {
    [Text.Encoding]::UTF8.GetBytes("TaskbarPop-update-v1`n$($Manifest.version)`n$($Manifest.size)`n$($Manifest.sha256)")
}

$sha256 = [Security.Cryptography.HashAlgorithmName]::SHA256
$manifest = [ordered]@{ version = $Version; size = $setup.Length; sha256 = Get-Hash }
$key = [Security.Cryptography.ECDsa]::Create()
try {
    $key.ImportFromPem((Get-Content -LiteralPath $PrivateKey -Raw))
    $manifest.signature = [Convert]::ToBase64String($key.SignData((Get-SignedBytes $manifest), $sha256))
}
finally { $key.Dispose() }

$valid = $false
$key = [Security.Cryptography.ECDsa]::Create()
try {
    $manifest | ConvertTo-Json | Set-Content -LiteralPath $Output -Encoding utf8NoBOM
    # 重新讀檔，驗的才是真的要發布的內容。
    $saved = Get-Content -LiteralPath $Output -Raw | ConvertFrom-Json
    $key.ImportFromPem((Get-Content -LiteralPath $PublicKey -Raw))
    $valid = $key.VerifyData((Get-SignedBytes $saved), [Convert]::FromBase64String($saved.signature), $sha256) -and
        $saved.size -eq (Get-Item -LiteralPath $setup.FullName).Length -and $saved.sha256 -ceq (Get-Hash)
}
finally {
    $key.Dispose()
    if (-not $valid -and (Test-Path -LiteralPath $Output)) { Remove-Item -LiteralPath $Output }
}
if (-not $valid) { throw "簽章驗不過：公鑰 $PublicKey 和私鑰不是同一對，或安裝檔在簽章時改過。沒有產生 TaskbarPop-update.json。" }
Write-Host "完成：$Output"
