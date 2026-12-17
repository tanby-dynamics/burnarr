; Burnarr's Windows installer (ADR 0003). The release workflow compiles it
; after `cargo build --release -p burnarr`:
;
;   ISCC.exe /DAppVersion=0.2.0 installer\burnarr.iss
;
; The version comes from Cargo.toml and is never written here. The installer
; lands in target\installer\Burnarr-<version>-setup.exe.

#ifndef AppVersion
  #error Pass the version from Cargo.toml: ISCC.exe /DAppVersion=X.Y.Z installer\burnarr.iss
#endif

; The exe to ship, relative to this script.
#ifndef AppExe
  #define AppExe "..\target\release\burnarr.exe"
#endif

[Setup]
; AppId identifies Burnarr to Windows and to every later installer. It must
; NEVER change: a new AppId installs a second Burnarr beside the old one
; instead of upgrading it. (The doubled brace is Inno's escape for "{".)
AppId={{C36715D7-E95E-47DF-9A90-1BC8BF6E8CBB}
AppName=Burnarr
AppVersion={#AppVersion}
AppVerName=Burnarr {#AppVersion}
AppPublisher=Tanby Dynamics
AppPublisherURL=https://github.com/tanby-dynamics/burnarr
AppSupportURL=https://github.com/tanby-dynamics/burnarr/issues
AppUpdatesURL=https://github.com/tanby-dynamics/burnarr/releases
; Per-user by default ({autopf} is %LOCALAPPDATA%\Programs, no admin prompt),
; with Inno's "Install for all users" offered in a dialog.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
DefaultDirName={autopf}\Burnarr
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\target\installer
OutputBaseFilename=Burnarr-{#AppVersion}-setup
UninstallDisplayName=Burnarr
UninstallDisplayIcon={app}\burnarr.exe
ChangesAssociations=yes
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
; Signing would go here once there is a certificate, with a SignTool defined
; on the ISCC command line (see docs/releasing.md):
; SignTool=burnarr
; SignedUninstaller=yes

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: associate; Description: "Open .burn files with Burnarr"
; Shown only while settings.json doesn't hold the choice yet (see [Code]).
Name: checkforupdates; Description: "Check for updates when Burnarr starts"; Check: AsksAboutUpdates

[Files]
Source: "{#AppExe}"; DestDir: "{app}"; DestName: "burnarr.exe"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Burnarr"; Filename: "{app}\burnarr.exe"
Name: "{autodesktop}\Burnarr"; Filename: "{app}\burnarr.exe"; Tasks: desktopicon

[Registry]
; .burn opens in Burnarr, which opens the file in argv[1]. HKA is HKCU for a
; per-user install and HKLM for an all-users one. Uninstall removes it all.
Root: HKA; Subkey: "Software\Classes\.burn"; ValueType: string; ValueName: ""; ValueData: "Burnarr.Project"; Flags: uninsdeletevalue uninsdeletekeyifempty; Tasks: associate
Root: HKA; Subkey: "Software\Classes\.burn\OpenWithProgids"; ValueType: string; ValueName: "Burnarr.Project"; ValueData: ""; Flags: uninsdeletevalue uninsdeletekeyifempty; Tasks: associate
Root: HKA; Subkey: "Software\Classes\Burnarr.Project"; ValueType: string; ValueName: ""; ValueData: "Burnarr project"; Flags: uninsdeletekey; Tasks: associate
Root: HKA; Subkey: "Software\Classes\Burnarr.Project\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\burnarr.exe,0"; Tasks: associate
Root: HKA; Subkey: "Software\Classes\Burnarr.Project\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\burnarr.exe"" ""%1"""; Tasks: associate
Root: HKA; Subkey: "Software\Classes\Applications\burnarr.exe"; Flags: uninsdeletekey; Tasks: associate
Root: HKA; Subkey: "Software\Classes\Applications\burnarr.exe\SupportedTypes"; ValueType: string; ValueName: ".burn"; ValueData: ""; Tasks: associate

[Run]
Filename: "{app}\burnarr.exe"; Description: "{cm:LaunchProgram,Burnarr}"; Flags: nowait postinstall skipifsilent

; Uninstall leaves %APPDATA%\Burnarr (settings.json) in place: nothing here
; touches it.

[Code]
var
  Asks: Boolean;

// Burnarr itself reads and writes settings.json (crates/burnarr/src/installer_commands.rs),
// so the installer and the app share one reading of the file. Both runs are
// as the user who started Setup, whose %APPDATA% it is, even when an
// all-users install has elevated.
function InitializeSetup(): Boolean;
var
  Code: Integer;
begin
  Result := True;
  ExtractTemporaryFile('burnarr.exe');
  // Exits 1 only when settings.json already holds check_for_updates, as on
  // an upgrade. A missing or unreadable file, or a failed run, asks.
  Asks := not (ExecAsOriginalUser(ExpandConstant('{tmp}\burnarr.exe'),
    '--setup-asks-check-for-updates', '', SW_HIDE, ewWaitUntilTerminated, Code)
    and (Code = 1));
end;

function AsksAboutUpdates(): Boolean;
begin
  Result := Asks;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Choice: String;
  Code: Integer;
begin
  if (CurStep = ssPostInstall) and Asks then
  begin
    if WizardIsTaskSelected('checkforupdates') then
      Choice := 'on'
    else
      Choice := 'off';
    // Writes check_for_updates, keeping the file's other keys. A failure
    // leaves the app's default, which is to check.
    if not ExecAsOriginalUser(ExpandConstant('{app}\burnarr.exe'),
      '--setup-check-for-updates ' + Choice, '', SW_HIDE, ewWaitUntilTerminated, Code)
      or (Code <> 0) then
      Log(Format('Could not write check_for_updates (exit code %d)', [Code]));
  end;
end;
