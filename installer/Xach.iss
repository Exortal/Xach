; Compile via scripts/package.py with Inno Setup 6.7.3 or later.
#define InstallRoot "{localappdata}\Programs\Xach"
#define StartLink "{userprograms}\Xach"
#define DesktopLink "{userdesktop}\Xach"

[Setup]
AppId=Xach
AppName=Xach
AppVersion={#AppVersion}
AppPublisher=Xach
VersionInfoVersion={#AppVersion}.0
VersionInfoDescription=Xach Setup
DefaultDirName={#InstallRoot}
UsePreviousAppDir=no
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
UninstallDisplayName=Xach
UninstallDisplayIcon={app}\Xach-Tripwire.ico
WizardStyle=modern dynamic windows11
DisableWelcomePage=no
DisableReadyPage=yes
SetupIconFile=..\desktop\assets\Xach.ico
ChangesAssociations=yes
WizardImageFile=welcome.png
WizardSmallImageFile=..\desktop\assets\icon.png
Compression=lzma2/max
SolidCompression=yes
OutputDir={#Stage}
OutputBaseFilename=Xach-Setup-{#AppVersion}-x64
; Closing the dashboard leaves the monitor running. Check the installed
; executable before copying instead of asking Restart Manager to close it.
CloseApplications=no
RestartApplications=no

[Messages]
WelcomeLabel1=Install Xach
WelcomeLabel2=Xach watches decoy files for signs that an app may be trying to steal your data.%n%nSetup will install [name/ver] for your Windows account. Your settings and quarantined files will stay in place.
WizardSelectTasks=Shortcuts
SelectTasksDesc=Where would you like to open Xach from?
SelectTasksLabel2=Choose any shortcuts you want. You can leave both options unchecked.
FinishedLabel=Xach is ready. Open the app to start monitoring.
FinishedLabelNoIcons=Xach is ready. Open the app to start monitoring.
ConfirmUninstall=Remove Xach and its shortcuts?%n%nYour settings, activity history, decoys and quarantined files will stay on this PC.

[Tasks]
Name: "startmenu"; Description: "Start menu"
Name: "desktop"; Description: "Desktop"; Flags: unchecked

[Files]
; Only the allowlisted payload assembled in a new temporary directory.
Source: "{#Stage}\payload\*"; DestDir: "{app}"; Flags: recursesubdirs ignoreversion

[Icons]
Name: "{#StartLink}"; Filename: "{app}\Xach.exe"; WorkingDir: "{app}"; IconFilename: "{app}\Xach-Tripwire.ico"; AppUserModelID: "Xach.Desktop"; Tasks: startmenu
Name: "{#DesktopLink}"; Filename: "{app}\Xach.exe"; WorkingDir: "{app}"; IconFilename: "{app}\Xach-Tripwire.ico"; AppUserModelID: "Xach.Desktop"; Tasks: desktop

[InstallDelete]
Type: files; Name: "{#StartLink}.lnk"; Tasks: not startmenu; Check: OwnShortcut('startmenu', '{#StartLink}.lnk')
Type: files; Name: "{#DesktopLink}.lnk"; Tasks: not desktop; Check: OwnShortcut('desktop', '{#DesktopLink}.lnk')

[Run]
Filename: "{app}\Xach.exe"; WorkingDir: "{app}"; Description: "Open Xach"; Flags: postinstall nowait skipifsilent
Filename: "{app}\Xach.exe"; WorkingDir: "{app}"; Parameters: "{code:RestartArguments}"; Check: IsAutoUpdate; Flags: nowait

[Code]
function GetFileAttributes(Path: String): LongWord;
  external 'GetFileAttributesW@kernel32.dll stdcall';

function OpenExistingFile(Path: String; Access, Share, Security, Creation, Flags, Template: LongWord): LongWord;
  external 'CreateFileW@kernel32.dll stdcall';
function ReleaseFile(Handle: LongWord): Boolean;
  external 'CloseHandle@kernel32.dll stdcall';

function IsAutoUpdate: Boolean;
begin
  Result := WizardSilent and (ExpandConstant('{param:XACHUPDATE|0}') = '1');
end;

function RestartArguments(Param: String): String;
begin
  Result := '--after-update';
  if ExpandConstant('{param:XACHOPEN|0}') = '1' then
    Result := '';
end;

function CheckExecutable(Path: String): String;
var
  Handle, ErrorCode: LongWord;
  Retries: Integer;
begin
  Retries := 0;
  while True do begin
    { GENERIC_WRITE, share read/write/delete, OPEN_EXISTING, OPEN_REPARSE_POINT.
      No bytes are written. A running image blocks write access on Windows. }
    Handle := OpenExistingFile(Path, $40000000, 7, 0, 3, $00200000, 0);
    if Handle <> $FFFFFFFF then begin
      ReleaseFile(Handle);
      Result := '';
      exit;
    end;
    ErrorCode := DLLGetLastError;
    if IsAutoUpdate and ((ErrorCode = 32) or (ErrorCode = 33)) and (Retries < 100) then begin
      Retries := Retries + 1;
      Sleep(150);
      Continue;
    end;
    if (ErrorCode = 32) or (ErrorCode = 33) then
      Result := 'Xach.exe is still in use.' + #13#10#13#10 +
        'Right-click the mint X near the clock (check the hidden icons arrow) and choose Exit Xach. Closing the window keeps Xach running.' + #13#10#13#10 +
        'Monitoring stops until you reopen Xach. After exiting, choose Try again.'
    else
      Result := 'Setup cannot update ' + Path + '.' + #13#10 + SysErrorMessage(ErrorCode);
    Log('Xach update blocked before copying files. Windows error ' + IntToStr(ErrorCode));
    if WizardSilent then exit;
    if MsgBox(Result, mbError, MB_RETRYCANCEL) <> IDRETRY then exit;
  end;
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if CurPageID = wpSelectTasks then
    WizardForm.NextButton.Caption := SetupMessage(msgButtonInstall)
  else if CurPageID = wpWelcome then
    WizardForm.NextButton.Caption := SetupMessage(msgButtonNext);
end;

function IsLink(Path: String): Boolean;
var
  Attr: LongWord;
begin
  Attr := GetFileAttributes(Path);
  Result := (Attr <> $FFFFFFFF) and ((Attr and $400) <> 0);
end;

function OwnShortcut(Task, Link: String): Boolean;
var
  Shell, Shortcut: Variant;
begin
  Result := False;
  Link := ExpandConstant(Link);
  if (GetPreviousData(Task, '') <> '1') or IsLink(Link) or not FileExists(Link) then exit;
  try
    Shell := CreateOleObject('WScript.Shell');
    Shortcut := Shell.CreateShortcut(Link);
    Result := CompareText(Shortcut.TargetPath, ExpandConstant('{app}\Xach.exe')) = 0;
  except
    Log('Cannot verify shortcut ' + Link);
  end;
end;

function CheckFolder(Path: String; AllowExisting: Boolean; Depth: Integer): Boolean;
var
  Item: TFindRec;
begin
  Result := False;
  if (Depth > 32) or IsLink(Path) or FileExists(Path) then exit;
  if FindFirst(Path + '\*', Item) then
  try
    repeat
      if (Item.Name <> '.') and (Item.Name <> '..') then begin
        if not AllowExisting or ((Item.Attributes and $400) <> 0) then exit;
        if (Item.Attributes and FILE_ATTRIBUTE_DIRECTORY) <> 0 then
          if not CheckFolder(Path + '\' + Item.Name, True, Depth + 1) then exit;
      end;
    until not FindNext(Item);
  finally
    FindClose(Item);
  end;
  Result := True;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Root: String;
  Updating: Boolean;
  Installed, Incoming: Int64;
begin
  Root := ExpandConstant('{#InstallRoot}');
  Updating := CompareText(GetPreviousData('XachRoot', ''), Root) = 0;
  Result := 'Setup can only install Xach in ' + Root + '.';
  if CompareText(ExpandConstant('{app}'), Root) <> 0 then exit;
  Result := 'The Xach folder contains unrelated files or links. Check ' + Root + ' before installing.';
  if IsLink(ExtractFileDir(Root)) or not CheckFolder(Root, Updating, 0) then exit;
  if FileExists(Root + '\Xach.exe') then begin
    Result := 'Cannot verify the installed version of Xach.';
    if not GetPackedVersion(Root + '\Xach.exe', Installed) or
       not StrToVersion('{#AppVersion}.0', Incoming) then exit;
    Result := 'A newer version of Xach is already installed.';
    if ComparePackedVersion(Installed, Incoming) > 0 then exit;
  end;
  Result := 'An existing Xach shortcut is in the way. Rename it or deselect that shortcut.';
  if WizardIsTaskSelected('desktop') and (IsLink(ExpandConstant('{#DesktopLink}.lnk')) or
    (FileExists(ExpandConstant('{#DesktopLink}.lnk')) and not OwnShortcut('desktop', '{#DesktopLink}.lnk'))) then exit;
  if WizardIsTaskSelected('startmenu') and (IsLink(ExpandConstant('{#StartLink}.lnk')) or
    (FileExists(ExpandConstant('{#StartLink}.lnk')) and not OwnShortcut('startmenu', '{#StartLink}.lnk'))) then exit;
  Result := '';
  if FileExists(Root + '\Xach.exe') then
    Result := CheckExecutable(Root + '\Xach.exe');
end;

procedure RegisterPreviousData(PreviousDataKey: Integer);
begin
  SetPreviousData(PreviousDataKey, 'XachRoot', ExpandConstant('{app}'));
  SetPreviousData(PreviousDataKey, 'desktop', IntToStr(Ord(WizardIsTaskSelected('desktop'))));
  SetPreviousData(PreviousDataKey, 'startmenu', IntToStr(Ord(WizardIsTaskSelected('startmenu'))));
end;
