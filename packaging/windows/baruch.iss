; Inno Setup script for the Baruch Windows installer.
; Build from the repo root after `cargo build --release -p baruch`:
;   iscc /DAppVersion=0.2.0 packaging\windows\baruch.iss
;
; Installs per-user (no admin prompt) so the in-app updater can replace
; baruch.exe in place.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef SourceRoot
  #define SourceRoot "..\.."
#endif
#ifndef OutputDir
  #define OutputDir SourceRoot + "\dist"
#endif

[Setup]
AppId={{425F25C1-7488-4C6A-A015-078A9FA0F314}
AppName=Baruch
AppVersion={#AppVersion}
AppVerName=Baruch {#AppVersion}
AppPublisher=timjonez
AppPublisherURL=https://github.com/timjonez/bible-app
AppSupportURL=https://github.com/timjonez/bible-app/issues
AppUpdatesURL=https://github.com/timjonez/bible-app/releases
DefaultDirName={autopf}\Baruch
DefaultGroupName=Baruch
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile={#SourceRoot}\assets\icons\baruch.ico
UninstallDisplayIcon={app}\baruch.exe
UninstallDisplayName=Baruch
OutputDir={#OutputDir}
OutputBaseFilename=baruch-windows-x86_64-setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceRoot}\target\release\baruch.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceRoot}\data\baruch.sqlite.gz"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Baruch"; Filename: "{app}\baruch.exe"
Name: "{autodesktop}\Baruch"; Filename: "{app}\baruch.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\baruch.exe"; Description: "{cm:LaunchProgram,Baruch}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Leftovers from in-app self-updates. User data in %APPDATA%\baruch is kept.
Type: files; Name: "{app}\baruch.exe.old"
Type: files; Name: "{app}\baruch.exe.update.gz"
Type: files; Name: "{app}\baruch.exe.update.new"
