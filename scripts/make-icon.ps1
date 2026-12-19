# Regenerates app/assets/icon.ico (PNG-compressed multi-size icon) with System.Drawing. Windows only.
# Usage: powershell -File scripts/make-icon.ps1
Add-Type -AssemblyName System.Drawing

$out = Join-Path $PSScriptRoot '..\app\assets\icon.ico'
$sizes = 16, 24, 32, 48, 64, 256

# Dark navy tile (theme card) with a 3 x 2 block of RGB keys.
$tile = [System.Drawing.ColorTranslator]::FromHtml('#131b2e')
$edge = [System.Drawing.ColorTranslator]::FromHtml('#2e3950')
$keys = '#ff6b6b', '#5dd68f', '#60b6fa', '#f9c04c', '#c792ea', '#4dd0e1' |
    ForEach-Object { [System.Drawing.ColorTranslator]::FromHtml($_) }

function New-RoundRect([single]$x, [single]$y, [single]$w, [single]$h, [single]$r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = [Math]::Min(2 * $r, [Math]::Min($w, $h))
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    $p
}

function New-IconPng([int]$s) {
    $bmp = New-Object System.Drawing.Bitmap $s, $s, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'
    $g.Clear([System.Drawing.Color]::Transparent)

    $path = New-RoundRect 0 0 $s $s ($s * 0.22)
    $g.FillPath((New-Object System.Drawing.SolidBrush $tile), $path)
    if ($s -ge 32) { $g.DrawPath((New-Object System.Drawing.Pen $edge, ([Math]::Max(1, $s / 64))), $path) }

    $pad = $s * 0.14
    $gap = [Math]::Max(1, $s * 0.07)
    $cw = ($s - 2 * $pad - 2 * $gap) / 3
    $ch = $cw
    $top = ($s - (2 * $ch + $gap)) / 2
    for ($i = 0; $i -lt 6; $i++) {
        $x = $pad + ($i % 3) * ($cw + $gap)
        $y = $top + [Math]::Floor($i / 3) * ($ch + $gap)
        $k = New-RoundRect $x $y $cw $ch ($cw * 0.22)
        $g.FillPath((New-Object System.Drawing.SolidBrush $keys[$i]), $k)
    }
    $g.Dispose()
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    , $ms.ToArray()
}

$pngs = $sizes | ForEach-Object { , (New-IconPng $_) }
New-Item -ItemType Directory -Force (Split-Path $out) | Out-Null
$fs = [System.IO.File]::Create((Resolve-Path (Split-Path $out)).Path + '\icon.ico')
$bw = New-Object System.IO.BinaryWriter $fs
$bw.Write([uint16]0); $bw.Write([uint16]1); $bw.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $s = $sizes[$i]
    $dim = if ($s -ge 256) { 0 } else { $s }
    $bw.Write([byte]$dim); $bw.Write([byte]$dim); $bw.Write([byte]0); $bw.Write([byte]0)
    $bw.Write([uint16]1); $bw.Write([uint16]32)
    $bw.Write([uint32]$pngs[$i].Length); $bw.Write([uint32]$offset)
    $offset += $pngs[$i].Length
}
foreach ($p in $pngs) { $bw.Write($p) }
$bw.Dispose(); $fs.Dispose()
"wrote $out ($offset bytes)"
