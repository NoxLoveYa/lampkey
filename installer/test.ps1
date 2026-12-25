<#
.SYNOPSIS
Installs, updates and removes Lampkey for real, with the window and without, around a running Lampkey.

It needs a signed-in desktop session. In a session of ssh, of a service or of a build queue no window is ever shown,
and it stops at the start. With machine-queue: mq remote -Machine <pc> -Interactive -- <this script>.

The windows open on a desktop of their own, never on yours, and get their keys as messages. Never run it on a PC
where Lampkey is in use: it is meant for a test machine.

The first part uses a test copy of app.iss: other names, AppId, folders, mutex and window classes, and Lampkey
started with LAMPKEY_INSTANCE, so nothing of a real Lampkey is touched. The second part updates the released
1.1.0 under the real names. It runs only where the app is not installed, not running and has no data, under its name
or under led-setter, the old name.

.EXAMPLE
.\installer\test.ps1 -Shots target\shots
#>
param(
    # Pictures of the real windows go there.
    [string]$Shots,
    [string]$Iscc
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 3
if (-not [Environment]::UserInteractive) {
    throw 'test.ps1 needs a signed-in desktop session. This one shows no window, as in ssh, a service or a build queue.'
}
Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @'
using System;
using System.Diagnostics;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public static class Desk {
    delegate bool Each(IntPtr window, IntPtr data);
    [StructLayout(LayoutKind.Sequential)] struct Rect { public int L, T, R, B; }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct Startup {
        public int cb; public string reserved, desktop, title; public int x, y, w, h, cx, cy, fill, flags;
        public short show, reserved2; public IntPtr p, i, o, e;
    }
    [StructLayout(LayoutKind.Sequential)] struct Info { public IntPtr process, thread; public int pid, tid; }
    [DllImport("user32", CharSet = CharSet.Unicode)] static extern IntPtr CreateDesktopW(string name, IntPtr device, IntPtr mode, int flags, uint access, IntPtr security);
    [DllImport("user32")] static extern bool CloseDesktop(IntPtr desk);
    [DllImport("user32")] static extern bool SetThreadDesktop(IntPtr desk);
    [DllImport("user32")] static extern bool SetProcessDPIAware();
    [DllImport("user32")] static extern bool EnumDesktopWindows(IntPtr desk, Each each, IntPtr data);
    [DllImport("user32")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr window, StringBuilder name, int length);
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr window, out int pid);
    [DllImport("user32")] static extern bool PostMessageW(IntPtr window, uint message, IntPtr w, IntPtr l);
    [DllImport("user32")] static extern bool GetWindowRect(IntPtr window, out Rect rect);
    [DllImport("user32")] static extern bool PrintWindow(IntPtr window, IntPtr dc, uint flags);
    [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)] static extern bool CreateProcessW(string app, StringBuilder line, IntPtr pa, IntPtr ta, bool inherit, uint flags, IntPtr env, string folder, ref Startup startup, out Info info);
    [DllImport("kernel32")] static extern bool CloseHandle(IntPtr handle);
    [DllImport("kernel32")] static extern uint WaitForSingleObject(IntPtr handle, uint ms);
    [DllImport("kernel32")] static extern bool GetExitCodeProcess(IntPtr handle, out int code);
    [DllImport("kernel32")] static extern bool TerminateProcess(IntPtr handle, int code);

    static readonly string Name = "lampkey-setup-test-" + Process.GetCurrentProcess().Id;
    static IntPtr desk;

    public static void Open() {
        SetProcessDPIAware();
        desk = CreateDesktopW(Name, IntPtr.Zero, IntPtr.Zero, 0, 0x10000000, IntPtr.Zero);
        if (desk == IntPtr.Zero) throw new Exception("no desktop");
    }
    public static void Close() { CloseDesktop(desk); }

    // The handle of the process: Ended needs it.
    public static IntPtr Start(string line) {
        var startup = new Startup { desktop = Name };
        startup.cb = Marshal.SizeOf(startup);
        Info info;
        if (!CreateProcessW(null, new StringBuilder(line), IntPtr.Zero, IntPtr.Zero, false, 0, IntPtr.Zero, null, ref startup, out info))
            throw new Exception(line + " did not start: " + Marshal.GetLastWin32Error());
        CloseHandle(info.thread);
        return info.process;
    }
    // The exit code, or null while it runs.
    public static int? Ended(IntPtr process) {
        if (WaitForSingleObject(process, 0) != 0) return null;
        int code; GetExitCodeProcess(process, out code);
        return code;
    }

    public static void Kill(IntPtr process) {
        TerminateProcess(process, 1);
        WaitForSingleObject(process, 5000);
    }

    // Windows are only reachable from a thread on their desktop.
    static T On<T>(Func<T> work) {
        T result = default(T); Exception failed = null;
        var thread = new Thread(() => {
            try { if (!SetThreadDesktop(desk)) throw new Exception("no access to the desktop"); result = work(); }
            catch (Exception e) { failed = e; }
        });
        thread.Start(); thread.Join();
        if (failed != null) throw failed;
        return result;
    }
    static string Class(IntPtr window) {
        var name = new StringBuilder(256);
        GetClassNameW(window, name, 256);
        return name.ToString();
    }
    // Of Lampkey itself, not of its setup.
    static bool OfApp(IntPtr window) {
        int pid; GetWindowThreadProcessId(window, out pid);
        try {
            var name = Process.GetProcessById(pid).ProcessName;
            return name == "lampkey" || name == "led-setter"; // or the old name
        }
        catch (ArgumentException) { return false; }
    }
    static IntPtr Find(Func<IntPtr, bool> wanted) {
        var found = IntPtr.Zero;
        EnumDesktopWindows(desk, (w, d) => {
            if (!wanted(w)) return true;
            found = w;
            return false;
        }, IntPtr.Zero);
        return found;
    }
    static IntPtr Window(bool app) {
        return Find(w => {
            Rect r; GetWindowRect(w, out r);
            return IsWindowVisible(w) && r.R - r.L >= 300 && OfApp(w) == app;
        });
    }
    public static bool HasWindow(bool app) { return On(() => Window(app) != IntPtr.Zero); }
    // Every window there, for the message when one does not come.
    public static string List() {
        return On(() => {
            var all = new StringBuilder();
            EnumDesktopWindows(desk, (w, d) => {
                Rect r; GetWindowRect(w, out r); int pid; GetWindowThreadProcessId(w, out pid);
                all.AppendFormat("{0} pid {1} {2}x{3} visible {4}\n", Class(w), pid, r.R - r.L, r.B - r.T, IsWindowVisible(w));
                return true;
            }, IntPtr.Zero);
            return all.ToString();
        });
    }
    public static bool HasClass(string name) { return On(() => Find(w => Class(w) == name) != IntPtr.Zero); }
    // A message box: an error of the app, say.
    public static bool HasDialog() { return On(() => Find(w => IsWindowVisible(w) && Class(w) == "#32770") != IntPtr.Zero); }
    // What Windows tells a program when the session ends.
    public static void EndSession(string name) {
        On(() => { PostMessageW(Find(w => Class(w) == name), 0x16, (IntPtr)1, (IntPtr)1); return 0; });
    }
    public static void Press(int key, int scan) {
        On(() => {
            var w = Window(false);
            PostMessageW(w, 0x100, (IntPtr)key, (IntPtr)(1 | scan << 16));
            PostMessageW(w, 0x101, (IntPtr)key, (IntPtr)(1 | scan << 16 | 3 << 30));
            return 0;
        });
    }
    public static void Picture(string file, bool app) {
        On(() => {
            var w = Window(app); Rect r;
            if (!GetWindowRect(w, out r)) return 0;
            using (var bitmap = new Bitmap(r.R - r.L, r.B - r.T))
            using (var g = Graphics.FromImage(bitmap)) {
                var dc = g.GetHdc();
                PrintWindow(w, dc, 2);
                g.ReleaseHdc(dc);
                bitmap.Save(file);
            }
            return 0;
        });
    }
}
'@

$repo = Split-Path $PSScriptRoot
# The long path, not what TEMP may say: Windows writes it like that into a shortcut.
$root = "$env:LOCALAPPDATA\Temp\lampkey-setup-test-$PID"
$temp = "$root\temp"
$label = "setup$PID"
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$approved = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
$uninstallKeys = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
$themes = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
$programs = [Environment]::GetFolderPath('Programs')
$oldName = 'led-setter' # the old name, of 1.0.0 and 1.1.0
$oldExe = "$oldName.exe"
$appNames = 'lampkey', $oldName # of its processes
$files = 'lampkey.exe', 'LICENSE-APACHE', 'LICENSE-HankenGrotesk-OFL.txt', 'LICENSE-MIT', 'THIRD-PARTY.txt',
    'unins000.dat', 'unins000.exe', 'uninstall.exe'

function Assert([bool]$Ok, [string]$What) {
    if (-not $Ok) { throw "Not so: $What" }
    Write-Host "  ok  $What"
}
function Wait-For([string]$What, [scriptblock]$Until, [int]$Seconds = 60) {
    $end = [DateTime]::Now.AddSeconds($Seconds)
    while (-not (& $Until)) {
        if ([DateTime]::Now -gt $end) { throw "Waited $Seconds s: $What" }
        Start-Sleep -Milliseconds 50
    }
}
# Until it has its effect: a window that has just opened may not listen yet.
function Press([ValidateSet('Enter', 'Esc')][string]$Key, [string]$What, [scriptblock]$Effect) {
    $script:again = [DateTime]::MinValue
    Wait-For $What {
        if (& $Effect) { return $true }
        if ([DateTime]::Now -gt $script:again) {
            if ($Key -eq 'Enter') { [Desk]::Press(0x0D, 0x1C) } else { [Desk]::Press(0x1B, 0x01) }
            $script:again = [DateTime]::Now.AddSeconds(1)
        }
        $false
    }
}
function Picture([string]$Name, [switch]$OfApp) {
    if (-not $Shots) { return }
    Start-Sleep -Milliseconds 700 # Until it is drawn.
    [Desk]::Picture("$Shots\$Name.png", [bool]$OfApp)
}
function Set-Theme([bool]$Dark) { Set-ItemProperty $themes AppsUseLightTheme ([int](-not $Dark)) -Type DWord }
function Open([string]$Line) {
    $process = [Desk]::Start($Line)
    Wait-For 'the window opens' { [Desk]::HasWindow($false) }
    $process
}
# And until its process has ended: a second one would only bring it to the front.
function Close-Window {
    Press Esc 'the window closes' { -not [Desk]::HasWindow($false) }
    Wait-For 'its process ends' { -not (Get-Running | Where-Object ProcessName -notin $appNames) }
}
function Test-Working { [bool](Get-ChildItem $temp -Directory | Where-Object Name -match '^[0-9a-f]{32}$' | Where-Object { Test-Path "$($_.FullName)\said" }) }
function Wait-Work { Wait-For 'the work ends' { -not (Test-Working) } 120 }
# Enter on the first page, and until the work has ended.
function Start-Work([string]$During) {
    Press Enter 'the work begins' { Test-Working }
    if ($During -and $Shots) { Start-Sleep -Milliseconds 1500; [Desk]::Picture("$Shots\$During.png", $false) }
    Wait-Work
}
# -Said: the file for what it writes about why it failed.
function Invoke-Silent([string]$Line, [string]$Said) {
    if ($Said) { $Line = "cmd /s /c `"$Line 2> `"$Said`"`"" }
    $process = [Desk]::Start($Line)
    Wait-For "$Line ends" { $null -ne [Desk]::Ended($process) } 180
    [Desk]::Ended($process)
}
# What runs from the folders of this test, and from the folder of Lampkey once the second part installs there.
$ours = [Collections.Generic.List[string]]@("$root\")
function Get-Running {
    Get-Process | Where-Object {
        $path = $_.Path
        $path -and @($ours | Where-Object { $path.StartsWith($_, 'OrdinalIgnoreCase') }).Count
    }
}
# The daemon among them: its command line, too.
function Get-Daemon([string]$Exe) {
    Get-CimInstance Win32_Process -Filter "Name = '$(Split-Path $Exe -Leaf)'" |
        Where-Object { $_.ExecutablePath -eq $Exe -and $_.CommandLine -match '--tray\s*$' }
}
function Test-Nothing { -not (Get-Running | Where-Object ProcessName -in $appNames) }
# The folder of the app of the first part holds what an installation puts there, and nothing else.
function Test-Files { ((Get-ChildItem $app -Name | Sort-Object) -join ' ') -eq (($files | Sort-Object) -join ' ') }
function Get-Autostart([string]$Name) {
    $item = Get-ItemProperty $run
    if ($item.PSObject.Properties[$Name]) { $item.$Name }
}
function Get-Approved([string]$Name) {
    $item = Get-ItemProperty $approved -ErrorAction SilentlyContinue
    if ($item -and $item.PSObject.Properties[$Name]) { $item.$Name[0] }
}
# The AppUserModelID of a shortcut, or ''.
function Get-ShortcutId([string]$Link) {
    $folder = (New-Object -ComObject Shell.Application).NameSpace((Split-Path $Link))
    [string]$folder.ParseName((Split-Path $Link -Leaf)).ExtendedProperty('System.AppUserModel.ID')
}
function Set-Autostart([string]$Name, [string]$Exe) { Set-ItemProperty $run $Name "`"$Exe`" --tray" }
function Remove-Autostart([string]$Name) {
    foreach ($key in $run, $approved) { Remove-ItemProperty $key $Name -ErrorAction SilentlyContinue }
}

if ($Shots) {
    New-Item -ItemType Directory -Force $Shots | Out-Null
    $Shots = (Resolve-Path $Shots).Path
}
New-Item -ItemType Directory $root, $temp, "$root\downloads", "$root\portable", "$root\real", "$root\old" | Out-Null
$name = 'Lampkey setup test'
$id = 'Lampkey.setup.test'
$app = "$root\app"
$data = "$root\roaming\lampkey"
$local = "$root\local\lampkey"
$entry = "$uninstallKeys\${id}_is1"
$startMenu = "$programs\$name.lnk"
$mutex = "Local\led-setter-$label"
$daemonClass = "led-setter-system-events-$label"
$appClass = "led-setter-gui-end-session-$label"
if (Test-Path $entry) { throw "$name is installed already: remove it first." }

# The real app: the second part runs only where there is no trace of it, under either name.
$realId = '{E49F58C8-9759-4AE8-81D6-D6BA733A6670}'
$realEntry = "$uninstallKeys\${realId}_is1"
$oldApp = "$env:LOCALAPPDATA\Programs\$oldName"
$newApp = "$env:LOCALAPPDATA\Programs\Lampkey"
$oldData = "$env:APPDATA\$oldName", "$env:LOCALAPPDATA\$oldName"
$newData = "$env:APPDATA\lampkey", "$env:LOCALAPPDATA\lampkey"
$oldLink = "$programs\$oldName.lnk"
$newLink = "$programs\Lampkey.lnk"
$realTraces = @($realEntry, $oldApp, $newApp, $oldLink, $newLink) + $oldData + $newData
$inUse = @($realTraces | Where-Object { Test-Path $_ })
$inUse += @(Get-Process $appNames -ErrorAction SilentlyContinue | ForEach-Object { "a running $($_.ProcessName)" })
$inUse += @($oldName, 'Lampkey' | Where-Object { Get-Autostart $_ } | ForEach-Object { "the Run value $_" })

$before = $env:TEMP, $env:TMP, $env:LAMPKEY_INSTANCE, $env:LAMPKEY_SDK_DIR
$light = (Get-ItemProperty $themes).PSObject.Properties['AppsUseLightTheme']
if ($light) { $light = $light.Value }
$held = $null
$holder = $null
$real = $false
try {
    # ---- The builds ----
    cargo build --release --locked -p lampkey --manifest-path "$repo\Cargo.toml"
    if ($LASTEXITCODE) { throw 'Lampkey did not build' }
    $built = & "$repo\scripts\installer.ps1" -OutDir "$root\real" -Iscc $Iscc
    Assert ((Split-Path $built.Setup -Leaf) -eq "lampkey-$($built.Version)-windows-x64-setup.exe" -and
        (Test-Path $built.Setup)) "scripts\installer.ps1 makes $(Split-Path $built.Setup -Leaf), $((Get-Item $built.Setup).Length) bytes"
    $stage = "$repo\target\setup-stage"

    $iss = [IO.File]::ReadAllText("$PSScriptRoot\app.iss")
    $test = @{
        AppName = $name; AppId = $id; AppDir = $app; DataDir = $data; LocalDataDir = $local
        DaemonMutex = $mutex; DaemonWindow = $daemonClass; GuiWindow = $appClass
        OldName = "$name old"; OldDataDir = "$data-old"; OldLocalDataDir = "$local-old"
    }
    foreach ($define in $test.GetEnumerator()) {
        $pattern = "(?m)^#define $($define.Key) `".*?`""
        if ($iss -notmatch $pattern) { throw "app.iss has no $($define.Key)" }
        $iss = [regex]::Replace($iss, $pattern, "#define $($define.Key) `"$($define.Value)`"".Replace('$', '$$'))
    }
    [IO.File]::WriteAllText("$root\app.iss", $iss, [Text.UTF8Encoding]::new($true))
    foreach ($version in '1.0.0', '1.1.0') {
        & "$PSScriptRoot\build.ps1" -App "$root\app.iss" -Stage $stage -Version $version -Out "$root\downloads" -Iscc $Iscc
    }
    $old, $new = '1.0.0', '1.1.0' | ForEach-Object { "`"$root\downloads\lampkey-setup-test-Setup-$_.exe`"" }
    $installed = "$app\lampkey.exe"
    $portable = "$root\portable\lampkey.exe"
    Copy-Item "$stage\lampkey.exe" $portable
    function Get-Version { (Get-ItemProperty $entry).DisplayVersion }
    function Install([string]$Setup, [string]$Arguments) {
        $ended = Invoke-Silent "$Setup /SILENT $Arguments"
        Assert ($ended -eq 0) "installed $Arguments, exit $ended"
    }
    function Uninstall([string]$Arguments, [int]$Code = 0) {
        $ended = Invoke-Silent "$new /REMOVE /SILENT $Arguments"
        Assert ($ended -eq $Code -and -not (Test-Path $app) -and -not (Test-Path $entry)) "removed $Arguments, exit $ended"
    }
    function Start-Daemon([string]$Exe) {
        $process = [Desk]::Start("`"$Exe`" --tray")
        Wait-For "$Exe runs" { [Desk]::HasClass($daemonClass) }
        $process
    }
    function Stop-Daemon {
        [Desk]::EndSession($daemonClass)
        Wait-For 'Lampkey has quit' { Test-Nothing }
    }

    [Desk]::Open()
    $env:TEMP = $env:TMP = $temp
    $env:LAMPKEY_INSTANCE = $label
    $env:LAMPKEY_SDK_DIR = "$root\sdk"
    Set-Theme $true

    Write-Host '/DIR=, which the old installer took'
    $ended = Invoke-Silent "$new /SILENT /DIR=`"$root\elsewhere`"" -Said "$root\dir.txt"
    Assert ($ended -eq 2 -and (Get-Content "$root\dir.txt" -Raw) -match 'no longer taken' -and
        -not (Test-Path $entry) -and -not (Test-Path "$root\elsewhere")) "refused with a sentence, exit $ended"

    Write-Host 'A first installation, nothing running'
    Install $old
    Assert (Test-Files) "installed: $(Get-ChildItem $app -Name)"
    Assert ((Test-Nothing) -and -not (Get-Autostart $name)) 'nothing is started, and it does not start with Windows'
    Assert ((Test-Path $startMenu) -and (Get-ItemProperty $entry).UninstallString -eq "`"$app\uninstall.exe`" /REMOVE") `
        'it is in the Start menu, and Windows removes it with the window'
    # An AppId without braces, as here, is the AppUserModelID: the real one below, with braces, has none.
    Assert ((Get-ShortcutId $startMenu) -ceq $id) 'its shortcut has the AppId as its AppUserModelID'

    Write-Host 'Update while a portable copy runs, with the window'
    $daemon = Start-Daemon $portable
    $window = Open $new
    Picture 'test-update-portable-open'
    Start-Work
    Assert ((Get-Version) -eq '1.1.0') 'it is updated'
    Wait-For 'the portable copy ends' { $null -ne [Desk]::Ended($daemon) }
    Assert ([Desk]::Ended($daemon) -eq 0) 'the portable copy quit by itself'
    Assert ([bool](Select-String -Path "$env:LOCALAPPDATA\lampkey-$label\logs\daemon.log" -Pattern 'daemon quit')) `
        'the way Windows ends a session: its log says it quit'
    Wait-For 'Lampkey runs again' { (Get-Daemon $installed) -and [Desk]::HasClass($daemonClass) }
    Assert $true 'the installed one is started, with --tray'
    Picture 'test-update-done'

    Write-Host '"Start Lampkey" right after that'
    Press Enter 'the window closes' { $null -ne [Desk]::Ended($window) }
    Wait-For 'the window of Lampkey opens' { [Desk]::HasWindow($true) }
    Start-Sleep -Seconds 2
    Assert (-not [Desk]::HasDialog() -and @(Get-Daemon $installed).Count -eq 1) 'its window opens, without an error'
    Picture 'test-app-after-update' -OfApp

    Write-Host 'Update without the window while it runs with its window'
    $pids = @(Get-Running | ForEach-Object Id)
    Install $new
    Wait-For 'Lampkey runs again' { (Get-Daemon $installed) -and [Desk]::HasClass($daemonClass) }
    Assert (-not (Get-Running | Where-Object Id -in $pids) -and -not [Desk]::HasWindow($true)) `
        'both closed, and only the tray one came back'

    Write-Host 'A failed update brings back what ran'
    $held = [IO.File]::Open("$app\THIRD-PARTY.txt", 'Open', 'Read', 'Read')
    $first = (Get-Daemon $installed).ProcessId
    Assert ((Invoke-Silent "$new /SILENT") -eq 1) 'another program holds a file: exit 1'
    Wait-For 'Lampkey runs again' { (Get-Daemon $installed) -and (Get-Daemon $installed).ProcessId -ne $first }
    Assert $true 'the installed one runs again'
    Wait-For 'its window is there' { [Desk]::HasClass($daemonClass) }
    Stop-Daemon
    $null = Start-Daemon $portable
    Assert ((Invoke-Silent "$new /SILENT") -eq 1) 'again, with the portable copy running'
    Wait-For 'the portable copy runs again' { (Get-Daemon $portable) -and [Desk]::HasClass($daemonClass) }
    Assert (-not (Get-Daemon $installed)) 'the portable copy runs again, not the installed one'
    Stop-Daemon
    $held.Close()

    Write-Host 'A failed removal brings back what ran'
    $null = Start-Daemon $installed
    $held = [IO.File]::Open("$app\THIRD-PARTY.txt", 'Open', 'Read', 'Read')
    # The setup, the installed uninstall.exe, which by the second time is the copy it left of itself (without /REMOVE:
    # it knows what it is), and the uninstaller of Inno Setup. That one ends before its work does.
    $removals = [ordered]@{
        'the setup' = "$new /REMOVE /SILENT"
        'uninstall.exe' = "`"$app\uninstall.exe`" /REMOVE /SILENT"
        'the uninstall.exe it left' = "`"$app\uninstall.exe`" /SILENT"
        'unins000.exe' = "`"$app\unins000.exe`" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART"
    }
    foreach ($removal in $removals.GetEnumerator()) {
        $first = (Get-Daemon $installed).ProcessId
        $ended = Invoke-Silent $removal.Value
        if ($removal.Key -ne 'unins000.exe') { Assert ($ended -eq 1) "$($removal.Key) meets a held file: exit $ended" }
        Wait-For 'Lampkey runs again' {
            $now = Get-Daemon $installed
            $now -and $now.ProcessId -ne $first -and [Desk]::HasClass($daemonClass)
        }
        Assert ((Test-Path $entry) -and (Test-Files)) "$($removal.Key): the app is still there, and runs again"
    }
    Wait-For 'the uninstaller has ended' { -not (Get-Running | Where-Object ProcessName -notin $appNames) }
    Stop-Daemon
    $held.Close()

    Write-Host 'Lampkey started while it is updated'
    $null = Start-Daemon $installed
    $held = [IO.File]::Open("$app\THIRD-PARTY.txt", 'Open', 'Read', 'Read')
    $update = [Desk]::Start("$new /SILENT /LOG=`"$root\during.txt`"")
    # Setup has the mutex by this line, and waits 5 s for a held file.
    Wait-For 'setup waits for the file' {
        (Get-Content "$root\during.txt" -Raw -ErrorAction SilentlyContinue) -match 'Waiting for a file'
    }
    $started = [Desk]::Start("`"$installed`" --tray")
    Wait-For 'the one started now ends' { $null -ne [Desk]::Ended($started) } 5
    Assert ([Desk]::Ended($started) -eq 0 -and $null -eq [Desk]::Ended($update)) 'it ends by itself, while setup works'
    $held.Close()
    Wait-For 'setup ends' { $null -ne [Desk]::Ended($update) } 180
    Assert ([Desk]::Ended($update) -eq 0) 'the update goes on, exit 0'
    Wait-For 'Lampkey runs again' { (Get-Daemon $installed) -and [Desk]::HasClass($daemonClass) }
    Stop-Daemon

    Write-Host 'A Lampkey that does not quit'
    Install $old
    New-Item -ItemType Directory -Force $data, $local | Out-Null
    Set-Content "$data\settings.json" 'mine'
    Set-Content "$local\lampkey.log" 'mine'
    # Its mutex without its window: nothing to ask.
    $holder = [Threading.Mutex]::new($false, $mutex)
    Assert ((Invoke-Silent "$new /SILENT" -Said "$root\said.txt") -eq 1) 'an update stops, exit 1'
    Assert ((Get-Version) -eq '1.0.0' -and (Get-Content "$root\said.txt" -Raw) -match 'still running') `
        'before anything is changed, and says why'
    $window = Open $new
    Picture 'test-update-open'
    Start-Work 'test-waiting'
    Assert ((Get-Version) -eq '1.0.0') 'nothing was changed with the window either'
    Picture 'test-failed'
    Close-Window
    Assert ((Invoke-Silent "$new /REMOVE /SILENT /DELETEDATA") -eq 1) 'a removal stops, exit 1'
    Assert ((Invoke-Silent "`"$app\uninstall.exe`" /REMOVE /SILENT") -eq 1) 'so does the installed uninstall.exe, exit 1'
    Assert ((Test-Path $installed) -and (Test-Path "$app\uninstall.exe") -and (Test-Path $entry) -and
        (Test-Path "$data\settings.json") -and (Test-Path "$local\lampkey.log")) 'the app and its data are still there'
    # The mutex is taken, as while setup works.
    $logs = "$env:LOCALAPPDATA\lampkey-$label"
    Remove-Item $logs -Recurse -Force -ErrorAction SilentlyContinue
    $started = [Desk]::Start("`"$portable`" --tray")
    Wait-For 'the one started now ends' { $null -ne [Desk]::Ended($started) } 10
    Assert ([Desk]::Ended($started) -eq 0 -and -not (Test-Path $logs)) 'a Lampkey started beside it makes no data folder'
    # Killed while it waits, as by the time limit of a deployment.
    $removal = [Desk]::Start("`"$app\uninstall.exe`" /REMOVE /SILENT")
    Wait-For 'its work begins' { Test-Working }
    [Desk]::Kill($removal)
    Wait-For 'what it started ends' { -not (Get-Running) }
    Assert ((Test-Path "$app\uninstall.exe") -and (Test-Path $entry) -and (Test-Files)) `
        'killed, it leaves uninstall.exe where it was, and nothing more'
    $holder.Dispose()
    $holder = $null

    Write-Host 'A silent removal killed after the app has quit, which then fails'
    $daemon = Start-Daemon $installed
    $held = [IO.File]::Open("$app\THIRD-PARTY.txt", 'Open', 'Read', 'Read')
    $removal = [Desk]::Start("`"$app\uninstall.exe`" /REMOVE /SILENT")
    # The uninstaller then waits 5 s for the held file, and gives up.
    Wait-For 'Lampkey quits' { $null -ne [Desk]::Ended($daemon) }
    Assert ($null -eq [Desk]::Ended($removal)) 'the window of the removal still waits'
    [Desk]::Kill($removal)
    Wait-For 'Lampkey runs again' { (Get-Daemon $installed) -and [Desk]::HasClass($daemonClass) }
    Wait-For 'the uninstaller has ended' { -not (Get-Running | Where-Object ProcessName -notin $appNames) }
    Assert (@(Get-Daemon $installed).Count -eq 1) 'the uninstaller started it again, once'
    Assert ((Test-Path $entry) -and (Test-Files)) 'and the app is still there, with nothing more in its folder'
    Stop-Daemon
    $held.Close()

    # What the killed ones left in the temporary folder, and somebody's file in the folder of the app, under the name the
    # copy of uninstall.exe once had.
    Remove-Item "$temp\*" -Recurse -Force
    Set-Content "$root\theirs.txt" 'theirs'
    New-Item -ItemType HardLink "$app\uninstall.exe.new" -Target "$root\theirs.txt" | Out-Null
    $ended = Invoke-Silent "`"$app\uninstall.exe`" /SILENT"
    Assert ($ended -eq 0 -and -not (Test-Path $installed) -and -not (Test-Path $entry)) "which then removes it all, exit $ended"
    Assert (((Get-ChildItem $app -Name) -join ' ') -eq 'uninstall.exe.new' -and
        (Get-Content "$root\theirs.txt") -eq 'theirs' -and (Get-Content "$app\uninstall.exe.new") -eq 'theirs') `
        'but a file it did not make stays, and so does what it is a link to'
    Remove-Item $app -Recurse

    Write-Host 'Start with Windows'
    Install $new '/TASKS=autostart'
    Assert ((Get-Autostart $name) -eq "`"$installed`" --tray" -and (Get-Approved $name) -eq 2) 'the switch writes it'
    Set-ItemProperty $approved $name ([byte[]](3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8)) -Type Binary
    $window = Open $new
    Picture 'test-switch-off-in-task-manager'
    Start-Work
    Close-Window
    Assert ((Get-Autostart $name) -and (Get-Approved $name) -eq 3) `
        'turned off in Task Manager: the switch is off, and it stays as it is'
    Remove-Autostart $name # The app's own setting turned it off.
    Install $new
    Assert (-not (Get-Autostart $name)) 'an update without /TASKS does not bring it back'
    $window = Open $new
    Start-Work
    Close-Window
    Assert (-not (Get-Autostart $name)) 'nor does the window: its switch is off'
    Set-Autostart $name $installed # The app's own setting turned it on.
    Install $new
    Assert ([bool](Get-Autostart $name)) 'an update without /TASKS keeps it'
    $window = Open $new
    Picture 'test-switch-on'
    Start-Work
    Close-Window
    Assert ((Get-Autostart $name) -eq "`"$installed`" --tray") 'so does the window: its switch is on'
    Install $new '/TASKS='
    Assert (-not (Get-Autostart $name)) 'the switch off removes it'
    Set-Autostart $name $portable
    Install $new '/TASKS='
    $window = Open $new
    Start-Work
    Close-Window
    Assert ((Get-Autostart $name) -eq "`"$portable`" --tray") 'the entry of a portable copy stays'
    Uninstall
    Assert ((Get-Autostart $name) -eq "`"$portable`" --tray") 'also when the installed one is removed'
    Install $new '/TASKS=autostart'
    Assert ((Get-Autostart $name) -eq "`"$installed`" --tray") 'the switch turned on replaces it'
    Remove-Autostart $name
    Install $new '/TASKS='
    Set-Autostart $name $installed
    $null = Start-Daemon $installed

    Write-Host 'Remove while it runs'
    Uninstall
    Assert ((Test-Nothing) -and -not (Get-Autostart $name)) 'it is closed and not started again, its entry is gone'
    Assert (-not (Test-Path $startMenu)) 'and so is its shortcut'
    Assert ((Test-Path "$data\settings.json") -and (Test-Path "$local\lampkey.log")) 'both data folders stay'

    Write-Host 'The installed uninstall.exe, without the window'
    Install $new
    $null = Start-Daemon $installed
    $ended = Invoke-Silent "`"$app\uninstall.exe`" /REMOVE /SILENT"
    Assert ($ended -eq 0 -and -not (Test-Path $app) -and -not (Test-Path $entry) -and (Test-Nothing)) `
        "all is gone when it returns, exit $ended"
    Wait-For 'the exe it moved out goes too' { -not (Get-ChildItem $temp -Filter '*.exe') }

    Write-Host 'Somebody else''s file in the folder, held by their program'
    Install $new
    New-Item -ItemType Directory "$app\theirs" | Out-Null
    Set-Content "$app\theirs\held.txt" 'theirs'
    $held = [IO.File]::Open("$app\theirs\held.txt", 'Open', 'Read', 'None')
    Install $new
    $ended = Invoke-Silent "$new /REMOVE /SILENT"
    Assert ($ended -eq 0 -and -not (Test-Path $entry) -and -not (Test-Path $installed) -and
        (Test-Path "$app\theirs\held.txt")) "removed, and their file stays: exit $ended"
    $held.Close()
    Remove-Item $app -Recurse

    Write-Host 'The data'
    Install $new
    Uninstall '/DELETEDATA'
    Assert (-not (Test-Path $data) -and -not (Test-Path $local)) '/DELETEDATA deletes both folders'
    Install $new
    New-Item -ItemType Directory -Force "$data\deeper", $local, "$root\outside" | Out-Null
    Set-Content "$root\outside\keep.txt" 'not data'
    foreach ($link in "$data\link", "$data\deeper\link") {
        New-Item -ItemType Junction $link -Target "$root\outside" | Out-Null
    }
    Uninstall '/DELETEDATA'
    Assert (-not (Test-Path $data) -and (Test-Path "$root\outside\keep.txt")) `
        'a link in the data folder goes, what is behind it stays'
    # As when Windows redirects both folders to one directory, which has a folder of the old name too: that is not in use.
    Install $new
    Remove-Item "$root\local" -Recurse
    New-Item -ItemType Junction "$root\local" -Target "$root\roaming" | Out-Null
    New-Item -ItemType Directory -Force $data, "$data-old" | Out-Null
    Uninstall '/DELETEDATA'
    Assert (-not (Test-Path $data) -and (Test-Path "$data-old")) `
        'one directory for both: only the folder in use is deleted'
    [IO.Directory]::Delete("$root\local") # The junction alone.
    Remove-Item "$data-old"
    Install $new
    New-Item -ItemType Directory -Force $data, $local | Out-Null
    Set-Content "$data\settings.json" 'mine'
    Set-Content "$local\held.log" 'mine'
    $held = [IO.File]::Open("$local\held.log", 'Open', 'Read', 'None')
    Uninstall '/DELETEDATA' 4
    Assert (-not (Test-Path $data) -and (Test-Path "$local\held.log")) 'a held file in the second folder: exit 4'
    Install $new
    New-Item -ItemType Directory -Force $data | Out-Null
    Set-Content "$data\settings.json" 'mine'
    $null = [Desk]::Start("`"$app\uninstall.exe`" /REMOVE /DELETEDATA")
    Wait-For 'the window opens' { [Desk]::HasWindow($false) }
    Picture 'test-remove-delete'
    Start-Work
    Assert (-not (Test-Path $entry) -and -not (Test-Path $data) -and (Test-Path "$local\held.log")) `
        'with the window too, and it names what stays'
    Picture 'test-removed-left'
    Close-Window
    $held.Close()

    # ---- The released 1.1.0, under the real names ----
    Remove-Item Env:\LAMPKEY_INSTANCE, Env:\LAMPKEY_SDK_DIR
    if ($inUse) {
        Write-Warning "NOT TESTED, the update from 1.1.0: this PC has $($inUse -join ', ')."
    }
    else {
        Write-Host 'The released 1.1.0'
        $url = 'https://github.com/NoxLoveYa/led-setter/releases/download/v1.1.0/led-setter-1.1.0-windows-x64-setup.exe'
        $setup = "$root\old\$(Split-Path $url -Leaf)"
        [Net.ServicePointManager]::SecurityProtocol = 'Tls12'
        $ProgressPreference = 'SilentlyContinue'
        Invoke-WebRequest -UseBasicParsing -TimeoutSec 120 -OutFile $setup $url
        Assert ((Get-FileHash $setup).Hash -eq 'c29ca017727a3a071a5cac73cd8da7c80b3e42b27b41986dcabf1504c2584c4a') `
            'it is the file of the release'
        & "$PSScriptRoot\build.ps1" -Stage $stage -Version 1.2.0 -Out "$root\real" -Iscc $Iscc
        $new = "`"$root\real\lampkey-Setup-1.2.0.exe`""
        $former = "$oldApp\$oldExe"
        $installed = "$oldApp\lampkey.exe" # An update stays in the folder.
        $daemonClass = 'led-setter-system-events'
        $log = "$($oldData[1])\logs\daemon.log" # The data folders keep the old name.
        $real = $true
        $ours.Add("$oldApp\")
        $ours.Add("$newApp\")
        Set-Theme $false

        function Install-Released {
            $ended = Invoke-Silent "`"$setup`" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /TASKS=autostart"
            Assert ($ended -eq 0 -and (Test-Path "$oldApp\unins000.exe") -and (Get-Autostart $oldName)) '1.1.0 is installed'
        }
        function Set-Data([string[]]$Folders) {
            New-Item -ItemType Directory -Force $Folders | Out-Null
            $Folders | ForEach-Object { Set-Content "$_\mine.txt" 'mine' }
        }
        function Test-OldData { (Test-Path "$($oldData[0])\mine.txt") -and (Test-Path "$($oldData[1])\mine.txt") }
        function Test-NoOldData { -not (Test-Path $oldData[0]) -and -not (Test-Path $oldData[1]) }
        function Test-NoNewData { -not (Test-Path $newData[0]) -and -not (Test-Path $newData[1]) }
        # Every one of them, under either name.
        function Get-Entries {
            Get-ChildItem $uninstallKeys | Get-ItemProperty |
                Where-Object { $_.PSObject.Properties['DisplayName'] -and $_.DisplayName -match "^(Lampkey|$oldName)\b" } |
                ForEach-Object DisplayName
        }
        function Get-Links {
            (Get-ChildItem $programs -Recurse -Filter '*.lnk' | Where-Object Name -match "lampkey|$oldName" |
                ForEach-Object Name | Sort-Object) -join ' '
        }
        function Get-Values { (@($oldName, 'Lampkey') | Where-Object { Get-Autostart $_ }) -join ' ' }
        function Assert-Updated {
            $entries = @(Get-Entries)
            Assert (($entries -join ', ') -ceq 'Lampkey 1.2.0') "one entry in the list of apps: $entries"
            Assert ((Test-Path $installed) -and -not (Test-Path $former) -and -not (Test-Path $newApp)) `
                "lampkey.exe is in $oldApp, and $oldExe is gone"
            Assert ((Get-Values) -ceq 'Lampkey' -and (Get-Autostart 'Lampkey') -eq "`"$installed`" --tray") `
                "one autostart entry: $(Get-Values), $(Get-Autostart 'Lampkey')"
        }
        function Remove-Silently([string]$Arguments) {
            $ended = Invoke-Silent "$new /REMOVE /SILENT $Arguments"
            Assert ($ended -eq 0 -and -not (Test-Path $oldApp) -and -not (Test-Path $realEntry)) `
                "removed $Arguments, exit $ended"
        }

        Install-Released
        $null = Start-Daemon $former
        # The user's own data, in both folders: the daemon writes the first one only once something is changed.
        Set-Data $oldData

        Write-Host 'A failed update'
        # A folder where the last file goes: setup fails after it has copied the others.
        New-Item -ItemType Directory "$oldApp\uninstall.exe" | Out-Null
        $first = (Get-Daemon $former).ProcessId
        Assert ((Invoke-Silent "$new /SILENT") -eq 1) 'it fails, exit 1'
        Wait-For '1.1.0 runs again' {
            $now = Get-Daemon $former
            $now -and $now.ProcessId -ne $first -and [Desk]::HasClass($daemonClass)
        }
        Assert ((Test-Path $former) -and -not (Test-Path $installed)) "1.1.0 runs again, and no lampkey.exe stays"
        $entries = @(Get-Entries)
        Assert ($entries.Count -eq 1 -and $entries[0] -match "^$oldName .*1\.1\.0") "its entry in the list of apps: $entries"
        Assert ((Get-Links) -eq "$oldName.lnk" -and (Get-Values) -eq $oldName -and
            (Get-Autostart $oldName) -eq "`"$former`" --tray") 'its shortcut and autostart entry are as they were'
        Assert (Test-NoNewData) 'and no new data folder'
        Remove-Item "$oldApp\uninstall.exe"
        Stop-Daemon
        $daemon = Start-Daemon $former

        Write-Host 'Update it, with the window'
        foreach ($dark in $true, $false) {
            Set-Theme $dark
            $window = Open $new
            Picture "update-from-1.1.0-$(if ($dark) { 'dark' } else { 'light' })"
            if ($dark) { Close-Window }
        }
        Start-Work
        Wait-For '1.1.0 has ended' { $null -ne [Desk]::Ended($daemon) }
        Assert ([Desk]::Ended($daemon) -eq 0) '1.1.0 quit by itself'
        Wait-For 'Lampkey runs again' { (Get-Daemon $installed) -and [Desk]::HasClass($daemonClass) }
        Assert $true 'the new one is started, with --tray'
        Picture 'update-done'
        Close-Window
        Assert ((Test-OldData) -and (Test-NoNewData)) 'the old data folders are as they were, and no new one is made'
        Assert ([bool](Select-String -Path $log -Pattern 'Lampkey .+ daemon starting')) `
            'the new one writes its log in the old folder'
        Assert-Updated
        Assert ((Get-Links) -ceq 'Lampkey.lnk') "one shortcut in the Start menu: $(Get-Links)"
        Assert ((Get-ShortcutId $newLink) -ceq '') 'with no AppUserModelID, as 1.0.0 and 1.1.0 made it'
        # On: no word from Task Manager, or 02. The daemon drops the word as it writes its entry at each start.
        $approval = Get-Approved 'Lampkey'
        Assert ($null -eq $approval -or $approval -eq 2) "it still starts with Windows, Task Manager $approval"
        $uninstall = (Get-ItemProperty $realEntry).UninstallString
        Assert ($uninstall -eq "`"$oldApp\uninstall.exe`" /REMOVE") 'Windows removes it with the new window'

        Write-Host 'Remove it as Windows does, keeping the data'
        foreach ($dark in $true, $false) {
            Set-Theme $dark
            $null = [Desk]::Start($uninstall)
            Wait-For 'the window opens' { [Desk]::HasWindow($false) }
            Picture "remove-keep-$(if ($dark) { 'dark' } else { 'light' })"
            if ($dark) { Close-Window }
        }
        Start-Work
        Picture 'removed-data-kept'
        Close-Window
        Assert ((Test-Nothing) -and -not (Test-Path $oldApp) -and -not (Test-Path $realEntry) -and
            -not (Get-Links) -and -not (Get-Values)) 'removed, and not started again'
        Assert ((Test-OldData) -and (Test-NoNewData)) 'both data folders stay, under the old name'

        Write-Host 'A first installation of the new one, with the window'
        foreach ($dark in $true, $false) {
            Set-Theme $dark
            $window = Open $new
            Picture "install-first-$(if ($dark) { 'dark' } else { 'light' })"
            if ($dark) { Close-Window }
        }
        Start-Work
        Picture 'install-done'
        Close-Window
        Assert ((Test-Path "$newApp\lampkey.exe") -and -not (Test-Path $oldApp) -and (Test-Nothing) -and
            -not (Get-Values)) "installed in $newApp, nothing started"
        $uninstall = (Get-ItemProperty $realEntry).UninstallString

        Write-Host 'Remove it and delete the data of the old folders, with the window'
        foreach ($dark in $true, $false) {
            Set-Theme $dark
            $null = [Desk]::Start("$uninstall /DELETEDATA")
            Wait-For 'the window opens' { [Desk]::HasWindow($false) }
            Picture "remove-delete-$(if ($dark) { 'dark' } else { 'light' })"
            if ($dark) { Close-Window }
        }
        Start-Work
        Picture 'removed-data-deleted'
        Close-Window
        Assert (-not (Test-Path $newApp) -and (Test-NoOldData) -and (Test-NoNewData)) `
            'removed, with both data folders, which were the old ones'

        Write-Host 'Delete the data with folders of both names there'
        Install $new
        Set-Data $oldData
        Set-Data $newData
        $ended = Invoke-Silent "$new /REMOVE /SILENT /DELETEDATA"
        Assert ($ended -eq 0 -and -not (Test-Path $newApp) -and (Test-NoNewData)) 'the folders in use are deleted'
        Assert (Test-OldData) 'the old ones, which the app does not use then, stay'
        Remove-Item $oldData -Recurse

        Write-Host 'Update it without the window, autostart on, nothing running'
        Install-Released
        Set-Data $oldData
        # 1.1.0 is started while setup works: a held file keeps setup waiting.
        $held = [IO.File]::Open("$oldApp\THIRD-PARTY.txt", 'Open', 'Read', 'Read')
        $update = [Desk]::Start("$new /SILENT /LOG=`"$root\during-1.1.0.txt`"")
        Wait-For 'setup waits for the file' {
            (Get-Content "$root\during-1.1.0.txt" -Raw -ErrorAction SilentlyContinue) -match 'Waiting for a file'
        }
        $started = [Desk]::Start("`"$former`" --tray")
        Wait-For '1.1.0 started now ends' { $null -ne [Desk]::Ended($started) } 5
        Assert ([Desk]::Ended($started) -eq 0 -and $null -eq [Desk]::Ended($update)) `
            '1.1.0 started during the update ends by itself'
        $held.Close()
        Wait-For 'setup ends' { $null -ne [Desk]::Ended($update) } 180
        Assert ([Desk]::Ended($update) -eq 0) 'the update goes on, exit 0'
        Assert-Updated
        Assert ((Get-Links) -ceq 'Lampkey.lnk' -and (Test-Nothing)) "one shortcut, nothing started: $(Get-Links)"
        Assert ((Test-OldData) -and (Test-NoNewData)) 'setup leaves the data where it is'
        Remove-Silently '/DELETEDATA'
        Assert ((Test-NoOldData) -and (Test-NoNewData)) 'while only the old folders are there, /DELETEDATA deletes those'

        Write-Host 'Update it, turned off in Task Manager, the old shortcut leading elsewhere'
        Install-Released
        Set-ItemProperty $approved $oldName ([byte[]](3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8)) -Type Binary
        $link = (New-Object -ComObject WScript.Shell).CreateShortcut($oldLink)
        $link.TargetPath = $portable
        $link.Save()
        $window = Open $new
        Picture 'update-switch-off'
        Start-Work
        Close-Window
        Assert-Updated
        Assert ((Get-Approved 'Lampkey') -eq 3 -and $null -eq (Get-Approved $oldName)) 'it stays turned off'
        Assert ((Get-Links) -ceq "Lampkey.lnk $oldName.lnk") "the shortcut that leads elsewhere stays: $(Get-Links)"
        Remove-Silently
        Assert ((Get-Links) -ceq "$oldName.lnk" -and -not (Get-Values)) 'also when the app is removed'
        Remove-Item $oldLink

        Write-Host 'Update it beside the autostart entry of a portable copy'
        Install-Released
        Set-Autostart $oldName $portable
        Install $new
        Assert ((Get-Values) -ceq $oldName -and (Get-Autostart $oldName) -eq "`"$portable`" --tray") 'it stays as it is'
        Remove-Silently
        Assert ((Get-Autostart $oldName) -eq "`"$portable`" --tray") 'also when the app is removed'
        Remove-Autostart $oldName
    }
    Write-Host 'All of it works.'
}
catch {
    Write-Host "---- The windows there:`n$([Desk]::List())"
    throw
}
finally {
    $env:TEMP, $env:TMP, $env:LAMPKEY_INSTANCE, $env:LAMPKEY_SDK_DIR = $before
    if ($null -ne $light) { Set-ItemProperty $themes AppsUseLightTheme $light -Type DWord }
    else { Remove-ItemProperty $themes AppsUseLightTheme -ErrorAction SilentlyContinue }
    if ($held) { $held.Close() }
    if ($holder) { $holder.Dispose() }
    # Only what this run started and wrote, after a failure too.
    Get-Running | ForEach-Object { Stop-Process -Id $_.Id -Force; $_.WaitForExit(5000) | Out-Null }
    [Desk]::Close()
    Remove-Item $entry -Recurse -ErrorAction SilentlyContinue
    Remove-Item $startMenu -ErrorAction SilentlyContinue
    Remove-Autostart $name
    Remove-Item "$env:APPDATA\lampkey-$label", "$env:LOCALAPPDATA\lampkey-$label" -Recurse -Force -ErrorAction SilentlyContinue
    if ($real) {
        Remove-Item $realTraces -Recurse -Force -ErrorAction SilentlyContinue
        Remove-Autostart 'Lampkey'
        Remove-Autostart $oldName
    }
    Get-ChildItem $temp -Filter '* setup log.txt' -ErrorAction SilentlyContinue |
        ForEach-Object { Write-Host "---- $($_.Name)"; Get-Content $_.FullName -Tail 30 }
    # The window deletes its moved copy through a ping.exe, which sits in the temporary folder for two more seconds.
    for ($i = 0; $i -lt 50 -and (Test-Path $root); $i++) {
        Remove-Item $root -Recurse -Force -ErrorAction SilentlyContinue
        if (Test-Path $root) { Start-Sleep -Milliseconds 200 }
    }
    if (Test-Path $root) { Write-Warning "$root is still there." }
}
