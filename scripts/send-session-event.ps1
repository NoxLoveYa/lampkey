<#
.SYNOPSIS
  Sends a session message to a running Lampkey daemon's system-events window, as Windows would.

.DESCRIPTION
  For checks that cannot lock the real session: `lock` and `unlock` are WM_WTSSESSION_CHANGE (the daemon then pauses and
  resumes its animation; the key window has a notification registration of its own and is not sent these),
  `endsession` is WM_QUERYENDSESSION followed by WM_ENDSESSION with wParam TRUE (the daemon
  releases or keeps the boards by its on_exit setting and exits). Display on/off cannot be sent from another process
  (the message carries a pointer); the unit tests inject those.
  Only for a daemon you started yourself: pass its pid. A daemon with LAMPKEY_INSTANCE has the class name
  `led-setter-system-events-<label>`, so the window is found by the class prefix and the pid.

.EXAMPLE
  powershell -NoProfile -File scripts\send-session-event.ps1 -ProcessId 1234 -Event lock
#>
param(
    [Parameter(Mandatory)][int]$ProcessId,
    [Parameter(Mandatory)][ValidateSet('lock', 'unlock', 'endsession')][string]$Event
)

$ErrorActionPreference = 'Stop'
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class SessionMsg {
  delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc p, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  public static IntPtr Find(uint pid) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => {
      uint p; GetWindowThreadProcessId(h, out p);
      var s = new StringBuilder(256); GetClassName(h, s, 256);
      if (p == pid && s.ToString().StartsWith("led-setter-system-events")) found = h;
      return true;
    }, IntPtr.Zero);
    return found;
  }
  public static void Send(IntPtr h, uint msg, long w) { SendMessage(h, msg, (IntPtr)w, IntPtr.Zero); }
}
'@

$hwnd = [SessionMsg]::Find([uint32]$ProcessId)
if ($hwnd -eq [IntPtr]::Zero) { throw "no system-events window in pid $ProcessId" }
$WM_QUERYENDSESSION = 0x11; $WM_ENDSESSION = 0x16; $WM_WTSSESSION_CHANGE = 0x2B1
switch ($Event) {
    'lock' { [SessionMsg]::Send($hwnd, $WM_WTSSESSION_CHANGE, 7) }
    'unlock' { [SessionMsg]::Send($hwnd, $WM_WTSSESSION_CHANGE, 8) }
    'endsession' {
        [SessionMsg]::Send($hwnd, $WM_QUERYENDSESSION, 0)
        [SessionMsg]::Send($hwnd, $WM_ENDSESSION, 1)
    }
}
"sent $Event to pid $ProcessId"
