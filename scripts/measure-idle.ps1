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
    [switch]$Fresh
)

$ErrorActionPreference = 'Stop'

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
    # Let start-up work settle before sampling.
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

    '--- result'
    'Threads sampled   : {0}' -f $switches.Count
    'Private bytes     : {0:N2} MB (target <= {1} MB)' -f $privateMB, $MaxPrivateMB
    'Working set       : {0:N2} MB' -f $workingMB
    'CPU time          : {0:N3} s over {1} s ({2:N3} % of one core)' -f $cpuSeconds, $Seconds, (100 * $cpuSeconds / $Seconds)
    'Context switches  : {0:N3} /s total, {1} in {2} samples ({3} skipped) (target 0)' -f $totalPerSec, [math]::Round(($switches.Values | Measure-Object -Sum).Sum), $samples.Count, $skipped
    if ($privateMB -le $MaxPrivateMB -and $totalPerSec -eq 0) { 'PASS' } else { 'MISS' }
}
finally {
    if ($started) { Stop-Process -Id $started.Id -Force -ErrorAction SilentlyContinue }
}
