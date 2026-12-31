# Fails if a built lampkey.exe has a keyboard that nobody has tried on real hardware. The layout files of those are in
# crates/provider-*/layouts-untested/, and only a build with the feature `untested-boards` packs them, which a release
# must not be. CI and release.yml run it on what they build.
#   scripts\untested-boards.ps1 -Exe <lampkey.exe>
param([Parameter(Mandatory)][string]$Exe)
$ErrorActionPreference = 'Stop'

$files = Get-ChildItem (Join-Path $PSScriptRoot '..\crates\provider-*\layouts-untested\*\*.json')
$ids = @($files | ForEach-Object { "$($_.Directory.Name)/$($_.BaseName)" })

# Latin-1 keeps every byte as one character.
$program = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes((Resolve-Path $Exe).Path))
$found = @($ids | Where-Object { $program.Contains($_) })
if ($found) {
    throw "$Exe has keyboards nobody has tried on real hardware: $($found -join ', '). Build it without the feature untested-boards."
}
Write-Host "No untried keyboard in $Exe (layout ids looked for: $($ids.Count))"
