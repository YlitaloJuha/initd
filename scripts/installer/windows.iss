; Keep this ID stable across versions and CPU architectures.
#ifndef ProductId
  #define ProductId "dev.initd.rust"
  #define Shortcut "initd"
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

[Run]
Filename: "{app}\initd.exe"; Description: "Launch initd"; Flags: nowait postinstall skipifsilent unchecked

[Code]
const
  UninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{#ProductId}_is1';
  BusyMessage = 'Quit initd before continuing. Save any open files and finish running tasks first.';
var
  Action, Installed: String;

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

function InUse(FileName: String): Boolean;
var
  Stream: TFileStream;
begin
  Result := False;
  if FileExists(FileName) then begin
    try
      Stream := TFileStream.Create(FileName, fmOpenReadWrite or fmShareDenyNone);
      Stream.Free;
    except
      Result := True;
    end;
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Attempt: Integer;
begin
  Result := BusyMessage;
  if InUse(ExpandConstant('{app}\initd.exe')) then Exit;
  { A recently closed uninstall process may still hold its image.
    Wait before touching installed files, then fail without rollback. }
  for Attempt := 1 to 21 do begin
    if not InUse(ExpandConstant('{app}\unins000.exe')) then begin
      Result := '';
      Exit;
    end;
    if Attempt < 21 then Sleep(250);
  end;
  Result := 'Close the previous initd uninstaller and retry.';
end;

function InitializeUninstall(): Boolean;
begin
  Result := not InUse(ExpandConstant('{app}\initd.exe'));
  if not Result then SuppressibleMsgBox(BusyMessage, mbError, MB_OK, IDOK);
end;
