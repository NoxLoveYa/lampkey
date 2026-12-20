<#
.SYNOPSIS
  Measures the tray-only led-setter daemon at idle: private bytes, CPU time and thread context switches/s.

.DESCRIPTION
  Uses a daemon that already runs, or starts one from -Exe (and stops only that one at the end).
  Samples PrivateMemorySize64 and CPU time from Get-Process, and the per-thread counter
  \Thread(led-setter*)\Context Switches/sec once a second, keeping only threads of the daemon's pid.
  Targets (docs/ARCHITECTURE.md section 3): private bytes <= 5 MB, 0 context switches/s, 0 % CPU.
  Counter names are English; on a localized Windows run `lodctr /R` or adapt the paths below.

.EXAMPLE
  powershell -NoProfile -ExecutionPolicy Bypass -File scripts\measure-idle.ps1
#>
param(
    [string]$Exe = (Join-Path $PSScriptRoot '..\target\release\led-setter.exe'),
    [int]$Seconds = 60,
    [double]$MaxPrivateMB = 5,
    # Start a daemon of its own even when another one runs (set LED_SETTER_INSTANCE so it has its own lock and pipe).
    [switch]$Fresh,
    # Measure a profile with this effect instead of the active one: static, breathing, wave, spectrum, ripple or fade.
    # Needs the profile_smoke example (cargo build --release -p daemon --example profile_smoke) and the same
    # LED_SETTER_INSTANCE as the daemon. The profile is deleted again at the end.
    [string]$Effect,
    [int]$Fps = 30,
    # With a reactive -Effect: press a key once before sampling, so the sample covers the time after the fade.
    [switch]$Tap,
    [double]$MaxAnimatedPrivateMB = 6,
    [double]$MaxAnimatedCpuPercent = 0.5,
    [string]$Smoke = (Join-Path $PSScriptRoot '..\target\release\examples\profile_smoke.exe')
)

$ErrorActionPreference = 'Stop'
$animated = $Effect -in 'breathing', 'wave', 'spectrum'

function Get-Daemon {
    # The daemon is the led-setter process without --gui.
    Get-CimInstance Win32_Process -Filter "Name = 'led-setter.exe'" |
        Where-Object { $_.CommandLine -notmatch '--gui' } | Select-Object -First 1
}

$started = $null
$daemon = if ($Fresh) { $null } else { Get-Daemon }
if ($daemon) {
    $daemonPid = [int]$daemon.ProcessId
}
else {
    # Measure the process this script started, never another one found by command line.
    $started = Start-Process -FilePath (Resolve-Path $Exe) -ArgumentList '--tray' -PassThru
    Start-Sleep -Seconds 3
    if ($started.HasExited) { throw 'daemon did not start (it exited, or another daemon owns the instance lock)' }
    $daemonPid = $started.Id
}

try {
    if ($Effect) {
        & $Smoke set $Effect $Fps | Out-Host
        if ($LASTEXITCODE) { throw "profile_smoke set $Effect $Fps failed" }
        if ($Tap) { & $Smoke tap | Out-Host }
    }
    # Let start-up work, and a faded key press, settle before sampling.
    Start-Sleep -Seconds 5

    $proc = Get-Process -Id $daemonPid
    $cpuBefore = $proc.TotalProcessorTime.TotalSeconds
    $paths = '\Thread(led-setter*)\Context Switches/sec', '\Thread(led-setter*)\ID Process'
    "Sampling pid $daemonPid for $Seconds s..."
    # One call per second: a thread that exits mid-run makes a multi-sample call fail as a whole.
    $samples = @()
    $skipped = 0
    for ($i = 0; $i -lt $Seconds; $i++) {
        try { $samples += Get-Counter -Counter $paths -SampleInterval 1 -MaxSamples 1 -ErrorAction Stop }
        catch { $skipped++ }
    }
    if (-not $samples.Count) { throw 'no valid counter samples' }

    $proc.Refresh()
    $cpuSeconds = $proc.TotalProcessorTime.TotalSeconds - $cpuBefore
    $privateMB = $proc.PrivateMemorySize64 / 1MB
    $workingMB = $proc.WorkingSet64 / 1MB

    # Per thread instance: the pid it belongs to, and the sum of its context switches over all samples.
    $switches = @{}
    foreach ($s in $samples) {
        $mine = @{}
        foreach ($c in $s.CounterSamples) {
            if ($c.Path -like '*id process') { if ([int]$c.CookedValue -eq $daemonPid) { $mine[$c.InstanceName] = $true } }
        }
        foreach ($c in $s.CounterSamples) {
            if ($c.Path -like '*context switches/sec' -and $mine.ContainsKey($c.InstanceName)) {
                $switches[$c.InstanceName] = [double]$switches[$c.InstanceName] + $c.CookedValue
            }
        }
    }
    $perThread = $switches.GetEnumerator() | ForEach-Object {
        [pscustomobject]@{ Thread = $_.Key; 'Avg cs/s' = [math]::Round($_.Value / $samples.Count, 3); Total = [math]::Round($_.Value) }
    } | Sort-Object Total -Descending
    $totalPerSec = ($switches.Values | Measure-Object -Sum).Sum / $samples.Count

    '--- threads with context switches (all threads of the daemon are sampled)'
    $active = @($perThread | Where-Object { $_.Total -gt 0 })
    if ($active.Count) { $active | Format-Table -AutoSize | Out-String | Write-Host } else { 'none' }

    $cpuPercent = 100 * $cpuSeconds / $Seconds
    # Animated: one timer wakeup per frame, plus about 1.5 per frame while the Wooting SDK blocks on its 16 ms USB
    # write (measured on a 60HE+): between 0.8x and 3x of the fps. Everything else: none.
    $maxMB = if ($animated) { $MaxAnimatedPrivateMB } else { $MaxPrivateMB }
    $wakeTarget = if ($animated) { '{0} to {1}/s' -f (0.8 * $Fps), (3 * $Fps) } else { '0' }
    $wakeOk = if ($animated) { $totalPerSec -ge 0.8 * $Fps -and $totalPerSec -le 3 * $Fps } else { $totalPerSec -eq 0 }
    $cpuOk = if ($animated) { $cpuPercent -le $MaxAnimatedCpuPercent } else { $true }

    '--- result' + $(if ($Effect) { " ($Effect, $Fps fps$(if ($Tap) { ', after a key press' }))" })
    'Threads sampled   : {0}' -f $switches.Count
    'Private bytes     : {0:N2} MB (target <= {1} MB)' -f $privateMB, $maxMB
    'Working set       : {0:N2} MB' -f $workingMB
    'CPU time          : {0:N3} s over {1} s ({2:N3} % of one core{3})' -f $cpuSeconds, $Seconds, $cpuPercent, $(if ($animated) { ", target <= $MaxAnimatedCpuPercent %" })
    'Context switches  : {0:N3} /s total, {1} in {2} samples ({3} skipped) (target {4})' -f $totalPerSec, [math]::Round(($switches.Values | Measure-Object -Sum).Sum), $samples.Count, $skipped, $wakeTarget
    if ($privateMB -le $maxMB -and $wakeOk -and $cpuOk) { 'PASS' } else { 'MISS' }
}
finally {
    if ($Effect) { & $Smoke clean | Out-Host }
    if ($started) {
        # WM_ENDSESSION, so the board returns to its own lighting; a kill leaves the last frame on it.
        # It throws when the daemon has no window: the fallback below must still run.
        try { & (Join-Path $PSScriptRoot 'send-session-event.ps1') -ProcessId $started.Id -Event endsession | Out-Null } catch { Write-Warning $_ }
        if (-not $started.WaitForExit(10000)) { Stop-Process -Id $started.Id -Force -ErrorAction SilentlyContinue }
    }
}
