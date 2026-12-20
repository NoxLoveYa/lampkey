# Compiles the per-user installer with Inno Setup 6. Used by CI (compile check) and the release workflow.
#   installer\build.ps1 [-OutDir <dir>] [-Exe <led-setter.exe>] [-Iscc <ISCC.exe>]
# The version is the workspace version in Cargo.toml. Fails on any compiler warning.
# Returns an object with Version and Setup (the installer's path).
param(
    [string]$OutDir = (Join-Path $PSScriptRoot 'output'),
    [string]$Exe,
    [string]$Iscc
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
if (-not $Exe) { $Exe = Join-Path $root 'target\release\led-setter.exe' }
if (-not (Test-Path $Exe)) { throw "no exe at ${Exe}: run cargo build --release first" }

$toml = Get-Content (Join-Path $root 'Cargo.toml') -Raw
if ($toml -notmatch '(?ms)^\[workspace\.package\].*?^version\s*=\s*"([^"]+)"') { throw 'no workspace version in Cargo.toml' }
$version = $Matches[1]

if (-not $Iscc) {
    # GitHub's Windows runners have Inno Setup 6 preinstalled, but not on PATH.
    $Iscc = (Get-Command iscc -ErrorAction SilentlyContinue).Source
    if (-not $Iscc) { $Iscc = Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe' }
}
if (-not (Test-Path $Iscc)) { throw "Inno Setup 6 compiler not found at ${Iscc}" }

New-Item -ItemType Directory -Force $OutDir | Out-Null
# A native command's stderr must not throw before the exit code and warnings are checked.
$ErrorActionPreference = 'Continue'
$log = & $Iscc "/DAppVersion=$version" "/DExePath=$((Resolve-Path $Exe).Path)" "/O$((Resolve-Path $OutDir).Path)" (Join-Path $PSScriptRoot 'led-setter.iss') 2>&1 | ForEach-Object { "$_" }
$exit = $LASTEXITCODE
$ErrorActionPreference = 'Stop'
$log | Write-Host
if ($exit -ne 0) { throw "iscc failed with exit code $exit" }
if ($log -match '^\s*Warning:') { throw 'iscc reported warnings' }

[pscustomobject]@{
    Version = $version
    Setup   = (Resolve-Path (Join-Path $OutDir "led-setter-$version-windows-x64-setup.exe")).Path
}
