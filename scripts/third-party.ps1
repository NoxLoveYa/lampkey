# Writes THIRD-PARTY.md from about.toml, about.hbs and the licences of Slint, of the font and of native-ui-kit.
#   scripts\third-party.ps1 [-Check]     -Check fails when the file in the repo is out of date (CI).
# Needs: cargo install cargo-about --locked --version 0.9.3 --features cli
param([switch]$Check)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$out = Join-Path $root 'THIRD-PARTY.md'
$tmp = [IO.Path]::GetTempFileName()
Push-Location $root
try {
    # --frozen: the texts come from the crates, never from a web service, so every machine writes the same file.
    cargo fetch --locked
    if ($LASTEXITCODE -ne 0) { throw "cargo fetch failed with exit code $LASTEXITCODE" }
    cargo about generate --frozen --fail -m app/Cargo.toml -c about.toml -o $tmp about.hbs
    if ($LASTEXITCODE -ne 0) { throw "cargo about failed with exit code $LASTEXITCODE" }
    # The installer links no crate the app does not, so one list is for both. One that did would be missing from it.
    $linked = {
        param($package)
        # GitHub's runs ask for colours, which would be taken for a part of the names.
        cargo tree --frozen --color never -p $package -e normal --target x86_64-pc-windows-msvc --prefix none --format '{p}' |
            ForEach-Object { $_ -replace ' \(.*\)', '' }
        if ($LASTEXITCODE -ne 0) { throw "cargo tree failed with exit code $LASTEXITCODE" }
    }
    $app = & $linked 'lampkey'
    $extra = & $linked 'lampkey-setup' | Where-Object { $_ -notin $app -and $_ -notmatch '^lampkey-setup ' }
    if ($extra) { throw "the installer links crates that about.toml's run of app/ does not list: $($extra -join ', ')" }
    # cargo-about finds no licence file for the licence of Slint we take: it comes from the crate.
    $meta = cargo metadata --frozen --format-version 1 --filter-platform x86_64-pc-windows-msvc | ConvertFrom-Json
    $slint = Split-Path ($meta.packages | Where-Object { $_.name -eq 'slint' }).manifest_path
    # cargo-about leaves out native-ui-kit, whose crates are not published (`private` in about.toml). Its notice comes
    # from the source Cargo.lock pins: <kit>/crates/nuk/Cargo.toml.
    $kit = Split-Path (Split-Path (Split-Path ($meta.packages | Where-Object { $_.name -eq 'nuk' }).manifest_path))
    $text = [IO.File]::ReadAllText($tmp)
    foreach ($part in @(
            @('Slint', (Join-Path $slint 'LICENSES/LicenseRef-Slint-Royalty-free-2.0.md')),
            @('Hanken Grotesk', (Join-Path $root 'crates/gui/ui/fonts/OFL.txt')),
            @('native-ui-kit', (Join-Path $kit 'LICENSE-MIT')))) {
        $licence = [IO.File]::ReadAllText($part[1]).TrimEnd()
        $text += "## $($part[0])`n`n" + '```text' + "`n" + $licence + "`n" + '```' + "`n`n"
    }
    $text = $text.TrimEnd() + "`n"
    $text = $text.Replace("`r`n", "`n")
    if (-not $Check) {
        [IO.File]::WriteAllText($out, $text)
    } elseif (-not (Test-Path $out) -or [IO.File]::ReadAllText($out).Replace("`r`n", "`n") -cne $text) {
        throw 'THIRD-PARTY.md is out of date: run scripts/third-party.ps1'
    }
} finally {
    Pop-Location
    Remove-Item $tmp
}
