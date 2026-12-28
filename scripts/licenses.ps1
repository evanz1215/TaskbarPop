<#
.SYNOPSIS
把程式用到的所有套件的授權聲明收進一個檔案。內容相同的只放一份，列出用到它的套件。
.PARAMETER Output
要存到哪個檔案。
#>
param([Parameter(Mandatory)][string]$Output)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$target = 'x86_64-pc-windows-msvc'
$manifest = Join-Path $root 'Cargo.toml'
$encoding = [Console]::OutputEncoding
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
try {
    # 只有會連結進執行檔的；建置與測試用的不用聲明。
    $used = cargo tree --manifest-path $manifest --locked -e 'normal,no-proc-macro' --target $target --prefix none -f '{p}' -p taskbarpop-app -p taskbarpop-settings
    if ($LASTEXITCODE -ne 0) { throw '讀不到用到的套件。' }
    $metadata = cargo metadata --manifest-path $manifest --locked --format-version 1 --filter-platform $target | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw '讀不到套件的資料。' }
}
finally { [Console]::OutputEncoding = $encoding }
$names = @{}
foreach ($line in $used) { if ($line -match '^(\S+) v(\S+)') { $names["$($Matches[1]) $($Matches[2])"] = $true } }
$packages = @($metadata.packages | Where-Object { $_.source -and $names["$($_.name) $($_.version)"] } | Sort-Object name, version)

# 有幾個套件只寫了授權的名稱，沒有附上全文。
$mit = @'
Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
'@
$gpui = $packages | Where-Object name -eq 'gpui'
$apache = Get-Content (Join-Path (Split-Path $gpui.manifest_path) 'LICENSE-APACHE') -Raw

$texts = [ordered]@{}
function Add-Text([string]$text, [string]$package) {
    $text = $text.Replace("`r`n", "`n").Trim()
    if (-not $texts.Contains($text)) { $texts[$text] = [Collections.Generic.List[string]]::new() }
    if (-not $texts[$text].Contains($package)) { $texts[$text].Add($package) }
}
foreach ($package in $packages) {
    $name = "$($package.name) $($package.version)"
    $files = @(Get-ChildItem (Split-Path $package.manifest_path) -File | Where-Object Name -match '^(licen[cs]e|copying|notice|unlicense|copyright)')
    foreach ($file in $files) { Add-Text (Get-Content -LiteralPath $file.FullName -Raw) $name }
    if ($files) { continue }
    $authors = if ($package.authors) { $package.authors -replace '\s*<.*?>' -join ', ' } else { "The $($package.name) contributors" }
    if ($package.license -match 'MIT') { Add-Text "MIT License`n`nCopyright (c) $authors`n`n$mit" $name }
    elseif ($package.license -match 'Apache-2\.0') { Add-Text $apache $name }
    else { throw "$name 沒有附授權聲明（$($package.license)）。" }
}

$lines = [Collections.Generic.List[string]]::new()
$lines.Add("TaskbarPop uses the Rust standard library (https://www.rust-lang.org, MIT OR Apache-2.0; see rust-std.html) and the packages below.`nThe source code of every package is available at https://crates.io/crates/<name>/<version>.`n")
foreach ($package in $packages) { $lines.Add("$($package.name) $($package.version) - $($package.license)$(if ($package.repository) { " - $($package.repository)" })") }
foreach ($text in $texts.Keys) { $lines.Add("`n$('=' * 80)`n$($texts[$text] -join ', ')`n$('-' * 80)`n$text") }
$null = New-Item (Split-Path $Output) -ItemType Directory -Force
[IO.File]::WriteAllText($Output, ($lines -join "`n") + "`n", [Text.UTF8Encoding]::new($false))
Write-Host "授權聲明：$($packages.Count) 個套件，$($texts.Count) 份內容"
