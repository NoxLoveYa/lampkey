<#
.SYNOPSIS
Builds <Name>-Setup-<version>.exe: the window with the setup made by Inno Setup in it.

.EXAMPLE
.\build.ps1
The sample app "Lumen", into target\setup.

.EXAMPLE
.\build.ps1 -Stage ..\target\stage -Version 1.4.0 -Out ..\target\setup
#>
param(
    # The folder with exactly the files to install. Without it: the sample.
    [string]$Stage,
    [string]$App = "$PSScriptRoot\app.iss",
    [string]$Script = "$PSScriptRoot\setup.iss",
    # Instead of AppVersion and AppIcon in app.iss.
    [string]$Version,
    [string]$Icon,
    [string]$Out,
    [string]$Iscc,
    # Signs the file at $args[0], for example { signtool sign /fd sha256 $args[0] }.
    [scriptblock]$Sign,
    [int]$Jobs
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 3
$triple = 'x86_64-pc-windows-msvc'

function Invoke-Checked([string]$Program, [string[]]$Arguments) {
    # cargo writes to stderr, which is no error in Windows PowerShell only without 'Stop'.
    $ErrorActionPreference = 'Continue'
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Program ended with $LASTEXITCODE" }
}

if (-not $Iscc) {
    $places = "$env:LOCALAPPDATA\Programs", ${env:ProgramFiles(x86)}, $env:ProgramFiles
    $Iscc = $places | ForEach-Object { "$_\Inno Setup 6\ISCC.exe" } | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $Iscc) { throw 'Inno Setup 6 is missing: https://jrsoftware.org/isdl.php' }
}
$target = (cargo metadata --format-version 1 --no-deps --manifest-path "$PSScriptRoot\Cargo.toml" | ConvertFrom-Json).target_directory
if (-not $Out) { $Out = "$target\setup" }
$work = "$target\setup-work"
New-Item -ItemType Directory -Force $Out, $work | Out-Null

# ---- The window ----
$App = (Resolve-Path $App).Path
$set = @{
    # The C runtime inside: a new PC has none. For this target only, so that the build scripts stay as they are.
    CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = '-C target-feature=+crt-static'
    CARGO_PROFILE_RELEASE_OPT_LEVEL               = 's'
    CARGO_PROFILE_RELEASE_LTO                     = 'fat'
    CARGO_PROFILE_RELEASE_CODEGEN_UNITS           = '1'
    CARGO_PROFILE_RELEASE_PANIC                   = 'abort'
    CARGO_PROFILE_RELEASE_STRIP                   = 'symbols'
    SETUP_APP                                     = $App
    SETUP_VERSION                                 = $Version
    SETUP_ICON                                    = if ($Icon) { (Resolve-Path $Icon).Path } else { '' }
}
$before = @{}
foreach ($name in $set.Keys) {
    $before[$name] = [Environment]::GetEnvironmentVariable($name)
    [Environment]::SetEnvironmentVariable($name, $set[$name])
}
try {
    $build = @('build', '--release', '--locked', '--target', $triple, '--manifest-path', "$PSScriptRoot\Cargo.toml")
    if ($Jobs) { $build += '-j', $Jobs }
    Invoke-Checked cargo ($build + '--bins')
    if (-not $Stage) {
        Invoke-Checked cargo ($build + '--example', 'lumen')
        $Stage = "$work\sample"
        New-Item -ItemType Directory -Force $Stage | Out-Null
        Copy-Item "$target\$triple\release\examples\lumen.exe" $Stage
    }
}
finally {
    foreach ($name in $before.Keys) { [Environment]::SetEnvironmentVariable($name, $before[$name]) }
}
$Stage = (Resolve-Path $Stage).Path
$bin = (Select-String "$PSScriptRoot\Cargo.toml" -Pattern '^name = "(.+)"' | Select-Object -First 1).Matches.Groups[1].Value
$remover = "$work\uninstall.exe"
Copy-Item "$target\$triple\release\$bin.exe" $remover -Force
if ($Sign) { & $Sign $remover }

# ---- The package of Inno Setup ----
$defines = "/DApp=$App", "/DStage=$Stage", "/DRemover=$remover"
# The folders of the app, each ended with |, a folder before those inside it: window.iss unlinks them.
# shortcut: on the command line, which Windows ends at 32,767 characters (ISCC then does not start); several hundred
# folders need a file for the list.
$base = (Get-Item $Stage).FullName.TrimEnd('\')
$folders = Get-ChildItem $base -Directory -Recurse -Force | ForEach-Object { $_.FullName.Substring($base.Length + 1) + '|' }
$defines += "/DFolders=$($folders -join '')"
# Its files, the same way: window.iss looks only whether these are in use.
$files = Get-ChildItem $base -File -Recurse -Force | ForEach-Object { $_.FullName.Substring($base.Length + 1) + '|' }
$defines += "/DFiles=$($files -join '')"
if ($Version) { $defines += "/DAppVersion=$Version" }
if ($Icon) { $defines += "/DAppIcon=$((Resolve-Path $Icon).Path)" }
# Without /Q, which hides warnings: a warning ends the build.
$ErrorActionPreference = 'Continue'
$log = & $Iscc "/O$work" @defines (Resolve-Path $Script).Path 2>&1 | ForEach-Object { "$_" }
$exit = $LASTEXITCODE
$ErrorActionPreference = 'Stop'
$log | Write-Host
if ($exit -ne 0) { throw "$Iscc ended with $exit" }
if ($log -match '^\s*Warning:') { throw 'ISCC reported warnings: see them above' }

# ---- Both in one file ----
$name = (Select-String $App -Pattern '^#define AppName "(.+)"').Matches[0].Groups[1].Value
if (-not $Version) { $Version = (Select-String $App -Pattern '#define AppVersion "(.+)"').Matches[0].Groups[1].Value }
$setup = Join-Path (Resolve-Path $Out).Path "$($name -replace '[^\w.-]+', '-')-Setup-$Version.exe"
Copy-Item "$target\$triple\release\$bin.exe" $setup -Force

Add-Type -Namespace Setup -Name Resources -MemberDefinition @'
[DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)]
public static extern IntPtr BeginUpdateResourceW(string file, bool deleteOthers);
[DllImport("kernel32", SetLastError = true)]
public static extern bool UpdateResourceW(IntPtr update, IntPtr type, IntPtr name, ushort language, byte[] data, int size);
[DllImport("kernel32", SetLastError = true)]
public static extern bool EndUpdateResourceW(IntPtr update, bool discard);
'@
function Assert-Win32([bool]$Ok, [string]$What) {
    if (-not $Ok) { throw "$What`: $([ComponentModel.Win32Exception]::new([Runtime.InteropServices.Marshal]::GetLastWin32Error()).Message)" }
}
[long]$bytes = (Get-ChildItem $Stage, $remover -Recurse -File | Measure-Object Length -Sum).Sum
# The ids in src\private.rs.
$parts = @{ 1 = [IO.File]::ReadAllBytes("$work\package.exe"); 2 = [BitConverter]::GetBytes($bytes) }
$update = [Setup.Resources]::BeginUpdateResourceW($setup, $false)
Assert-Win32 ($update -ne [IntPtr]::Zero) 'The setup can not be opened'
foreach ($id in $parts.Keys) {
    $rcdata = [IntPtr]10
    Assert-Win32 ([Setup.Resources]::UpdateResourceW($update, $rcdata, [IntPtr]$id, 0, $parts[$id], $parts[$id].Length)) 'The package does not fit'
}
Assert-Win32 ([Setup.Resources]::EndUpdateResourceW($update, $false)) 'The package was not written'
if ($Sign) { & $Sign $setup }

$size = { '{0:n1} MB' -f ((Get-Item $args[0]).Length / 1MB) }
Write-Host "The window alone: $(& $size $remover)"
Write-Host "The package:      $(& $size "$work\package.exe")"
Write-Host "$setup ($(& $size $setup))"
