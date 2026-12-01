param(
    [string]$OutputPath = (Join-Path $PSScriptRoot "..\src\PeripheralHub.App\Assets\app.ico")
)

$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing

$outDir = Split-Path -Parent $OutputPath
if (-not (Test-Path $outDir)) {
    New-Item -ItemType Directory -Path $outDir -Force | Out-Null
}

function New-RoundedRectPath([float]$x, [float]$y, [float]$w, [float]$h, [float]$r) {
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $r * 2
    $path.AddArc($x, $y, $d, $d, 180, 90)
    $path.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $path.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $path.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $path.CloseFigure()
    return $path
}

function Render-IconPng([int]$size) {
    $bmp = New-Object System.Drawing.Bitmap($size, $size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)

    $s = [float]$size
    $pad = $s * 0.06
    $boxW = $s - ($pad * 2)
    $radius = [Math]::Max([float]2.0, [float]($boxW * 0.24))

    # Fluent Windows 11 blue gradient background badge
    $bgPath = New-RoundedRectPath $pad $pad $boxW $boxW $radius
    $rect = New-Object System.Drawing.RectangleF($pad, $pad, $boxW, $boxW)
    $gradBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        $rect,
        [System.Drawing.Color]::FromArgb(255, 0, 120, 212),
        [System.Drawing.Color]::FromArgb(255, 16, 178, 224),
        45.0
    )
    $g.FillPath($gradBrush, $bgPath)

    # Subtle top highlight stroke
    $borderPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(90, 255, 255, 255), [float][Math]::Max(1.0, $s * 0.025))
    $g.DrawPath($borderPen, $bgPath)

    # Battery outline in crisp white
    $batW = [float]($s * 0.48)
    $batH = [float]($s * 0.30)
    $batX = [float]($s * 0.19)
    $batY = [float](($s - $batH) * 0.5 + ($s * 0.06))
    $batR = [float][Math]::Max(1.5, $s * 0.05)
    $stroke = [float][Math]::Max(1.4, $s * 0.055)

    $batPath = New-RoundedRectPath $batX $batY $batW $batH $batR
    $whitePen = New-Object System.Drawing.Pen([System.Drawing.Color]::White, $stroke)
    $g.DrawPath($whitePen, $batPath)

    # Battery positive terminal nub
    $nubW = [float][Math]::Max(1.5, $s * 0.055)
    $nubH = [float]($batH * 0.42)
    $nubX = [float]($batX + $batW + ($stroke * 0.65))
    $nubY = [float]($batY + ($batH - $nubH) * 0.5)
    $whiteBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::White)
    $g.FillRectangle($whiteBrush, $nubX, $nubY, $nubW, $nubH)

    # Inner battery charge bar (vivid mint green)
    $fillInset = [float]($stroke * 1.15)
    $fillW = [float](($batW - ($fillInset * 2)) * 0.78)
    $fillH = [float]($batH - ($fillInset * 2))
    if ($fillW -gt 1 -and $fillH -gt 1) {
        $fillPath = New-RoundedRectPath ($batX + $fillInset) ($batY + $fillInset) $fillW $fillH ([float][Math]::Max(1.0, $batR * 0.45))
        $mintBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 110, 240, 172))
        $g.FillPath($mintBrush, $fillPath)
        $mintBrush.Dispose()
        $fillPath.Dispose()
    }

    # Wireless arcs at top-right representing Bluetooth + 2.4GHz peripherals
    $arcPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(245, 255, 255, 255), [float][Math]::Max(1.2, $s * 0.048))
    $arcPen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
    $arcPen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round

    $cx = [float]($s * 0.68)
    $cy = [float]($s * 0.34)
    foreach ($rFactor in @(0.11, 0.19)) {
        $r = [float]($s * $rFactor)
        $g.DrawArc($arcPen, [float]($cx - $r), [float]($cy - $r), [float]($r * 2), [float]($r * 2), [float]-75, [float]100)
    }

    $arcPen.Dispose()
    $whiteBrush.Dispose()
    $whitePen.Dispose()
    $batPath.Dispose()
    $borderPen.Dispose()
    $gradBrush.Dispose()
    $bgPath.Dispose()
    $g.Dispose()

    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    $bytes = $ms.ToArray()
    $ms.Dispose()
    return ,$bytes
}

$sizes = @(16, 24, 32, 48, 64, 256)
$pngList = New-Object 'System.Collections.Generic.List[byte[]]'
foreach ($sz in $sizes) {
    [byte[]]$imgBytes = Render-IconPng $sz
    $pngList.Add($imgBytes)
}

$fs = [System.IO.File]::Create($OutputPath)
$bw = New-Object System.IO.BinaryWriter($fs)

# ICONDIR header
$bw.Write([UInt16]0)             # Reserved
$bw.Write([UInt16]1)             # Type = 1 (ICO)
$bw.Write([UInt16]$sizes.Count)  # Image count

$offset = 6 + (16 * $sizes.Count)
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $sz = $sizes[$i]
    [byte[]]$png = $pngList[$i]
    $dimByte = if ($sz -ge 256) { [byte]0 } else { [byte]$sz }
    $bw.Write($dimByte)            # Width
    $bw.Write($dimByte)            # Height
    $bw.Write([byte]0)             # ColorCount
    $bw.Write([byte]0)             # Reserved
    $bw.Write([UInt16]1)           # Planes
    $bw.Write([UInt16]32)          # BitCount
    $bw.Write([UInt32]$png.Length) # BytesInRes
    $bw.Write([UInt32]$offset)     # ImageOffset
    $offset += $png.Length
}

for ($i = 0; $i -lt $pngList.Count; $i++) {
    $bw.Write([byte[]]$pngList[$i])
}

$bw.Dispose()
$fs.Dispose()
Write-Output "Generated icon at $OutputPath ($((Get-Item $OutputPath).Length) bytes)"
