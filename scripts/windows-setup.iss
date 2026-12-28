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
AppCopyright=Copyright (c) 2026, CGQAQ. BSD 3-Clause License
VersionInfoVersion={#Version}
; For one user, so that Windows does not ask for an administrator.
PrivilegesRequired=lowest
DefaultDirName={autopf}\{#Name}
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
; Programs that run hear about the new PATH, and Explorer about the file types.
ChangesEnvironment=yes
ChangesAssociations=yes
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
Name: addcontextmenufiles; Description: "Add ""Open with {#Name}"" to the menu of files in Explorer"; GroupDescription: "Other:"; Flags: unchecked
Name: addcontextmenufolders; Description: "Add ""Open with {#Name}"" to the menu of folders in Explorer"; GroupDescription: "Other:"; Flags: unchecked
Name: associatewithfiles; Description: "Offer {#Name} in ""Open with"" for the file types that it knows"; GroupDescription: "Other:"; Check: IsOffered
Name: addtopath; Description: "Add the command ""code-gpui"" to PATH, for terminals that you open later"; GroupDescription: "Other:"; Check: IsOffered

[InstallDelete]
; Files that a new version does not have any more.
Type: filesandordirs; Name: "{app}\Resources"; Check: IsUpdate

[Files]
Source: "{#Folder}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs
; A folder of its own for PATH. The one of the program has a Node.js too.
Source: "windows-command\*"; DestDir: "{app}\command"; Flags: ignoreversion

[Registry]
; Links that start with code-gpui: open here. The app asks before it does something.
Root: HKCU; Subkey: "Software\Classes\code-gpui"; ValueType: string; ValueName: ""; ValueData: "URL:{#Name}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\code-gpui"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\code-gpui\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\{#Start},0"
Root: HKCU; Subkey: "Software\Classes\code-gpui\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#Start}"" --open-url -- ""%1"""
; What "Open with" calls the program.
Root: HKCU; Subkey: "Software\Classes\Applications"; ValueType: none; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\Applications\code-gpui-window.exe"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "{#Name}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Applications\code-gpui-window.exe\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\{#Start},0"
Root: HKCU; Subkey: "Software\Classes\Applications\code-gpui-window.exe\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#Start}"" ""%1"""
; The menus of files, of folders, of the empty space in a folder, and of drives.
; The uninstaller goes from the last line to the first. The lines without a
; value take out the keys that are left, if nobody else uses them.
Root: HKCU; Subkey: "Software\Classes\*"; ValueType: none; Tasks: addcontextmenufiles; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\*\shell"; ValueType: none; Tasks: addcontextmenufiles; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\*\shell\CodeGPUI"; ValueType: string; ValueName: ""; ValueData: "Open with {#Name}"; Tasks: addcontextmenufiles; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\*\shell\CodeGPUI"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\{#Start}"; Tasks: addcontextmenufiles
Root: HKCU; Subkey: "Software\Classes\*\shell\CodeGPUI\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#Start}"" ""%1"""; Tasks: addcontextmenufiles
Root: HKCU; Subkey: "Software\Classes\Directory"; ValueType: none; Tasks: addcontextmenufolders; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\Directory\shell"; ValueType: none; Tasks: addcontextmenufolders; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\Directory\Background"; ValueType: none; Tasks: addcontextmenufolders; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell"; ValueType: none; Tasks: addcontextmenufolders; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\Drive"; ValueType: none; Tasks: addcontextmenufolders; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\Drive\shell"; ValueType: none; Tasks: addcontextmenufolders; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\Directory\shell\CodeGPUI"; ValueType: string; ValueName: ""; ValueData: "Open with {#Name}"; Tasks: addcontextmenufolders; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Directory\shell\CodeGPUI"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\{#Start}"; Tasks: addcontextmenufolders
Root: HKCU; Subkey: "Software\Classes\Directory\shell\CodeGPUI\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#Start}"" ""%V"""; Tasks: addcontextmenufolders
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\CodeGPUI"; ValueType: string; ValueName: ""; ValueData: "Open with {#Name}"; Tasks: addcontextmenufolders; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\CodeGPUI"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\{#Start}"; Tasks: addcontextmenufolders
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\CodeGPUI\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#Start}"" ""%V"""; Tasks: addcontextmenufolders
Root: HKCU; Subkey: "Software\Classes\Drive\shell\CodeGPUI"; ValueType: string; ValueName: ""; ValueData: "Open with {#Name}"; Tasks: addcontextmenufolders; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Drive\shell\CodeGPUI"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\{#Start}"; Tasks: addcontextmenufolders
Root: HKCU; Subkey: "Software\Classes\Drive\shell\CodeGPUI\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#Start}"" ""%V"""; Tasks: addcontextmenufolders
Root: HKCU; Subkey: "Environment"; ValueType: expandsz; ValueName: "Path"; ValueData: "{code:AddToPath|{app}\command}"; Tasks: addtopath; Check: NeedsAddToPath(ExpandConstant('{app}\command'))
; scripts/package-setup.mjs writes these lines from scripts/file-types.mjs.
#include "..\dist\file-types.iss"

[Icons]
Name: "{autoprograms}\{#Name}"; Filename: "{app}\{#Start}"; WorkingDir: "{%USERPROFILE}"; AppUserModelID: "CodeGPUI.Editor"
Name: "{autodesktop}\{#Name}"; Filename: "{app}\{#Start}"; WorkingDir: "{%USERPROFILE}"; AppUserModelID: "CodeGPUI.Editor"; Tasks: desktopicon

[Run]
Filename: "{app}\{#Start}"; WorkingDir: "{%USERPROFILE}"; Description: "{cm:LaunchProgram,{#Name}}"; Flags: nowait postinstall skipifsilent
; An update works without questions, and the app comes back by itself.
Filename: "{app}\{#Start}"; WorkingDir: "{%USERPROFILE}"; Flags: nowait; Check: IsRestart

[Code]
{ Another folder can have a folder "Resources" that is not ours. }
function IsUpdate: Boolean;
begin
  Result := FileExists(ExpandConstant('{app}\code-gpui-bundle.json'));
end;

{ The app has downloaded this and runs it with /SILENT /UPDATE=1. }
function IsRestart: Boolean;
begin
  Result := WizardSilent and (ExpandConstant('{param:update|0}') = '1');
end;

{ The app holds a mutex with this name until it is gone. Files that are still
  in use after half a minute are a matter for CloseApplications. }
function InitializeSetup: Boolean;
var
  Name: String;
  Turns: Integer;
begin
  Name := ExpandConstant('{param:waitfor|}');
  Turns := 120;
  while (Name <> '') and (Turns > 0) and CheckForMutexes(Name) do
  begin
    Sleep(250);
    Turns := Turns - 1;
  end;
  Result := True;
end;

{ An update of the app comes without questions. It must not start with
  something that this user could never refuse. }
function IsOffered: Boolean;
var
  Key, Taken, Refused: String;
begin
  Key := 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{7B1C7C0E-6A0B-4E0B-9C55-2C1E5B7A9D41}_is1';
  Taken := '';
  Refused := '';
  RegQueryStringValue(HKCU, Key, 'Inno Setup: Selected Tasks', Taken);
  RegQueryStringValue(HKCU, Key, 'Inno Setup: Deselected Tasks', Refused);
  Result := (Pos('addtopath', Taken + Refused) > 0) or not IsRestart;
end;

function NeedsAddToPath(Folder: String): Boolean;
var
  Path: String;
begin
  Result := True;
  if RegQueryStringValue(HKCU, 'Environment', 'Path', Path) then
    Result := Pos(';' + Folder + ';', ';' + Path + ';') = 0;
end;

function AddToPath(Folder: String): String;
var
  Path: String;
begin
  Path := '';
  RegQueryStringValue(HKCU, 'Environment', 'Path', Path);
  if (Length(Path) > 0) and (Path[Length(Path)] <> ';') then
    Path := Path + ';';
  Result := Path + Folder;
end;

{ Only our own folder leaves PATH. The rest stays as it is. }
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Path, Folder: String;
  Place: Integer;
begin
  if CurUninstallStep <> usUninstall then
    exit;
  if not RegQueryStringValue(HKCU, 'Environment', 'Path', Path) then
    exit;
  Folder := ExpandConstant('{app}\command');
  Path := ';' + Path + ';';
  Place := Pos(';' + Folder + ';', Path);
  if Place = 0 then
    exit;
  Delete(Path, Place, Length(Folder) + 1);
  Delete(Path, 1, 1);
  if Length(Path) > 0 then
    Delete(Path, Length(Path), 1);
  RegWriteExpandStringValue(HKCU, 'Environment', 'Path', Path);
end;
