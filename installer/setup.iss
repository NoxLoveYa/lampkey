; What Inno Setup installs: the part of Lampkey. build.ps1 compiles it and passes:
;   /DApp=<app.iss>  /DStage=<folder with exactly the files to install>  /DRemover=<the window without a package>
;   /DFolders=<the folders in it, each ended with |>
; People never see its pages: the window runs it silently.

#if !Defined(App) || !Defined(Stage) || !Defined(Remover) || !Defined(Folders)
  #error Compile with scripts\installer.ps1
#endif

#include App

; The AppUserModelID of the shortcut is the AppId. None for an id with a brace, such as ours: in [Icons] a brace starts a
; constant, and Lampkey sets no AppUserModelID on its windows, so its shortcut is better off without one, or the
; taskbar shows it apart from its pinned shortcut.
#define ShortcutId Pos("{", AppId) ? "" : AppId

[Setup]
AppId={#StringChange(AppId, "{", "{{")}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL=https://github.com/NoxLoveYa/lampkey
AppSupportURL=https://github.com/NoxLoveYa/lampkey/issues
DefaultDirName={#AppDir}
; An update stays in the folder the uninstall entry names, such as the one led-setter 1.1.0 made.
UsePreviousAppDir=yes
; A new uninstall log, not one added to: that of led-setter 1.1.0 would still delete its shortcut, wherever that leads by
; then. So a later version that drops a file has to delete it in [InstallDelete], or it stays behind.
UninstallLogMode=overwrite
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Windows 10 1809.
MinVersion=10.0.17763
DisableProgramGroupPage=yes
SetupIconFile={#AppIcon}
UninstallDisplayIcon={app}\{#AppExe}
; Not for file types: after an installation and after a removal Windows is told to read icons again. Without it an update
; with a new icon may leave the old one at 64 px and more.
ChangesAssociations=yes
OutputBaseFilename=package
Compression=lzma2/max
SolidCompression=yes
; The code below and window.iss close the app.
CloseApplications=no

; ---- The running app. It comes before window.iss: events run in the order they are written, and the daemon has to be
; gone before window.iss looks whether the files are free. ----
[Code]
const
  { Its hidden window takes the WM_ENDSESSION of a log off: it hands the keyboard back to its own lighting and quits.
    The window of the app, another process, closes itself when the daemon's pipe closes. }
  DaemonMutex = '{#DaemonMutex}';
  DaemonWindowClass = '{#DaemonWindow}';
  GuiWindowClass = '{#GuiWindow}';
  WM_ENDSESSION = $16;
  ENDSESSION_CLOSEAPP = 1;
  ProcessQueryLimitedInformation = $1000;

var
  { The daemon ran when setup closed it, and from this exe: a portable copy, maybe. }
  ClosedDaemon: Boolean;
  ClosedExe: String;
  AllDone: Boolean;

{ Of window.iss. }
procedure TellWindow(const Line: String); forward;
procedure SayWhy(const Sentence: String); forward;

function GetWindowThreadProcessId(Wnd: HWND; var ProcessId: Cardinal): Cardinal;
external 'GetWindowThreadProcessId@user32.dll stdcall';
function OpenProcess(Access: Cardinal; Inherit: BOOL; ProcessId: Cardinal): THandle;
external 'OpenProcess@kernel32.dll stdcall';
function QueryFullProcessImageName(Process: THandle; Flags: Cardinal; Name: String; var Size: Cardinal): BOOL;
external 'QueryFullProcessImageNameW@kernel32.dll stdcall';
function CloseProcess(Process: THandle): BOOL;
external 'CloseHandle@kernel32.dll stdcall';

function DaemonRunning: Boolean;
begin
  Result := CheckForMutexes(DaemonMutex);
end;

{ The exe of the running daemon, or ''. }
function DaemonExe: String;
var
  Wnd: HWND;
  ProcessId, Size: Cardinal;
  Process: THandle;
  Name: String;
begin
  Result := '';
  Wnd := FindWindowByClassName(DaemonWindowClass);
  if Wnd = 0 then
    Exit;
  GetWindowThreadProcessId(Wnd, ProcessId);
  Process := OpenProcess(ProcessQueryLimitedInformation, False, ProcessId);
  if Process = 0 then
    Exit;
  SetLength(Name, 32768);
  Size := 32768;
  if QueryFullProcessImageName(Process, 0, Name, Size) then
    Result := Copy(Name, 1, Size);
  CloseProcess(Process);
end;

{ A running exe can't be opened to write. }
function StillRuns(const Path: String): Boolean;
var
  Stream: TFileStream;
begin
  Result := False;
  if not FileExists(Path) then
    Exit;
  try
    Stream := TFileStream.Create(Path, fmOpenReadWrite or fmShareDenyNone);
    Stream.Free;
  except
    Result := True;
  end;
end;

{ Asks the daemon to quit and waits until it and the window of the app are gone. Nothing is ended by force. }
function StopDaemon: Boolean;
var
  Wnd: HWND;
  I: Integer;
  Asked: Boolean;
begin
  Result := True;
  if not DaemonRunning then
    Exit;
  TellWindow('step wait');
  Asked := False;
  { 10 seconds. One that has just started may not have its window yet. }
  for I := 1 to 50 do
  begin
    if not DaemonRunning then
      Break;
    if not Asked then
    begin
      Wnd := FindWindowByClassName(DaemonWindowClass);
      if Wnd <> 0 then
        Asked := PostMessage(Wnd, WM_ENDSESSION, 1, ENDSESSION_CLOSEAPP);
    end;
    Sleep(200);
  end;
  Result := not DaemonRunning;
  if not Result then
  begin
    Log('{#AppName} did not quit.');
    SayWhy('{#AppName} is still running. Choose Quit from its tray icon, then try again.');
    Exit;
  end;
  { The window of the app closes a moment later. window.iss says so if it never does. }
  for I := 1 to 50 do
  begin
    if (FindWindowByClassName(GuiWindowClass) = 0) and not StillRuns(ExpandConstant('{app}\{#AppExe}'))
      and not StillRuns(ExpandConstant('{app}\{#OldAppExe}')) then
      Break;
    Sleep(200);
  end;
end;

{ Started as the signed-in user, without a window. Its folder is its own, not the temporary one of this setup. }
procedure StartDaemon(const Exe: String);
var
  Code: Integer;
begin
  if ExecAsOriginalUser(Exe, '--tray', ExtractFileDir(Exe), SW_HIDE, ewNoWait, Code) then
    Log('Started again: ' + Exe)
  else
    Log('Starting it again failed: ' + Exe + ': ' + SysErrorMessage(Code));
end;

<event('PrepareToInstall')>
function CloseDaemon(var NeedsRestart: Boolean): String;
var
  Exe: String;
begin
  Result := '';
  if not DaemonRunning then
    Exit;
  Exe := DaemonExe;
  if StopDaemon then
  begin
    ClosedDaemon := True;
    ClosedExe := Exe;
  end
  else
    Result := '{#AppName} is still running. Choose Quit from its tray icon, then try again.';
end;

<event('CurStepChanged')>
procedure RestartDaemon(CurStep: TSetupStep);
begin
  if CurStep <> ssDone then
    Exit;
  AllDone := True;
  if ClosedDaemon then
    StartDaemon(ExpandConstant('{app}\{#AppExe}'));
end;

{ The installation failed: what was closed comes back. }
<event('DeinitializeSetup')>
procedure BringDaemonBack;
begin
  if ClosedDaemon and not AllDone and not DaemonRunning and FileExists(ClosedExe) then
    StartDaemon(ClosedExe);
end;

<event('CurUninstallStepChanged')>
procedure CloseDaemonToRemove(CurUninstallStep: TUninstallStep);
begin
  if (CurUninstallStep = usUninstall) and not StopDaemon then
    Abort;
end;

{ ---- Start with Windows. The same entry the app's own setting writes (crates/platform/src/autostart.rs). ---- }
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  ApprovedKey = 'Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run';

{ Without /TASKS a silent update leaves the entry as it is. The window always says what its switch shows. }
function TasksAsked: Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if Pos('/TASKS=', Uppercase(ParamStr(I))) = 1 then
      Result := True;
end;

{ The entry `Name` starts the exe `Exe` of this installation, not a portable copy. }
function AutostartIsOurs(const Name, Exe: String): Boolean;
var
  Value: String;
begin
  Result := RegQueryStringValue(HKCU, RunKey, Name, Value)
    and (Pos(Lowercase('"' + ExpandConstant('{app}\') + Exe + '"'), Lowercase(Value)) = 1);
end;

{ Turned off in Task Manager: an odd first byte, or a time in the last eight. }
function AutostartDisabled(const Name: String): Boolean;
var
  Data: AnsiString;
  I: Integer;
begin
  Result := False;
  if not RegQueryBinaryValue(HKCU, ApprovedKey, Name, Data) or (Length(Data) = 0) then
    Exit;
  Result := Ord(Data[1]) mod 2 = 1;
  if Length(Data) >= 8 then
    for I := Length(Data) - 7 to Length(Data) do
      if Data[I] <> #0 then
        Result := True;
end;

procedure RemoveAutostart(const Name: String);
begin
  RegDeleteValue(HKCU, RunKey, Name);
  RegDeleteValue(HKCU, ApprovedKey, Name);
end;

{ The switch was turned off. One that Task Manager turned off shows as off too, and stays for Task Manager. }
<event('CurStepChanged')>
procedure AutostartOff(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and TasksAsked and not WizardIsTaskSelected('autostart')
    and AutostartIsOurs('{#AppName}', '{#AppExe}') and not AutostartDisabled('{#AppName}') then
    RemoveAutostart('{#AppName}');
end;

{ ---- The Start menu. ---- }
[Code]
{ Whether the shortcut `Name` in this folder leads to the exe `Exe` of this installation. Only such a one is replaced or
  removed: another may lead to a portable copy or to another program. }
function IsOurShortcut(const Where, Name, Exe: String): Boolean;
var
  Shell, Folder: Variant;
begin
  Result := False;
  if not FileExists(ExpandConstant(Where) + '\' + Name + '.lnk') then
    Exit;
  try
    { Not WScript.Shell, which garbles letters outside the code page of Windows. }
    Shell := CreateOleObject('Shell.Application');
    Folder := Shell.NameSpace(ExpandConstant(Where));
    Result := CompareText(Folder.ParseName(Name + '.lnk').GetLink.Path, ExpandConstant('{app}\') + Exe) = 0;
  except
    Log('The shortcut was not read, so it stays: ' + GetExceptionMessage);
  end;
end;

{ Nothing of somebody else's has the name. Before it makes a shortcut, Inno Setup also deletes a .url and a .pif. }
function IsShortcutFree(const Where: String): Boolean;
var
  Name: String;
begin
  Name := ExpandConstant(Where) + '\{#AppName}';
  Result := not FileExists(Name + '.url') and not FileExists(Name + '.pif')
    and (not FileExists(Name + '.lnk') or IsOurShortcut(Where, '{#AppName}', '{#AppExe}'));
end;

procedure RemoveShortcut(const Name, Exe: String);
begin
  if IsOurShortcut('{autoprograms}', Name, Exe) then
    DeleteFile(ExpandConstant('{autoprograms}\') + Name + '.lnk');
end;

<event('CurUninstallStepChanged')>
procedure RemoveShortcuts(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep <> usPostUninstall then
    Exit;
  RemoveShortcut('{#AppName}', '{#AppExe}');
  RemoveShortcut('{#OldName}', '{#OldAppExe}');
end;

{ ---- An update from the releases with the old name. ---- }

{ Only now that the new files are in: a failed update leaves the old app as it was, to be started again. }
<event('CurStepChanged')>
procedure CarryOver(CurStep: TSetupStep);
var
  Approved: AnsiString;
begin
  if CurStep <> ssPostInstall then
    Exit;
  if AutostartIsOurs('{#OldName}', '{#OldAppExe}') then
  begin
    { A switch that is on has written the new entry by now. One that is off leaves none, but one that Task Manager
      turned off shows as off too: that is carried over, still off. Without /TASKS either is carried over as it is.
      An entry of that name that is there already, a portable copy's maybe, stays. }
    if not RegValueExists(HKCU, RunKey, '{#AppName}') and (not TasksAsked or AutostartDisabled('{#OldName}')) then
    begin
      RegWriteStringValue(HKCU, RunKey, '{#AppName}', ExpandConstant('"{app}\{#AppExe}" --tray'));
      if RegQueryBinaryValue(HKCU, ApprovedKey, '{#OldName}', Approved) then
        RegWriteBinaryValue(HKCU, ApprovedKey, '{#AppName}', Approved)
      else
        RegDeleteValue(HKCU, ApprovedKey, '{#AppName}');
    end;
    RemoveAutostart('{#OldName}');
  end;
  RemoveShortcut('{#OldName}', '{#OldAppExe}');
  if FileExists(ExpandConstant('{app}\{#OldAppExe}')) and not DeleteFile(ExpandConstant('{app}\{#OldAppExe}')) then
    Log('Not deleted: {#OldAppExe}');
end;

[Tasks]
; Off at first: starting with the sign-in is the user's choice.
Name: "autostart"; Description: "Start {#AppName} when I sign in"; Flags: unchecked

[Files]
Source: "{#Stage}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
; Removed by the code above: Inno Setup would remove whatever has the name by then.
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; AppUserModelID: "{#ShortcutId}"; \
  Check: IsShortcutFree('{autoprograms}'); Flags: uninsneveruninstall

[Registry]
; The StartupApproved value is what Task Manager's Startup tab reads: 02 = enabled.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "{#AppName}"; \
  ValueData: """{app}\{#AppExe}"" --tray"; Tasks: autostart; Check: TasksAsked
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"; ValueType: binary; \
  ValueName: "{#AppName}"; ValueData: "02 00 00 00 00 00 00 00 00 00 00 00"; Tasks: autostart; Check: TasksAsked

[UninstallDelete]
; The exe of the old name, had it not gone at the update. The folder: with a new uninstall log, nothing says that setup
; made it.
Type: files; Name: "{app}\{#OldAppExe}"
Type: dirifempty; Name: "{app}"

#include "window.iss"

[Code]
{ ---- After window.iss, which has deleted the first data folder by now. ---- }
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Data: String;
begin
  if CurUninstallStep <> usPostUninstall then
    Exit;
  { Also one the app's own setting wrote. A portable copy's stays. }
  if AutostartIsOurs('{#AppName}', '{#AppExe}') then
    RemoveAutostart('{#AppName}');
  if AutostartIsOurs('{#OldName}', '{#OldAppExe}') then
    RemoveAutostart('{#OldName}');
  if DeletesData and not DaemonRunning then
  begin
    Data := DataFolder(ExpandConstant('{#LocalDataDir}'), ExpandConstant('{#OldLocalDataDir}'));
    if Look(Data) <> ThereNothing then
    begin
      TellWindow('step data');
      DeleteData(Data);
    end;
  end;
end;
