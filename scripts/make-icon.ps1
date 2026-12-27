<#
.SYNOPSIS
畫 TaskbarPop 的圖示，寫成 8 個尺寸的 .ico。改了圖案才需要重跑，平常建置直接用已經產生的檔案。
.PARAMETER OutFile
輸出位置，預設是 src\TaskbarPop\TaskbarPop.ico。
#>
param(
    [string]$OutFile = (Join-Path $PSScriptRoot '..\src\TaskbarPop\TaskbarPop.ico')
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName PresentationCore, WindowsBase
$OutFile = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutFile)

$sizes = 256, 64, 48, 40, 32, 24, 20, 16
$blue = New-Object Windows.Media.SolidColorBrush ([Windows.Media.Color]::FromRgb(0x0F, 0x6C, 0xBD))
$white = [Windows.Media.Brushes]::White

# 藍色圓角底，三個白點排成弧形，下面的白色橫線代表工作列。
# 座標照 docs/spec.md「程式圖示」，以 32×32 為準，每個尺寸等比例各自畫。
function New-IconPng([int]$Size) {
    $unit = $Size / 32
    $small = $Size -le 24

    # 24 以下對齊整數像素（最多移 0.5 像素），邊緣才清楚。
    function Get-Pixel([double]$At) {
        if ($small) { [Math]::Round($At * $unit, [MidpointRounding]::AwayFromZero) } else { $At * $unit }
    }

    # 左右對稱，右半邊用鏡射算，對齊後才不會歪。
    $edge = Get-Pixel 1
    $plate = New-Object Windows.Rect $edge, $edge, ($Size - 2 * $edge), ($Size - 2 * $edge)
    $left = Get-Pixel 9
    $top = Get-Pixel 22
    $line = New-Object Windows.Rect $left, $top, ($Size - 2 * $left), ((Get-Pixel 25) - $top)
    $side = Get-Pixel 7.5
    $low = Get-Pixel 15
    $radius = 2.75 * $unit
    if ($small) { $radius = [Math]::Max($radius, 1.5) } # 16px 時圓心周圍的 4 個像素才會全白

    $visual = New-Object Windows.Media.DrawingVisual
    $context = $visual.RenderOpen()
    $context.DrawRoundedRectangle($blue, $null, $plate, 7 * $unit, 7 * $unit)
    $context.DrawRoundedRectangle($white, $null, $line, 1.5 * $unit, 1.5 * $unit)
    $context.DrawEllipse($white, $null, (New-Object Windows.Point $side, $low), $radius, $radius)
    $context.DrawEllipse($white, $null, (New-Object Windows.Point ($Size / 2), (Get-Pixel 9.5)), $radius, $radius)
    $context.DrawEllipse($white, $null, (New-Object Windows.Point ($Size - $side), $low), $radius, $radius)
    $context.Close()

    $bitmap = New-Object Windows.Media.Imaging.RenderTargetBitmap $Size, $Size, 96, 96, ([Windows.Media.PixelFormats]::Pbgra32)
    $bitmap.Render($visual)
    $encoder = New-Object Windows.Media.Imaging.PngBitmapEncoder
    $encoder.Frames.Add([Windows.Media.Imaging.BitmapFrame]::Create($bitmap))
    $stream = New-Object IO.MemoryStream
    $encoder.Save($stream)
    , $stream.ToArray()
}

$images = @($sizes | ForEach-Object { , (New-IconPng $_) })
$ico = New-Object IO.MemoryStream
$writer = New-Object IO.BinaryWriter $ico
$writer.Write([uint16]0)
$writer.Write([uint16]1)
$writer.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $side = [byte]($sizes[$i] % 256) # 格式規定 256 寫成 0
    $writer.Write($side)
    $writer.Write($side)
    $writer.Write([uint16]0)
    $writer.Write([uint16]1)
    $writer.Write([uint16]32)
    $writer.Write([int]$images[$i].Length)
    $writer.Write([int]$offset)
    $offset += $images[$i].Length
}
foreach ($image in $images) { $writer.Write([byte[]]$image) }
$writer.Flush()
[IO.File]::WriteAllBytes($OutFile, $ico.ToArray())
Write-Host "已寫入 $OutFile（$($ico.Length) 位元組）"
