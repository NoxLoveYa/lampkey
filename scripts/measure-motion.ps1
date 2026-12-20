<#
.SYNOPSIS
  Measures when the daemon writes frames to the keyboard: the cadence after a frame rate change, and the frames
  after a key press of a reactive effect.

.DESCRIPTION
  Starts a daemon of its own (LED_SETTER_INSTANCE=motion, LED_SETTER_LOG=debug), runs `profile_smoke motion ...`
  against it, stops the daemon with WM_ENDSESSION and lines up the "frame write took" lines of its log with the
  marks the smoke tool printed (both use the wall clock). Close any other led-setter daemon first: two daemons
  fight over the board. The press mode sends Left Ctrl through SendInput (harmless alone).

.EXAMPLE
  scripts\measure-motion.ps1 -Mode rate -Effect wave -From 15 -To 60
  scripts\measure-motion.ps1 -Mode press -Effect fade -Fps 30
#>
param(
    [Parameter(Mandatory)][ValidateSet('rate', 'press')][string]$Mode,
    [string]$Effect = 'wave',
    [int]$From = 15,
    [int]$To = 60,
    [int]$Fps = 30,
    [int]$HoldMs = 30,
    # LED_SETTER_INSTANCE of the daemon this script starts (its own lock, pipe and log folder).
    [string]$Instance = 'motion',
    [string]$Exe,
    [string]$Smoke
)

$ErrorActionPreference = 'Stop'
# Not parameter defaults: Windows PowerShell 5.1 leaves $PSScriptRoot empty there when a parameter is Mandatory.
if (-not $Exe) { $Exe = Join-Path $PSScriptRoot '..\target\release\led-setter.exe' }
if (-not $Smoke) { $Smoke = Join-Path $PSScriptRoot '..\target\release\examples\profile_smoke.exe' }
$env:LED_SETTER_INSTANCE = $Instance
$env:LED_SETTER_LOG = 'debug'
$log = Join-Path $env:LOCALAPPDATA "led-setter-$Instance\logs\daemon.log"
$epoch = [datetime]::new(1970, 1, 1, 0, 0, 0, [DateTimeKind]::Utc).Ticks

$daemon = Start-Process -FilePath (Resolve-Path $Exe) -ArgumentList '--tray' -PassThru
try {
    Start-Sleep -Seconds 3
    if ($daemon.HasExited) { throw 'daemon did not start' }
    $out = if ($Mode -eq 'rate') { & $Smoke motion rate $Effect $From $To } else { & $Smoke motion press $Effect $Fps $HoldMs }
    $out | Where-Object { $_ -notmatch '^MARK' } | Out-Host
    $marks = @{}
    foreach ($l in $out) { if ($l -match '^MARK (\w+) (\d+)') { $marks[$Matches[1]] = [double]$Matches[2] } }
    & $Smoke clean | Out-Null
}
finally {
    # WM_ENDSESSION, so the board returns to its own lighting. It throws when the daemon has no window: the
    # fallback below must still run.
    try { & (Join-Path $PSScriptRoot 'send-session-event.ps1') -ProcessId $daemon.Id -Event endsession | Out-Null } catch { Write-Warning $_ }
    if (-not $daemon.WaitForExit(10000)) {
        Write-Warning "daemon $($daemon.Id) did not exit by itself; stopping it"
        Stop-Process -Id $daemon.Id -Force
    }
}

# Microseconds of every frame the board was written, from the log's own clock (the line is logged after the write).
# The daemon logs every `write_frame` call; the provider returns at once (microseconds) when the dithered frame is
# what the board already shows, so calls under 1 ms are not writes.
$writes = foreach ($line in Get-Content $log) {
    if ($line -match '^(\S+) \[DEBUG\].*frame write took ([\d.]+)(ms|µs|us|s)') {
        $ts = ([datetime]::Parse($Matches[1], $null, 'RoundtripKind')).ToUniversalTime().Ticks
        $took = [double]$Matches[2] * @{ 'ms' = 1000; 'µs' = 1; 'us' = 1; 's' = 1e6 }[$Matches[3]]
        if ($took -lt 1000) { continue }
        [pscustomobject]@{ End = ($ts - $epoch) / 10; Took = $took }
    }
}

function Stat($values) {
    if (-not $values -or $values.Count -eq 0) { return 'n/a' }
    $m = $values | Measure-Object -Average -Minimum -Maximum
    $sorted = $values | Sort-Object
    $p95 = $sorted[[math]::Min($sorted.Count - 1, [int][math]::Floor(0.95 * $sorted.Count))]
    'n={0} mean {1:N1} ms, min {2:N1}, p95 {3:N1}, max {4:N1}' -f $m.Count, ($m.Average / 1000), ($m.Minimum / 1000), ($p95 / 1000), ($m.Maximum / 1000)
}
function Gaps($times) { for ($i = 1; $i -lt $times.Count; $i++) { $times[$i] - $times[$i - 1] } }

if ($Mode -eq 'rate') {
    $set = $marks['set']; $reply = $marks['reply']
    "SetSettings request round trip: {0:N1} ms" -f (($reply - $set) / 1000)
    $before = @($writes | Where-Object { $_.End -lt $set -and $_.End -gt $set - 2000000 } | ForEach-Object End)
    $after = @($writes | Where-Object { $_.End -ge $set -and $_.End -le $marks['end'] } | ForEach-Object End)
    "before ($From fps, last 2 s): " + (Stat @(Gaps $before))
    "after  ($To fps, all {0} writes): " -f $after.Count + (Stat @(Gaps $after))
    # Settled: the first write after which the next five gaps are all within 35 % of the new interval.
    $target = 1e6 / $To
    $settled = $null
    for ($i = 0; $i + 6 -lt $after.Count; $i++) {
        $g = @(Gaps $after[$i..($i + 5)])
        if (-not ($g | Where-Object { [math]::Abs($_ - $target) -gt 0.35 * $target })) { $settled = $after[$i]; break }
    }
    'first write after the request: {0:N1} ms' -f (($after[0] - $set) / 1000)
    if ($settled) { 'new cadence reached: {0:N1} ms after the request' -f (($settled - $set) / 1000) } else { 'new cadence NOT reached' }
    '--- first 12 gaps after the request (ms): ' + ((Gaps $after[0..11] | ForEach-Object { '{0:N1}' -f ($_ / 1000) }) -join ' ')
}
else {
    $press = $marks['press']; $release = $marks['release']
    # Up to the end mark: the profile switch of the clean-up writes once more.
    $after = @($writes | Where-Object { $_.End -ge $press -and $_.End -le $marks['end'] })
    $times = @($after | ForEach-Object End)
    'press to first write finished: {0:N1} ms (write took {1:N1} ms)' -f (($times[0] - $press) / 1000), ($after[0].Took / 1000)
    '--- write times after the press (ms from the press): ' + (($times | Select-Object -First 12 | ForEach-Object { '{0:N0}' -f (($_ - $press) / 1000) }) -join ' ')
    'press to release: {0:N1} ms' -f (($release - $press) / 1000)
    'write durations: ' + (Stat @($after | ForEach-Object Took))
    'frames after the press: {0}; last write {1:N0} ms after the release' -f $times.Count, (($times[-1] - $release) / 1000)
    $fade = @($times | Where-Object { $_ -ge $release })
    'gaps while fading (after the release): ' + (Stat @(Gaps $fade))
    '--- gaps (ms) after the release: ' + ((Gaps $fade | Select-Object -First 40 | ForEach-Object { '{0:N0}' -f ($_ / 1000) }) -join ' ')
}
