# Draws app/assets/icon.ico (PNG frames), pixel by pixel. Windows only, nothing to install.
# Usage: powershell -File scripts/make-icon.ps1
#
# A white key on two layers of light, on a tile of the app's warm black. The key is shaded like the caps of the drawn
# keyboard (crates/gui/src/draw/caps.rs) and the light falls like its light (draw/light.rs): gone before the edge.
# site/favicon.svg and the symbol `mark` in site/template.html are the same drawing by hand: change them with it.
$ErrorActionPreference = 'Stop'

$out = Join-Path $PSScriptRoot '..\app\assets\icon.ico'
# 16 to 48: tray, Explorer and taskbar at 100 % to 200 %. 64 to 224 by 16 and 32: what the setup window shows from
# 100 % to 350 %, which it would else scale down from a larger frame.
$sizes = 16, 20, 24, 32, 40, 48, 64, 80, 96, 112, 128, 144, 160, 192, 224, 256

# C# 5: Windows PowerShell compiles it.
Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.IO.Compression;

public static class LedSetterIcon {
    // The ink of the app, the two layers from the top down, and the tile. A small tile is darker: more of it is light.
    static readonly double[] Ink = Hex(0xf6f3ee), Rose = Hex(0xff4d6a), Amber = Hex(0xffb52e);
    static readonly double[] Tile = Hex(0x211f1d), SmallTile = Hex(0x1c1a18);

    static double[] Hex(int h) { return new[] { (h >> 16) / 255.0, (h >> 8 & 255) / 255.0, (h & 255) / 255.0 }; }
    static double Clamp(double v) { return Math.Max(0, Math.Min(1, v)); }
    static double Smooth(double t) { t = Clamp(t); return t * t * (3 - 2 * t); }

    // Distance from a point to a box with round corners, negative inside, and how much of a pixel there is covered.
    static double Box(double x0, double y0, double x1, double y1, double r, double x, double y) {
        double hw = (x1 - x0) / 2, hh = (y1 - y0) / 2;
        double qx = Math.Abs(x - x0 - hw) - hw + r, qy = Math.Abs(y - y0 - hh) - hh + r;
        double ox = Math.Max(qx, 0), oy = Math.Max(qy, 0);
        return Math.Sqrt(ox * ox + oy * oy) + Math.Min(Math.Max(qx, qy), 0) - r;
    }
    static double Cover(double distance) { return Clamp(0.5 - distance); }

    // Whole pixels at every size: the side of the key with its layers, and how far each layer looks out.
    static void Measure(int s, out int side, out int step) {
        switch (s) {
            case 16: side = 12; step = 2; return;
            case 20: side = 16; step = 3; return;
            case 24: side = 18; step = 3; return;
            case 32: side = 24; step = 4; return;
            case 40: side = 30; step = 5; return;
            case 48: side = 34; step = 6; return;
        }
        side = 2 * (int)Math.Round(s * 0.315);
        step = (int)Math.Round(s * 0.105);
    }

    // Adds the light of one layer at a point: 49 small lamps under its cap.
    static void Shine(double[] light, double[] colour, double power, double x0, double y0, double w, double h, double reach, double x, double y) {
        const int n = 7;
        for (int i = 0; i < n * n; i++) {
            double dx = (x - x0 - w * (i % n + 0.5) / n) / reach, dy = (y - y0 - h * (i / n + 0.5) / n) / reach;
            double far = 1 + (dx * dx + dy * dy) / 1.7;
            double k = power / (far * far) * w * h / (reach * reach) / (n * n);
            for (int c = 0; c < 3; c++) light[c] += k * colour[c];
        }
    }

    // The pixels of one frame, RGBA.
    static byte[] Frame(int s) {
        int side, step;
        Measure(s, out side, out step);
        bool small = s < 32;
        double at = (s - side) / 2, h = side - 2 * step, corner = s < 24 ? 3 : side * 0.19;
        double tileCorner = s <= 20 ? s * 0.22 : s * 0.225;
        // The light starts this far from the edge of the tile and is whole after `rise`.
        double from = s < 64 ? 0 : 4, rise = s * (s < 24 ? 0.12 : s < 48 ? 0.20 : 0.28);
        double reach = s * (small ? 0.22 : 0.25), unit = side * 0.82;
        var pixels = new byte[s * s * 4];
        for (int row = 0; row < s; row++) for (int column = 0; column < s; column++) {
            double x = column + 0.5, y = row + 0.5;

            // The tile, and the light on it. Mixed light goes grey fast: keep some of each colour.
            double alpha = Cover(Box(0, 0, s, s, tileCorner, x, y));
            var light = new double[3];
            Shine(light, Amber, 1.7, at, at + 2 * step, side, h, reach, x, y);
            Shine(light, Rose, 0.9, at, at + step, side, h, reach, x, y);
            double grey = (light[0] + light[1] + light[2]) / 3, top = 0;
            for (int c = 0; c < 3; c++) { light[c] = Math.Max(0, grey + (light[c] - grey) * 1.3); top = Math.Max(top, light[c]); }
            double inside = -Box(0, 0, s, s, small ? tileCorner : s * 0.42, x, y);
            double level = (1 - Math.Exp((small ? -1.44 : -2.6) * top)) * Smooth((inside - from) / rise) * 0.95;
            var pixel = new double[3];
            for (int c = 0; c < 3; c++) pixel[c] = (s < 48 ? SmallTile : Tile)[c] * (1 - level) + light[c] / top * level;

            // The layers, the lower one first: brightest in the middle and right under what lies on them.
            double across = Math.Abs(x - s / 2.0) / (side / 2.0);
            for (int layer = 2; layer > 0; layer--) {
                double y0 = at + layer * step, cover = Cover(Box(at, y0, at + side, y0 + h, corner, x, y));
                double near = Clamp((y0 + h - y) / step), white = 0, dim = 1;
                if (!small) {
                    white = 0.34 * (1 - across * across) * near;
                    dim = 1 - 0.10 * Math.Pow(across, 4);
                }
                for (int c = 0; c < 3; c++) {
                    double colour = (layer == 2 ? Amber : Rose)[c];
                    pixel[c] += (Clamp((colour + (1 - colour) * white) * dim) - pixel[c]) * cover;
                }
            }

            // The key: a skirt that is darker towards the bottom and takes some of the light, and a face like a dish.
            double key = Cover(Box(at, at, at + side, at + h, corner, x, y)), down = Clamp((y - at) / h);
            double scale = 1, add = 0, tint = 0;
            if (small) {
                if (y > at + h - (s < 24 ? 1 : 2)) scale = 0.82;
            } else {
                double left = at + 0.10 * unit, upper = at + 0.055 * unit, lower = at + h - 0.16 * unit;
                double face = Cover(Box(left, upper, s - left, lower, corner * 0.73, x, y));
                double lit = 0.04 + 0.16 * Clamp((y - upper) / (lower - upper));
                double skirt = down < 0.7 ? 0.05 + 0.12 * down / 0.7 : 0.17 + 0.15 * (down - 0.7) / 0.3;
                scale = (1 - face) * (1 - skirt) + face * (1 - lit);
                add = face * lit;
                tint = (1 - face) * 0.08 * Smooth((down - 0.35) / 0.65);
            }
            for (int c = 0; c < 3; c++) {
                double colour = Clamp(Ink[c] * scale + add);
                pixel[c] += (colour + (Rose[c] - colour) * tint - pixel[c]) * key;
            }

            int p = (row * s + column) * 4;
            for (int c = 0; c < 3; c++) pixels[p + c] = (byte)Math.Round(Clamp(pixel[c]) * 255);
            pixels[p + 3] = (byte)Math.Round(alpha * 255);
        }
        return pixels;
    }

    // A frame as a PNG file. Each row is kept as its difference to the one above: System.Drawing does not do that, and
    // its files are half as large again.
    public static byte[] Png(int s) {
        byte[] pixels = Frame(s);
        var raw = new byte[s * (s * 4 + 1)];
        for (int row = 0, to = 0; row < s; row++) {
            raw[to++] = 2;
            for (int i = row * s * 4; i < (row + 1) * s * 4; i++) raw[to++] = (byte)(pixels[i] - (row > 0 ? pixels[i - s * 4] : 0));
        }
        var data = new MemoryStream();
        data.Write(new byte[] { 0x78, 0xDA }, 0, 2);
        using (var deflate = new DeflateStream(data, CompressionLevel.Optimal, true)) deflate.Write(raw, 0, raw.Length);
        uint a = 1, b = 0;
        foreach (byte v in raw) { a = (a + v) % 65521; b = (b + a) % 65521; }
        data.Write(Big(b << 16 | a), 0, 4);

        var file = new MemoryStream();
        file.Write(new byte[] { 0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A }, 0, 8);
        Chunk(file, "IHDR", new byte[] { 0, 0, (byte)(s >> 8), (byte)s, 0, 0, (byte)(s >> 8), (byte)s, 8, 6, 0, 0, 0 });
        Chunk(file, "IDAT", data.ToArray());
        Chunk(file, "IEND", new byte[0]);
        return file.ToArray();
    }
    static byte[] Big(uint v) { return new[] { (byte)(v >> 24), (byte)(v >> 16), (byte)(v >> 8), (byte)v }; }
    static void Chunk(Stream file, string name, byte[] data) {
        var body = new byte[data.Length + 4];
        for (int i = 0; i < 4; i++) body[i] = (byte)name[i];
        data.CopyTo(body, 4);
        uint crc = 0xFFFFFFFF;
        foreach (byte v in body) {
            crc ^= v;
            for (int i = 0; i < 8; i++) crc = (crc & 1) != 0 ? crc >> 1 ^ 0xEDB88320 : crc >> 1;
        }
        file.Write(Big((uint)data.Length), 0, 4);
        file.Write(body, 0, body.Length);
        file.Write(Big(~crc), 0, 4);
    }
}
'@

$pngs = $sizes | ForEach-Object { , [LedSetterIcon]::Png($_) }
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
