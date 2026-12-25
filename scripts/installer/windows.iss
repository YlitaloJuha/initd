; Keep this ID stable across versions and CPU architectures.
#ifndef ProductId
  #define ProductId "dev.initd.rust"
  #define Shortcut "initd"
  ; What Windows calls for a click on a notification. See src/ui/notices/win32.rs.
  #define Activator "43DA7345-9A5C-4F20-B6BF-7A3D803F7233"
#else
  #define Shortcut ProductId
#endif
[Setup]
AppId={#ProductId}
SetupMutex={#ProductId}.setup
AppName=initd
AppVersion={#ReleaseVersion}
VersionInfoVersion={#ReleaseVersion}.0
OutputBaseFilename=initd-{#ReleaseVersion}-windows-{#Arch}-setup
SetupIconFile={#AppIcon}
UninstallDisplayIcon={app}\initd.exe
PrivilegesRequired=lowest
#if Arch == "arm64"
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
#else
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#endif
DefaultDirName={localappdata}\Programs\{#Shortcut}
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableWelcomePage=no
WizardStyle=modern
CloseApplications=no
RestartApplications=no
Compression=lzma2
SolidCompression=yes

[Files]
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\..\licenses\THIRD-PARTY.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#RustNotice}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#AppExe}"; DestDir: "{app}"; DestName: "initd.exe"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\{#Shortcut}"; Filename: "{app}\initd.exe"; WorkingDir: "{app}"

[Registry]
; initd writes these itself before its first notification.
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\{#ProductId}"; Flags: dontcreatekey uninsdeletekey
#ifdef Activator
Root: HKCU; Subkey: "Software\Classes\CLSID\{{{#Activator}}"; Flags: dontcreatekey uninsdeletekey
#endif

[Messages]
; Inno Setup children inherit RedirectionGuard, which blocks the junctions
; used by the Codex launcher. Start initd from the per-user shortcut instead.
FinishedLabel=Setup has finished installing [name]. Open [name] from the Windows Start menu.
FinishedLabelNoIcons=Setup has finished installing [name]. Open [name] from the Windows Start menu.

[Code]
const
  UninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{#ProductId}_is1';
  ReadWriteDelete = $C0010000;
  DeleteAccess = $10000;
  ShortWaits = 20;  { 5 seconds at 250 ms }
  ReaderWaits = 480; { 2 minutes for background readers }
  ShareAll = 7;
  ReadAttributes = $80;
  OpenReparsePoint = $00200000;
  DirectoryOrReparsePoint = $410;
  FileDispositionInfo = 4;
  SelfRemovalRetries = 120;  { 30 seconds at 250 ms after Inno finishes }
  OpenExistingFile = 3;
  FileNotFound = 2;
  PathNotFound = 3;
  AccessDenied = 5;
  SharingViolation = 32;
  LockViolation = 33;
  UserMappedFile = 1224;
  BusyMessage = 'Quit initd before continuing. Save any open files and finish running tasks first.';
var
  Action, Installed: String;
  WaitPage: TOutputProgressWizardPage;

function InitializeSetup(): Boolean;
var
  OldVersion, NewVersion: Int64;
begin
  Result := False;
  Action := 'Install';
  if RegKeyExists(HKCU, UninstallKey) then begin
    if not RegQueryStringValue(HKCU, UninstallKey, 'DisplayVersion', Installed) or
       not StrToVersion(Installed, OldVersion) or
       not StrToVersion('{#ReleaseVersion}', NewVersion) then begin
      SuppressibleMsgBox('Cannot read the installed initd version. Uninstall initd in Windows Settings first.', mbError, MB_OK, IDOK);
      Exit;
    end;
    if ComparePackedVersion(OldVersion, NewVersion) > 0 then begin
      SuppressibleMsgBox('initd ' + Installed + ' is newer than {#ReleaseVersion}. Use the newer installer.', mbError, MB_OK, IDOK);
      Exit;
    end;
    if ComparePackedVersion(OldVersion, NewVersion) = 0 then
      Action := 'Repair'
    else
      Action := 'Update';
  end;
  Log('initd action: ' + Action);
  Result := True;
end;

procedure InitializeWizard();
var
  Details: String;
begin
  WaitPage := CreateOutputProgressPage('Waiting for Windows',
    'Setup will continue automatically when Windows releases the file.');
  if Action = 'Repair' then
    Details := 'Restore the application files and Start menu shortcut for initd ' + Installed + '.'
  else if Action = 'Update' then
    Details := 'Update initd from ' + Installed + ' to {#ReleaseVersion}.'
  else
    Details := 'Install initd {#ReleaseVersion} for this Windows account.';
  WizardForm.WelcomeLabel1.Caption := Action + ' initd';
  WizardForm.WelcomeLabel2.Caption := Details + #13#10#13#10 +
    'Your sessions, settings and projects will be kept.' + #13#10#13#10 + BusyMessage;
  { Inno reserves 13 pixels for the checkbox. A wider themed glyph grows
    to the left, so allow for the extra width before the first paint. }
  WizardForm.RunList.Offset := WizardForm.RunList.Offset + ScaleX(13) - 13;
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if CurPageID = wpReady then WizardForm.NextButton.Caption := Action;
end;

{ A non-mutating open checks both write and delete sharing. Unlike a
  TFileStream exception, this preserves the Windows reason for refusal. }
function OpenExisting(Name: String; Access, Share: LongWord; Security: THandle;
  Disposition, Flags: LongWord; Template: THandle): THandle;
  external 'CreateFileW@kernel32.dll stdcall';
function CloseFileHandle(Handle: THandle): Boolean;
  external 'CloseHandle@kernel32.dll stdcall';

function ProbeFile(const FileName: String; Access: LongWord): Integer;
var
  Handle: THandle;
begin
  Handle := OpenExisting(FileName, Access, ShareAll, 0, OpenExistingFile, 0, 0);
  if Handle = THandle(-1) then begin
    Result := DLLGetLastError;
    if (Result = FileNotFound) or (Result = PathNotFound) then Result := 0;
  end else begin
    CloseFileHandle(Handle);
    Result := 0;
  end;
end;

{ Inno can reuse an uninsNNN.dat log. An exe left behind without its
  log occupies a slot but will not be replaced. Never remove it ourselves. }
function ProbeUninstallers(var Name: String): Integer;
var
  Entry: TFindRec;
begin
  Result := 0;
  if FindFirst(ExpandConstant('{app}\unins???.dat'), Entry) then begin
    try
      repeat
        if (Length(Entry.Name) = 12) and
           (StrToIntDef(Copy(Entry.Name, 6, 3), -1) >= 0) then begin
          Name := ChangeFileExt(Entry.Name, '.exe');
          Result := ProbeFile(ExpandConstant('{app}\') + Name, ReadWriteDelete);
          if Result <> 0 then Exit;
        end;
      until not FindNext(Entry);
    finally
      FindClose(Entry);
    end;
  end;
end;

function MaintenanceError(CheckUninstaller: Boolean): String;
var
  Attempt, ErrorCode: Integer;
  Name: String;
begin
  for Attempt := 0 to ReaderWaits do begin
    Name := 'initd.exe';
    ErrorCode := ProbeFile(ExpandConstant('{app}\') + Name, ReadWriteDelete);
    if (ErrorCode = 0) and CheckUninstaller then
      ErrorCode := ProbeUninstallers(Name);
    if ErrorCode = 0 then begin
      Result := '';
      Exit;
    end;
    { A mapped executable can also produce ERROR_ACCESS_DENIED. }
    if (ErrorCode <> SharingViolation) and (ErrorCode <> LockViolation) and
       (ErrorCode <> UserMappedFile) and (ErrorCode <> AccessDenied) then Break;
    if Attempt = 0 then
      Log(Format('initd waiting for %s (Windows error %d)', [Name, ErrorCode]));
    { Translation caches can deny writes long after the process exits.
      Delete sharing distinguishes these readers from a hard lock. Still
      require the full probe to pass before Inno replaces the file. }
    if Attempt >= ShortWaits then begin
      if (Name = 'initd.exe') or (ErrorCode <> SharingViolation) or
         (Attempt = ReaderWaits) then Break;
      if ProbeFile(ExpandConstant('{app}\') + Name, DeleteAccess) <> 0 then Break;
      if Attempt = ShortWaits then
        Log('initd waiting for background reader of ' + Name);
    end;
    if CheckUninstaller then begin
      WaitPage.SetText('Checking file availability', Name);
      WaitPage.SetProgress(Attempt, ReaderWaits);
    end;
    Sleep(250);
  end;
  if (ErrorCode = SharingViolation) or (ErrorCode = LockViolation) or
     (ErrorCode = UserMappedFile) then begin
    if Name <> 'initd.exe' then
      Result := 'Close the previous initd uninstaller and retry. If already closed, wait for Windows to release the file.'
    else
      Result := 'Windows is still using initd.exe. ' + BusyMessage;
  end else
    Result := Format('Cannot replace or remove %s. %s (Windows error %d). ' +
      'Close any running copy and check your file permissions before retrying.', [Name,
      SysErrorMessage(ErrorCode), ErrorCode]);
  Log(Result);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  WaitPage.Show;
  try
    Result := MaintenanceError(True);
  finally
    WaitPage.Hide;
  end;
end;

{ A reader may outlast Inno's own short self-removal retry. Remember only
  this uninstaller, never search the directory for other executable files. }
type
  TFileIdentity = record
    Attributes, CreatedLow, CreatedHigh, AccessLow, AccessHigh: LongWord;
    WrittenLow, WrittenHigh, Volume, SizeHigh, SizeLow: LongWord;
    Links, IndexHigh, IndexLow: LongWord;
  end;

function FileIdentity(Handle: THandle; var Info: TFileIdentity): Boolean;
  external 'GetFileInformationByHandle@kernel32.dll stdcall';
function SetDisposition(Handle: THandle; Kind: Integer; var Value: Byte;
  Size: LongWord): Boolean;
  external 'SetFileInformationByHandle@kernel32.dll stdcall';

var
  Original: TFileIdentity;
  SelfPath: String;

procedure RememberUninstaller;
var
  Handle: THandle;
  Path: String;
begin
  Path := ExpandConstant('{uninstallexe}');
  Handle := OpenExisting(Path, 0, ShareAll, 0, OpenExistingFile, OpenReparsePoint, 0);
  if Handle = THandle(-1) then Exit;
  try
    if FileIdentity(Handle, Original) and (Original.Links = 1) and
       ((Original.Attributes and DirectoryOrReparsePoint) = 0) and
       ((Original.IndexLow <> 0) or (Original.IndexHigh <> 0)) then
      SelfPath := Path;
  finally
    CloseFileHandle(Handle);
  end;
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Handle: THandle;
  Info: TFileIdentity;
  Attempt, ErrorCode: Integer;
  Mark: Byte;
begin
  if Step <> usPostUninstall then Exit;
  if SelfPath = '' then begin
    Log('initd skipped self-removal: could not verify the original uninstaller');
    Exit;
  end;
  for Attempt := 0 to SelfRemovalRetries do begin
    if FileExists(ChangeFileExt(SelfPath, '.dat')) then begin
      Log('initd skipped self-removal: uninstall data still present');
      Exit;
    end;
    { Open the entry itself, without following a reparse point. Delete by
      this same handle so a replacement at the old name cannot be removed. }
    Handle := OpenExisting(SelfPath, DeleteAccess or ReadAttributes, ShareAll, 0,
      OpenExistingFile, OpenReparsePoint, 0);
    if Handle = THandle(-1) then
      ErrorCode := DLLGetLastError
    else begin
      try
        if not FileIdentity(Handle, Info) or (Info.Links <> 1) or
           ((Info.Attributes and DirectoryOrReparsePoint) <> 0) or
           (Info.Volume <> Original.Volume) or
           (Info.IndexLow <> Original.IndexLow) or (Info.IndexHigh <> Original.IndexHigh) or
           (Info.CreatedLow <> Original.CreatedLow) or (Info.CreatedHigh <> Original.CreatedHigh) or
           (Info.WrittenLow <> Original.WrittenLow) or (Info.WrittenHigh <> Original.WrittenHigh) or
           (Info.SizeLow <> Original.SizeLow) or (Info.SizeHigh <> Original.SizeHigh) then begin
          Log('initd skipped self-removal: file identity changed or unavailable');
          Exit;
        end;
        Mark := 1;
        if SetDisposition(Handle, FileDispositionInfo, Mark, 1) then ErrorCode := 0
        else ErrorCode := DLLGetLastError;
      finally
        CloseFileHandle(Handle);
      end;
      if ErrorCode = 0 then begin
        Log('initd removed its delayed uninstaller');
        { Never remove a custom install folder. RemoveDir only accepts empty directories. }
        if CompareText(ExtractFileDir(SelfPath),
          ExpandConstant('{localappdata}\Programs\{#Shortcut}')) = 0 then
          RemoveDir(ExtractFileDir(SelfPath));
        Exit;
      end;
    end;
    if (ErrorCode <> SharingViolation) and (ErrorCode <> LockViolation) and
       (ErrorCode <> UserMappedFile) and (ErrorCode <> AccessDenied) then begin
      if (ErrorCode <> FileNotFound) and (ErrorCode <> PathNotFound) then
        Log(Format('initd stopped self-removal (Windows error %d)', [ErrorCode]));
      Exit;
    end;
    if Attempt = 0 then
      Log(Format('initd waiting for uninstaller removal (Windows error %d)', [ErrorCode]));
    if Attempt < SelfRemovalRetries then Sleep(250);
  end;
  Log(Format('initd uninstaller still in use after retry (Windows error %d): %s', [ErrorCode, SelfPath]));
end;

function InitializeUninstall(): Boolean;
var
  MessageText: String;
begin
  MessageText := MaintenanceError(False);
  Result := MessageText = '';
  if Result then RememberUninstaller
  else SuppressibleMsgBox(MessageText, mbError, MB_OK, IDOK);
end;
