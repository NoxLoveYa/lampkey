; led-setter per-user installer (Inno Setup 6, no admin). Architecture doc, section 10.
;
; Compile (the workflow passes the version from Cargo.toml):
;   iscc /DAppVersion=0.1.0 installer\led-setter.iss
; Optional: /DExePath=<release exe> (default ..\target\release\led-setter.exe), /O<dir> for the output folder.
;
; Command line of the installer:
;   /TASKS="autostart"    also start led-setter when the user signs in (silent installs skip it otherwise)
; Command line of the uninstaller (unins000.exe):
;   /DELETEDATA           also delete settings, profiles, downloaded SDKs and logs (no question asked)
; A silent uninstall keeps the data unless /DELETEDATA is given. A daemon that will not quit keeps it in every case.
;
; Not code signed yet (SignPath later): Windows SmartScreen will warn on first run.

#ifndef AppVersion
  #error Pass the version: iscc /DAppVersion=<x.y.z> installer\led-setter.iss
#endif
#ifndef ExePath
  #define ExePath "..\target\release\led-setter.exe"
#endif

#define AppName "led-setter"
#define AppExe "led-setter.exe"
; The names the app itself uses. Only the installer tests override them (/DDaemonMutexName=..., so a test never
; touches a real running led-setter or the real settings folders).
#ifndef DaemonMutexName
  #define DaemonMutexName "Local\led-setter"
#endif
#ifndef DaemonWindowName
  #define DaemonWindowName "led-setter-system-events"
#endif
#ifndef DataDirName
  #define DataDirName "led-setter"
#endif

[Setup]
; A new GUID would make an upgrade install beside the old version: never change it.
AppId={{E49F58C8-9759-4AE8-81D6-D6BA733A6670}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=led-setter
AppPublisherURL=https://github.com/NoxLoveYa/led-setter
AppSupportURL=https://github.com/NoxLoveYa/led-setter/issues
DefaultDirName={autopf}\{#AppName}
; {autopf} is %LOCALAPPDATA%\Programs without admin.
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
DisableProgramGroupPage=yes
DisableReadyPage=yes
WizardStyle=modern
SetupIconFile=..\app\assets\icon.ico
UninstallDisplayIcon={app}\{#AppExe}
OutputDir=output
OutputBaseFilename=led-setter-{#AppVersion}-windows-x64-setup
Compression=lzma2
SolidCompression=yes
; Restart Manager closes the exe's owners gracefully (WM_QUERYENDSESSION / WM_ENDSESSION, then WM_CLOSE for
; windows). The daemon is stopped first by the code below; nothing is force-killed. Nothing registers for restart.
CloseApplications=yes
CloseApplicationsFilter={#AppExe}
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
; Unchecked: starting with the sign-in is the user's choice.
Name: "autostart"; Description: "Start {#AppName} when I sign in"; Flags: unchecked

[Files]
Source: "{#ExePath}"; DestDir: "{app}"; DestName: "{#AppExe}"; Flags: ignoreversion
Source: "..\LICENSE-MIT"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE-APACHE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\crates\gui\ui\fonts\OFL.txt"; DestDir: "{app}"; DestName: "LICENSE-HankenGrotesk-OFL.txt"; Flags: ignoreversion
; A .txt opens without asking which program to use; About opens this file.
Source: "..\THIRD-PARTY.md"; DestDir: "{app}"; DestName: "THIRD-PARTY.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"

[Registry]
; The same value the app's own autostart toggle writes (crates/platform/src/autostart.rs): name `led-setter`,
; quoted exe, `--tray`. The StartupApproved value is what Task Manager's Startup tab reads: 02 = enabled.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; \
  ValueName: "{#AppName}"; ValueData: """{app}\{#AppExe}"" --tray"; Tasks: autostart
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"; ValueType: binary; \
  ValueName: "{#AppName}"; ValueData: "02 00 00 00 00 00 00 00 00 00 00 00"; Tasks: autostart

[Run]
; Skipped under /SILENT and /VERYSILENT.
Filename: "{app}\{#AppExe}"; Description: "Launch {#AppName}"; Flags: nowait postinstall skipifsilent

[Code]
const
  // crates/platform/src/single_instance.rs: the daemon's per-session mutex.
  DaemonMutex = '{#DaemonMutexName}';
  // crates/platform/src/system_events.rs: the daemon's hidden top-level window; its WM_ENDSESSION runs Quit.
  DaemonWindowClass = '{#DaemonWindowName}';
  WM_ENDSESSION = $16;
  ENDSESSION_CLOSEAPP = 1;
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  StartupApprovedKey = 'Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run';

var
  RestartDaemon: Boolean; { the daemon ran when Setup closed it }

function DaemonRunning: Boolean;
begin
  Result := CheckForMutexes(DaemonMutex);
end;

{ Asks the daemon to quit the way Windows does at the end of a session: it hands the keyboard back to its own
  lighting and exits. The GUI process closes itself when the daemon's pipe closes. }
function StopDaemon: Boolean;
var
  Wnd: HWND;
  I: Integer;
begin
  if DaemonRunning then
  begin
    Wnd := FindWindowByClassName(DaemonWindowClass);
    if Wnd <> 0 then
      PostMessage(Wnd, WM_ENDSESSION, 1, ENDSESSION_CLOSEAPP);
    for I := 1 to 50 do
    begin
      if not DaemonRunning then
        Break;
      Sleep(200);
    end;
    if not DaemonRunning then
      Sleep(1500); { the GUI notices the closed pipe and exits }
  end;
  Result := not DaemonRunning;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  // An upgrade over a running daemon starts it again when Setup is done (CurStepChanged, ssDone).
  if DaemonRunning then
    RestartDaemon := True;
  if not StopDaemon then
    Result := '{#AppName} is still running. Choose Quit from its tray icon, then run Setup again.';
end;

{ True when the finish page's "Launch led-setter" box was ticked. Its entry has already run when ssDone comes. }
function LaunchOptionTicked: Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 0 to WizardForm.RunList.Items.Count - 1 do
    if WizardForm.RunList.Checked[I] then
      Result := True;
end;

{ Brings the daemon back after an upgrade, as the signed-in user and without a window (--tray), in every mode. The
  ticked launch option starts the plain exe instead, which is the daemon plus its window, so only one of the two runs. }
procedure CurStepChanged(CurStep: TSetupStep);
var
  ResultCode: Integer;
begin
  if (CurStep = ssDone) and RestartDaemon then
  begin
    if LaunchOptionTicked then
      Log('Daemon was running; the Launch option starts it again.')
    else if ExecAsOriginalUser(ExpandConstant('{app}\{#AppExe}'), '--tray', '', SW_HIDE, ewNoWait, ResultCode) then
      Log('Daemon was running; started it again with --tray.')
    else
      Log('Daemon was running; starting it again failed: ' + SysErrorMessage(ResultCode));
  end;
end;

function CmdLineParamExists(const Param: String): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), Param) = 0 then
      Result := True;
end;

function WantsDataDeleted: Boolean;
begin
  if CmdLineParamExists('/DELETEDATA') then
    Result := True
  else if UninstallSilent then
    Result := False
  else
    Result := MsgBox('Also delete your {#AppName} settings, looks, downloaded lighting drivers and logs?' + #13#10 +
      'Choose No to keep them for a later install.', mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES;
end;

{ Removes the Run entry only when it starts this install's exe, so a portable copy's autostart stays. This also
  covers an entry the app's own Settings toggle wrote. }
procedure RemoveAutostart;
var
  Value, Mine: String;
begin
  Mine := Lowercase('"' + ExpandConstant('{app}\{#AppExe}') + '"');
  if RegQueryStringValue(HKCU, RunKey, '{#AppName}', Value) and (Pos(Mine, Lowercase(Value)) = 1) then
  begin
    RegDeleteValue(HKCU, RunKey, '{#AppName}');
    RegDeleteValue(HKCU, StartupApprovedKey, '{#AppName}');
  end;
end;

{ The two folders the app itself uses: architecture doc, section 7. }
procedure DeleteUserData;
begin
  DelTree(ExpandConstant('{userappdata}\{#DataDirName}'), True, True, True);
  DelTree(ExpandConstant('{localappdata}\{#DataDirName}'), True, True, True);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  case CurUninstallStep of
    usUninstall:
      // Before the exe is deleted. If the daemon will not quit, Inno reports the locked file.
      if not StopDaemon then
        Log('The daemon is still running after the quit request.');
    usPostUninstall:
      begin
        RemoveAutostart;
        // A daemon that is still running holds the loaded vendor SDK and writes its settings: its folders stay.
        if DaemonRunning then
        begin
          Log('The daemon is still running: its settings and downloaded SDKs were not deleted.');
          SuppressibleMsgBox('{#AppName} is still running, so your settings, looks and downloaded lighting drivers were kept. ' +
            'Quit it from its tray icon, then delete the folders by hand if you want them gone.', mbInformation, MB_OK, IDOK);
        end
        else if WantsDataDeleted then
          DeleteUserData;
      end;
  end;
end;
