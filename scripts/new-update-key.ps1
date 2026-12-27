#Requires -Version 7.3

<#
.SYNOPSIS
產生簽署自動更新用的一對金鑰。只需要做一次：換了金鑰，已經安裝的人就不能自動更新，所以私鑰要另外備份。已經有檔案時停止，不會覆寫。
.PARAMETER PrivateKey
私鑰要存到哪裡，不能在專案資料夾裡。沒有設密碼，拿到檔案的人就能發布更新。
.PARAMETER PublicKey
公鑰要存到哪裡，預設是程式內嵌的那一份。
#>
param(
    [string]$PrivateKey = (Join-Path $HOME '.taskbarpop-release\update-key.pem'),
    [string]$PublicKey = (Join-Path $PSScriptRoot '..\src\TaskbarPop\Update\update-key.pub')
)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$PrivateKey = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($PrivateKey)
$PublicKey = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($PublicKey)

if ($PrivateKey.StartsWith("$root\", [StringComparison]::OrdinalIgnoreCase)) { throw '私鑰不能放在專案資料夾裡。' }
foreach ($path in $PrivateKey, $PublicKey) {
    if (Test-Path -LiteralPath $path) { throw "已經有 $path，沒有產生金鑰。" }
}

# CreateNew：檢查之後才出現的檔案也不會被覆寫。
function Write-NewFile([string]$Path, [string]$Text) {
    $null = New-Item (Split-Path $Path) -ItemType Directory -Force
    $file = [IO.FileStream]::new($Path, [IO.FileMode]::CreateNew)
    try { $file.Write([Text.Encoding]::ASCII.GetBytes("$Text`n")) }
    finally { $file.Dispose() }
}

$key = [Security.Cryptography.ECDsa]::Create([Security.Cryptography.ECCurve+NamedCurves]::nistP256)
try {
    Write-NewFile $PrivateKey $key.ExportPkcs8PrivateKeyPem()
    Write-NewFile $PublicKey $key.ExportSubjectPublicKeyInfoPem()
}
finally { $key.Dispose() }
Write-Host "公鑰：$PublicKey"
Write-Host "私鑰：$PrivateKey"
Write-Host '請備份私鑰，不要給別人，也不要放進專案。'
