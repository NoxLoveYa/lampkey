# Builds the installer of led-setter: the small window of installer\ with the package of Inno Setup 6 in it.
# Used by CI (compile check) and the release workflow.
#   scripts\installer.ps1 [-OutDir <dir>] [-Exe <led-setter.exe>] [-Iscc <ISCC.exe>]
# The version is the workspace version in Cargo.toml. Fails on any compiler error or ISCC warning.
# Returns an object with Version and Setup (the installer's path).
param(
    [string]$OutDir,
    [string]$Exe,
    [string]$Iscc
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
if (-not $OutDir) { $OutDir = Join-Path $root 'installer\output' }
if (-not $Exe) { $Exe = Join-Path $root 'target\release\led-setter.exe' }
if (-not (Test-Path $Exe)) { throw "no exe at ${Exe}: run cargo build --release -p led-setter first" }

$toml = Get-Content (Join-Path $root 'Cargo.toml') -Raw
if ($toml -notmatch '(?ms)^\[workspace\.package\].*?^version\s*=\s*"([^"]+)"') { throw 'no workspace version in Cargo.toml' }
$version = $Matches[1]

# Exactly the files that are installed.
$stage = Join-Path $root 'target\setup-stage'
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage, $OutDir | Out-Null
Copy-Item $Exe "$stage\led-setter.exe"
Copy-Item "$root\LICENSE-MIT", "$root\LICENSE-APACHE" $stage
Copy-Item "$root\crates\gui\ui\fonts\OFL.txt" "$stage\LICENSE-HankenGrotesk-OFL.txt"
# A .txt opens without asking which program to use; About opens this file.
Copy-Item "$root\THIRD-PARTY.md" "$stage\THIRD-PARTY.txt"

$out = (Resolve-Path $OutDir).Path
& "$root\installer\build.ps1" -Stage $stage -Version $version -Out $out -Iscc $Iscc | Out-Host
$setup = Join-Path $out "led-setter-$version-windows-x64-setup.exe"
Move-Item -Force (Join-Path $out "led-setter-Setup-$version.exe") $setup

[pscustomobject]@{
    Version = $version
    Setup   = $setup
}
