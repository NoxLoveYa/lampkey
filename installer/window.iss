; Joins an Inno Setup script to the window of the kit. Include it at the end of the script, after app.iss. It
; - installs the window without a package as {app}\uninstall.exe, which the settings of Windows start,
; - closes the running app, and stops before anything is changed when a file of it can't be replaced,
; - removes a link that stands where a folder of the app goes, before a file is touched: the script that includes this
;   one has Folders, those folders, each ended with |,
; - tells the window what happens,
; - deletes the data folder for /DELETEDATA.
; It uses event attributes, so the script can have the same event functions; they run after these. Theirs to use:
; - SayWhy('A sentence.') before a failure of their own: the window shows it.
; - DeletesData, in uninstall events: set it to False and the data stays.

#ifndef Folders
  #error window.iss needs /DFolders, the folders of the app: take build.ps1 of native-ui-kit 2.5.1 or newer
#endif
; Lampkey:
#ifndef Files
  #error window.iss needs /DFiles, the files of the app: take installer\build.ps1
#endif

[Files]
Source: "{#Remover}"; DestDir: "{app}"; DestName: "uninstall.exe"; Flags: ignoreversion

[Code]
const
  UninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{#AppId}_is1';
  SharingViolation = 32;
  InvalidHandle = $FFFFFFFF;
  InvalidAttributes = $FFFFFFFF;
  ReparsePoint = $400;
  FileNotFound = 2;
  PathNotFound = 3;

type
  TThere = (ThereNothing, ThereFolder, ThereLink, ThereFile, ThereUnknown);

var
  DeletesData: Boolean;
  ToldProgress: Integer;

function CreateFile(Name: String; Access, Share, Security, Creation, Flags, Template: Cardinal): THandle;
external 'CreateFileW@kernel32.dll stdcall';
function CloseHandle(Handle: THandle): Boolean;
external 'CloseHandle@kernel32.dll stdcall';
function FileAttributes(Name: String): Cardinal;
external 'GetFileAttributesW@kernel32.dll stdcall';

{ Adds a line to the file the window made for it (/WINDOWFILE=) and reads. Without one, nobody listens. }
procedure TellWindow(const Line: String);
var
  Stream: TFileStream;
  Bytes: AnsiString;
begin
  if ExpandConstant('{param:WINDOWFILE}') = '' then
    Exit;
  Bytes := Utf8Encode(Line) + #10;
  try
    Stream := TFileStream.Create(ExpandConstant('{param:WINDOWFILE}'), fmOpenWrite or fmShareDenyNone);
    try
      Stream.Seek(0, soFromEnd);
      Stream.WriteBuffer(Bytes, Length(Bytes));
    finally
      Stream.Free;
    end;
  except
    Log('The window was not told: ' + GetExceptionMessage);
  end;
end;

procedure SayWhy(const Sentence: String);
begin
  TellWindow('say ' + Sentence);
end;

{ What stands at a path, the link itself and not what it leads to. FindFirst would not do: it needs to list the folder
  above, and failing to look must not pass for a plain folder. }
function Look(const Path: String): TThere;
var
  Attributes: Cardinal;
  Error: Longint;
begin
  Attributes := FileAttributes(Path);
  if Attributes = InvalidAttributes then
  begin
    Error := DLLGetLastError;
    if (Error = FileNotFound) or (Error = PathNotFound) then
      Result := ThereNothing
    else
    begin
      Log('Not looked at: ' + Path + ': ' + SysErrorMessage(Error));
      Result := ThereUnknown;
    end;
  end
  else if Attributes and ReparsePoint <> 0 then
    Result := ThereLink
  else if Attributes and FILE_ATTRIBUTE_DIRECTORY <> 0 then
    Result := ThereFolder
  else
    Result := ThereFile;
end;

{ Inno Setup would replace and delete files through a folder of the app that is a link, wherever it leads. The link goes,
  what is behind it stays. Not the folder of the app itself: people move programs to another drive that way. There Inno
  Setup's RedirectionGuard, on by default, follows only a junction an administrator made: where the folder of the app is
  one made without admin rights, setup stops on recent Windows.
  shortcut: only the folders of this version. One that only an older version had is not looked at; keep a list of all
  of them if that comes to matter. }
function UnlinkFolders: Boolean;
var
  Rest, Path: String;
begin
  Result := True;
  Rest := '{#StringChange(Folders, "'", "''")}';
  while Result and (Pos('|', Rest) > 0) do
  begin
    Path := ExpandConstant('{app}\') + Copy(Rest, 1, Pos('|', Rest) - 1);
    Delete(Rest, 1, Pos('|', Rest));
    case Look(Path) of
      ThereLink:
        begin
          Result := RemoveDir(Path);
          if Result then
            Log('Removed the link ' + Path)
          else
            SayWhy(Path + ' is a link that can''t be removed. Delete it, then try again.');
        end;
      ThereFile:
        begin
          Result := False;
          SayWhy(Path + ' is a file where a folder belongs. Delete it, then try again.');
        end;
      ThereUnknown:
        begin
          Result := False;
          SayWhy('Windows won''t let setup check ' + Path + '. Fix its permissions or delete it, then try again.');
        end;
    end;
  end;
end;

{ A program that runs, or a file another program holds: Windows would not let it be replaced. }
function InUse(const Path: String): Boolean;
var
  Handle: THandle;
begin
  { To write and to delete, sharing everything, only if it exists. }
  Handle := CreateFile(Path, $10002, 7, 0, 3, 0, 0);
  if Handle <> InvalidHandle then
  begin
    Result := False;
    CloseHandle(Handle);
  end
  else
    Result := DLLGetLastError = SharingViolation;
end;

{ Lampkey: the first file in use among those this setup replaces or removes, or ''. The folder may hold files of
  somebody else, which are none of its business. Inno Setup's own unins000 files are not asked: the uninstaller runs. }
function FirstInUse: String;
var
  Rest, Path: String;
begin
  Result := '';
  Rest := '{#StringChange(Files, "'", "''")}uninstall.exe|{#OldAppExe}|';
  while (Result = '') and (Pos('|', Rest) > 0) do
  begin
    Path := ExpandConstant('{app}\') + Copy(Rest, 1, Pos('|', Rest) - 1);
    Delete(Rest, 1, Pos('|', Rest));
    if InUse(Path) then
      Result := Path;
  end;
end;

{ Ends the app that runs from this folder and waits until its files are free, or says why not. }
function CloseApp: Boolean;
var
  Exe, Held: String;
  Code, Tries: Integer;
begin
  Exe := ExpandConstant('{app}\{#AppExe}');
  Tries := 0;
  if InUse(Exe) and ('{#QuitArgument}' <> '') then
  begin
    TellWindow('step wait');
    if Exec(Exe, '{#QuitArgument}', '', SW_HIDE, ewNoWait, Code) then
      { 50 seconds. }
      while InUse(Exe) and (Tries < 250) do
      begin
        Sleep(200);
        Tries := Tries + 1;
      end
    else
      Log('{#AppExe} {#QuitArgument} did not start: ' + SysErrorMessage(Code));
  end;
  { Lampkey: the exe of the old name is the app too. }
  if InUse(Exe) or InUse(ExpandConstant('{app}\{#OldAppExe}')) then
  begin
    Log('{#AppName} is still running.');
    TellWindow('open');
    Result := False;
    Exit;
  end;
  { What the app started may end a moment after it, and a virus scanner lets go again. }
  Tries := 0;
  Held := FirstInUse;
  if Held <> '' then
    Log('Waiting for a file: ' + Held);
  while (Held <> '') and (Tries < 25) do
  begin
    Sleep(200);
    Tries := Tries + 1;
    Held := FirstInUse;
  end;
  Result := Held = '';
  if not Result then
  begin
    Log('In use: ' + Held);
    TellWindow('held ' + Held);
  end;
end;

<event('PrepareToInstall')>
function WindowPrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if not CloseApp then
    Result := '{#AppName} is still in use. Close it, then try again.'
  else if not UnlinkFolders then
    Result := 'A folder of {#AppName} can''t be checked, or is in the way.';
end;

<event('CurInstallProgressChanged')>
procedure WindowInstallProgressChanged(CurProgress, MaxProgress: Integer);
var
  Progress: Integer;
begin
  if MaxProgress <= 0 then
    Exit;
  { The factor comes first: Pascal Script divides two integers without a remainder. }
  Progress := Round(CurProgress * 1000.0 / MaxProgress);
  if Progress > ToldProgress then
  begin
    ToldProgress := Progress;
    TellWindow(Format('progress %d', [Progress]));
  end;
end;

<event('CurStepChanged')>
procedure WindowStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssInstall then
    TellWindow('step copy')
  else if CurStep = ssPostInstall then
  begin
    TellWindow('step finish');
    { Inno Setup has just written both, for its own uninstaller. }
    RegWriteStringValue(HKA, UninstallKey, 'UninstallString', ExpandConstant('"{app}\uninstall.exe" /REMOVE'));
    RegWriteStringValue(HKA, UninstallKey, 'QuietUninstallString',
      ExpandConstant('"{uninstallexe}" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART'));
  end;
end;

<event('InitializeUninstall')>
function WindowInitializeUninstall: Boolean;
var
  I: Integer;
begin
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/DELETEDATA') = 0 then
      DeletesData := True;
  Result := True;
end;

{ For the code of an app. Also False where Look can't tell. }
function IsLink(const Path: String): Boolean;
begin
  Result := Look(Path) = ThereLink;
end;

{ Lampkey: the data folder the app would use (crates/platform/src/carry_over.rs): the new one, or the one of the old
  name while only that one exists. }
function DataFolder(const New, Old: String): String;
begin
  Result := New;
  if (Look(New) = ThereNothing) and (Look(Old) <> ThereNothing) and (Look(Old) <> ThereFile) then
    Result := Old;
end;

{ No link or junction is followed. One in the folder goes, at any depth: DelTree removes it and leaves what is behind it.
  The folder itself stays when it is a link, with what is behind it, and so does one that can't be looked at. }
procedure DeleteData(const Data: String);
var
  Found: TFindRec;
  Path: String;
  IsDir, Kept: Boolean;
begin
  { Not DirExists: it takes a folder it can't look at for none. }
  if Look(Data) = ThereNothing then
    Exit;
  TellWindow('step data');
  Kept := Look(Data) <> ThereFolder;
  if not Kept and FindFirst(Data + '\*', Found) then
    try
      repeat
        Path := Data + '\' + Found.Name;
        IsDir := Found.Attributes and FILE_ATTRIBUTE_DIRECTORY <> 0;
        if (Found.Name = '.') or (Found.Name = '..') then
          Continue;
        if not DelTree(Path, IsDir, True, True) then
        begin
          Log('Not deleted: ' + Path);
          Kept := True;
        end;
      until not FindNext(Found);
    finally
      FindClose(Found);
    end;
  if Kept or not RemoveDir(Data) then
    TellWindow('kept ' + Data);
end;

<event('CurUninstallStepChanged')>
procedure WindowUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Data, LocalData: String;
begin
  if CurUninstallStep = usUninstall then
  begin
    if not CloseApp then
      Abort;
    if not UnlinkFolders then
      Abort;
    { Lampkey: the exes go first. Without them nothing of this folder can be started meanwhile, and where one can't go,
      the removal fails with the rest still there, to be tried again. DeleteExe is of setup.iss. }
    if not DeleteExe('{#OldAppExe}') or not DeleteExe('{#AppExe}') then
    begin
      SayWhy('{#AppName} is open and can''t be deleted. Close it, then try again.');
      Abort;
    end;
    { Lampkey: from here on files go (setup.iss). }
    DeletedFiles := True;
    TellWindow('step remove');
  end
  { Lampkey: not under a running daemon, which writes there (DaemonRunning of setup.iss). }
  else if (CurUninstallStep = usPostUninstall) and DeletesData and ('{#DataDir}' <> '') and not DaemonRunning then
  begin
    { Lampkey: two folders, both looked up before either goes. Windows may redirect both to one directory, where, with
      the new one gone, the old one would pass for the folder in use. }
    Data := DataFolder(ExpandConstant('{#DataDir}'), ExpandConstant('{#OldDataDir}'));
    LocalData := DataFolder(ExpandConstant('{#LocalDataDir}'), ExpandConstant('{#OldLocalDataDir}'));
    DeleteData(Data);
    if CompareText(Data, LocalData) <> 0 then
      DeleteData(LocalData);
  end;
end;