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
  ErrorAlreadyExists = 183;
  TokenQuery = 8;
  TokenElevationType = 18;
  TokenElevationTypeFull = 2;
  SynchronizeAccess = $100000;
  StillRunning = $102; { WAIT_TIMEOUT }

var
  { The daemon ran when setup closed it. }
  ClosedDaemon: Boolean;
  { The exe of the daemon that was asked to quit: a portable copy's, maybe. '': none was asked. }
  AskedExe: String;
  { A removal has deleted a file, so nothing of it is brought back. }
  DeletedFiles: Boolean;
  AllDone: Boolean;
  { The daemon's mutex, held by setup from the moment the app has quit until the files are in place. 0: not held. }
  HeldMutex: THandle;
  OldExeStays: Boolean;

{ Of window.iss. }
procedure TellWindow(const Line: String); forward;
procedure SayWhy(const Sentence: String); forward;

function GetWindowThreadProcessId(Wnd: HWND; var ProcessId: Cardinal): Cardinal;
external 'GetWindowThreadProcessId@user32.dll stdcall';
function OpenProcess(Access: Cardinal; Inherit: BOOL; ProcessId: Cardinal): THandle;
external 'OpenProcess@kernel32.dll stdcall';
function QueryFullProcessImageName(Process: THandle; Flags: Cardinal; Name: String; var Size: Cardinal): BOOL;
external 'QueryFullProcessImageNameW@kernel32.dll stdcall';
function CloseIt(Handle: THandle): BOOL;
external 'CloseHandle@kernel32.dll stdcall';
function CreateMutexHandle(Security: Cardinal; InitialOwner: BOOL; Name: String): THandle;
external 'CreateMutexW@kernel32.dll stdcall';
function OpenProcessToken(Process: THandle; Access: Cardinal; var Token: THandle): BOOL;
external 'OpenProcessToken@advapi32.dll stdcall';
function GetTokenInformation(Token: THandle; Kind: Integer; var Value: Cardinal; Size: Cardinal;
  var Needed: Cardinal): BOOL;
external 'GetTokenInformation@advapi32.dll stdcall';
function WaitForSingleObject(Handle: THandle; Milliseconds: Cardinal): Cardinal;
external 'WaitForSingleObject@kernel32.dll stdcall';
function SetEnvironmentVariable(Name, Value: String): BOOL;
external 'SetEnvironmentVariableW@kernel32.dll stdcall';

{ Administrator rights beside a normal user (elevation.rs of the window). Setup and uninstaller write and run files in
  folders that user can write to, so they refuse. With UAC off or in the built-in account there is no such pair. }
function Refused: Boolean;
var
  Token: THandle;
  Kind, Needed: Cardinal;
  Sentence: String;
begin
  { $FFFFFFFF stands for this process. A token that can't be read counts as elevated. }
  Result := not OpenProcessToken($FFFFFFFF, TokenQuery, Token);
  if not Result then
  begin
    { Not one expression: Pascal Script does not take a BOOL beside a Boolean. }
    Result := True;
    if GetTokenInformation(Token, TokenElevationType, Kind, 4, Needed) then
      Result := Kind = TokenElevationTypeFull;
    CloseIt(Token);
  end;
  if Result then
  begin
    Sentence := 'Start it again without ''Run as administrator''. {#AppName} installs for your account only.';
    { Not SayWhy: with these rights nothing is written to a file that the command line names. }
    Log(Sentence);
    SuppressibleMsgBox(Sentence, mbError, MB_OK, IDOK);
  end;
end;

<event('InitializeSetup')>
function RefuseElevatedSetup: Boolean;
begin
  Result := not Refused;
end;

<event('InitializeUninstall')>
function RefuseElevatedRemoval: Boolean;
begin
  Result := not Refused;
end;

{ A daemon of somebody else. While setup holds the mutex there can be none. }
function DaemonRunning: Boolean;
begin
  Result := (HeldMutex = 0) and CheckForMutexes(DaemonMutex);
end;

{ Takes the mutex where nobody has it. An app that is started from then on finds it taken and ends
  (crates/platform/src/single_instance.rs). Windows releases it too when setup ends. }
function HoldMutex: Boolean;
var
  Handle: THandle;
  Error: Longint;
begin
  if HeldMutex = 0 then
  begin
    Handle := CreateMutexHandle(0, False, DaemonMutex);
    Error := DLLGetLastError;
    if (Handle <> 0) and (Error = ErrorAlreadyExists) then
      CloseIt(Handle)
    else
      HeldMutex := Handle;
  end;
  Result := HeldMutex <> 0;
end;

procedure ReleaseHeldMutex;
begin
  if HeldMutex <> 0 then
    CloseIt(HeldMutex);
  HeldMutex := 0;
end;

{ Deletes an exe of the app. One started a moment ago still holds it: it ends by itself within seconds, unless it
  shows an error that nobody closes. }
function DeleteExe(const Name: String): Boolean;
var
  Path: String;
  Tries: Integer;
  Was: Boolean;
begin
  Path := ExpandConstant('{app}\') + Name;
  Was := FileExists(Path);
  Tries := 0;
  { 10 seconds. }
  while FileExists(Path) and not DeleteFile(Path) and (Tries < 50) do
  begin
    Sleep(200);
    Tries := Tries + 1;
  end;
  Result := not FileExists(Path);
  if not Result then
    Log('Not deleted: ' + Path)
  else if Was then
    DeletedFiles := True;
end;

{ The exe of the process of this window, or ''. }
function ExeOf(Wnd: HWND): String;
var
  ProcessId, Size: Cardinal;
  Process: THandle;
  Name: String;
begin
  Result := '';
  GetWindowThreadProcessId(Wnd, ProcessId);
  Process := OpenProcess(ProcessQueryLimitedInformation, False, ProcessId);
  if Process = 0 then
    Exit;
  SetLength(Name, 32768);
  Size := 32768;
  if QueryFullProcessImageName(Process, 0, Name, Size) then
    Result := Copy(Name, 1, Size);
  CloseIt(Process);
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

{ Asks the daemon to quit, takes its mutex and waits until it and the window of the app are gone. Nothing is ended by
  force. }
function StopDaemon: Boolean;
var
  Wnd, Asked: HWND;
  I: Integer;
  Exe: String;
begin
  Result := HoldMutex;
  if Result then
    Exit;
  TellWindow('step wait');
  Asked := 0;
  { 10 seconds. One that has just started may not have its window yet, and one may start just as another ends. }
  for I := 1 to 50 do
  begin
    Wnd := FindWindowByClassName(DaemonWindowClass);
    if (Wnd <> 0) and (Wnd <> Asked) then
    begin
      { Looked up first: it may be gone right after. }
      Exe := ExeOf(Wnd);
      if PostMessage(Wnd, WM_ENDSESSION, 1, ENDSESSION_CLOSEAPP) then
      begin
        Asked := Wnd;
        AskedExe := Exe;
      end;
    end;
    Sleep(200);
    Result := HoldMutex;
    if Result then
      Break;
  end;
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
  Ran: Boolean;
begin
  Result := '';
  Ran := DaemonRunning;
  if StopDaemon then
    ClosedDaemon := Ran or (AskedExe <> '')
  else
    Result := '{#AppName} is still running. Choose Quit from its tray icon, then try again.';
end;

<event('CurStepChanged')>
procedure RestartDaemon(CurStep: TSetupStep);
begin
  if CurStep <> ssDone then
    Exit;
  AllDone := True;
  ReleaseHeldMutex;
  if ClosedDaemon then
    StartDaemon(ExpandConstant('{app}\{#AppExe}'));
end;

{ The daemon that was asked to quit is gone, and its exe is still there. After a failure, or a cancel. }
function MayStartAgain: Boolean;
begin
  Result := (AskedExe <> '') and not DaemonRunning and FileExists(AskedExe);
end;

{ The installation failed: what was closed comes back. }
<event('DeinitializeSetup')>
procedure BringDaemonBack;
begin
  ReleaseHeldMutex;
  if not AllDone and MayStartAgain then
    StartDaemon(AskedExe);
end;

<event('CurUninstallStepChanged')>
procedure CloseDaemonToRemove(CurUninstallStep: TUninstallStep);
begin
  if (CurUninstallStep = usUninstall) and not StopDaemon then
    Abort;
end;

{ The window that runs this removal (/WINDOWPID=, src\engine.rs) has not ended: only then is what TellWindow writes read.
  unins000.exe run by itself has none. }
function WindowLives: Boolean;
var
  Process: THandle;
begin
  Result := False;
  Process := OpenProcess(SynchronizeAccess, False, StrToIntDef(ExpandConstant('{param:WINDOWPID}'), 0));
  if Process = 0 then
    Exit;
  Result := WaitForSingleObject(Process, 0) = StillRunning;
  CloseIt(Process);
end;

{ The window ran this removal with its own temporary folder in place of the user's, which the daemon must not keep. }
procedure GiveBack(const Name: String);
var
  Real: String;
begin
  Real := GetEnv('SETUP_' + Name);
  if Real <> '' then
    SetEnvironmentVariable(Name, Real);
end;

{ The removal failed with every file still there. ExecAsOriginalUser does not work here, and is not needed: an
  uninstaller with administrator rights beside a normal user does not come this far. }
<event('DeinitializeUninstall')>
procedure BringDaemonBackAfterRemoval;
var
  Code: Integer;
begin
  ReleaseHeldMutex;
  if DeletedFiles or not MayStartAgain then
    Exit;
  { The window waits until everything this removal started has ended, so it starts the daemon itself. One that was
    ended meanwhile does not: then this does, and never both. }
  if WindowLives then
  begin
    TellWindow('start ' + AskedExe);
    Exit;
  end;
  GiveBack('TEMP');
  GiveBack('TMP');
  if Exec(AskedExe, '--tray', ExtractFileDir(AskedExe), SW_HIDE, ewNoWait, Code) then
    Log('Started again: ' + AskedExe)
  else
    Log('Starting it again failed: ' + AskedExe + ': ' + SysErrorMessage(Code));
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
  if not DeleteExe('{#OldAppExe}') then
  begin
    OldExeStays := True;
    SayWhy('The new files are in, but {#OldAppExe} is open and stays. Close it, then try again.');
  end;
end;

{ Asked only when setup would otherwise end with 0: an exe of the old name that stays is no success. }
function GetCustomSetupExitCode: Integer;
begin
  Result := 0;
  if OldExeStays then
    Result := 1;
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
{ ---- The autostart entries, after window.iss. ---- }
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep <> usPostUninstall then
    Exit;
  { Also one the app's own setting wrote. A portable copy's stays. }
  if AutostartIsOurs('{#AppName}', '{#AppExe}') then
    RemoveAutostart('{#AppName}');
  if AutostartIsOurs('{#OldName}', '{#OldAppExe}') then
    RemoveAutostart('{#OldName}');
end;
