; The Windows installer, built by the release workflow with Inno Setup:
;   ISCC /DVersion=4.0.0 /DSource=<folder with the two programs> packaging\windows-setup.iss
;
; It asks whether to install for the current user or for everyone. For the
; current user it needs no administrator, and FetchCord can replace its own
; files when it updates itself. For everyone it goes to Program Files, where
; FetchCord can only say that a new version is out (see upgrade.rs).

#ifndef Version
  #error Pass the version: /DVersion=4.0.0
#endif
#ifndef Source
  #error Pass the folder with fetchcord.exe and fetchcord-app.exe: /DSource=...
#endif

; Windows' own version fields take numbers only: 4.1.0-test counts as 4.1.0.
#if Pos("-", Version) > 0
  #define Numbers Copy(Version, 1, Pos("-", Version) - 1)
#else
  #define Numbers Version
#endif

[Setup]
; Never change this: it is how a newer installer finds the older copy, and
; upgrade.rs knows it too.
AppId=FetchCord
AppName=FetchCord
AppVersion={#Version}
AppVerName=FetchCord
AppPublisher=FetchCord
AppPublisherURL=https://github.com/fetchcord/FetchCord
AppSupportURL=https://github.com/fetchcord/FetchCord/issues
AppUpdatesURL=https://github.com/fetchcord/FetchCord/releases
VersionInfoProductName=FetchCord
VersionInfoDescription=FetchCord installer
VersionInfoVersion={#Numbers}
VersionInfoTextVersion={#Version}
VersionInfoProductTextVersion={#Version}
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog commandline
; Settings are the user's own in both cases.
UsedUserAreasWarning=no
DefaultDirName={autopf}\FetchCord
DisableProgramGroupPage=yes
DisableDirPage=auto
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
SetupIconFile=fetchcord.ico
UninstallDisplayIcon={app}\fetchcord-app.exe
UninstallDisplayName=FetchCord
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
; Running copies are stopped below; the restart manager cannot see them.
CloseApplications=no
OutputDir=.
OutputBaseFilename=setup

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "german"; MessagesFile: "compiler:Languages\German.isl"
Name: "french"; MessagesFile: "compiler:Languages\French.isl"

[CustomMessages]
english.DeleteSettings=Also delete your FetchCord settings and the link to your Discord account?
german.DeleteSettings=Auch deine FetchCord-Einstellungen und die Verknüpfung mit deinem Discord-Konto löschen?
french.DeleteSettings=Supprimer aussi vos réglages FetchCord et le lien avec votre compte Discord ?

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Source}\fetchcord.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Source}\fetchcord-app.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Source}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Source}\NOTICE.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\FetchCord"; Filename: "{app}\fetchcord-app.exe"
Name: "{autodesktop}\FetchCord"; Filename: "{app}\fetchcord-app.exe"; Tasks: desktopicon

[Run]
; If another copy starts at login, this one takes its place.
Filename: "{app}\fetchcord-app.exe"; Parameters: "autostart move"; Flags: runhidden runasoriginaluser
Filename: "{app}\fetchcord-app.exe"; Description: "{cm:LaunchProgram,FetchCord}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\fetchcord.exe"; Parameters: "autostart disable"; Flags: runhidden; RunOnceId: "autostart"

[UninstallDelete]
; What an update may have left behind.
Type: files; Name: "{app}\.fetchcord-old-*"
Type: filesandordirs; Name: "{app}\.fetchcord-update"

[Code]
procedure StopRunningCopies;
var
  Code: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM fetchcord-app.exe /IM fetchcord.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  { Windows lets go of a stopped program's file a moment later. }
  Sleep(500);
end;

{ Windows' own folder window. The arrows in Inno Setup's folder tree cannot be
  seen with some Windows themes. }
procedure BrowseClick(Sender: TObject);
var
  Folder: String;
begin
  Folder := WizardForm.DirEdit.Text;
  if BrowseForFolder(SetupMessage(msgWizardSelectDir), Folder, True) then begin
    if CompareText(ExtractFileName(Folder), 'FetchCord') <> 0 then
      Folder := AddBackslash(Folder) + 'FetchCord';
    WizardForm.DirEdit.Text := Folder;
  end;
end;

procedure InitializeWizard;
begin
  WizardForm.DirBrowseButton.OnClick := @BrowseClick;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopRunningCopies;
  Result := '';
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if Step = usUninstall then
    StopRunningCopies;
  { Without anyone to ask, the settings stay. }
  if (Step = usPostUninstall) and DirExists(ExpandConstant('{userappdata}\fetchcord')) then
    if SuppressibleMsgBox(CustomMessage('DeleteSettings'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
      DelTree(ExpandConstant('{userappdata}\fetchcord'), True, True, True);
end;
