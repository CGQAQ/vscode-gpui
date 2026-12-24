; The installer for Windows. scripts/package-setup.mjs passes the version and
; packs the folder that scripts/package-windows.mjs has made.
#ifndef Version
  #error Run scripts/package-setup.mjs
#endif
#define Name "Code GPUI"
#define Folder "..\dist\Code GPUI"
#define Start "bin\code-gpui-window.exe"

[Setup]
; Never change this. Windows finds the installed version by it.
AppId={{7B1C7C0E-6A0B-4E0B-9C55-2C1E5B7A9D41}
AppName={#Name}
AppVersion={#Version}
AppVerName={#Name} {#Version}
AppPublisher={#Name}
VersionInfoVersion={#Version}
; For one user, so that Windows does not ask for an administrator.
PrivilegesRequired=lowest
DefaultDirName={autopf}\{#Name}
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
CloseApplications=yes
RestartApplications=no
UninstallDisplayName={#Name}
UninstallDisplayIcon={app}\{#Start}
SetupIconFile=..\assets\icon\code-gpui.ico
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputDir=..\dist
OutputBaseFilename=CodeGPUI-{#Version}-windows-x64-setup

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[InstallDelete]
; Files that a new version does not have any more.
Type: filesandordirs; Name: "{app}\Resources"; Check: IsUpdate

[Files]
Source: "{#Folder}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\{#Name}"; Filename: "{app}\{#Start}"; WorkingDir: "{%USERPROFILE}"; AppUserModelID: "CodeGPUI.Editor"
Name: "{autodesktop}\{#Name}"; Filename: "{app}\{#Start}"; WorkingDir: "{%USERPROFILE}"; AppUserModelID: "CodeGPUI.Editor"; Tasks: desktopicon

[Run]
Filename: "{app}\{#Start}"; WorkingDir: "{%USERPROFILE}"; Description: "{cm:LaunchProgram,{#Name}}"; Flags: nowait postinstall skipifsilent

[Code]
{ Another folder can have a folder "Resources" that is not ours. }
function IsUpdate: Boolean;
begin
  Result := FileExists(ExpandConstant('{app}\code-gpui-bundle.json'));
end;
