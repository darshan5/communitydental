; Inno Setup script for the Windows x64 installer. Built by .github/workflows/release.yml:
;   iscc /DAppVersion=0.1.0 installer\communitydental.iss
#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif

[Setup]
AppId={{6B1E2C47-3F0A-4C55-9E2B-7D3A1C9B4E21}
AppName=Community Dental
AppVersion={#AppVersion}
AppPublisher=Community Dental contributors
AppPublisherURL=https://github.com/darshan5/communitydental
DefaultDirName={autopf}\Community Dental
DefaultGroupName=Community Dental
LicenseFile=..\LICENSE
InfoBeforeFile=..\NOTICE
OutputDir=..\dist
OutputBaseFilename=CommunityDental-Setup-x64
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
PrivilegesRequiredOverridesAllowed=dialog
UninstallDisplayIcon={app}\community-dental.exe

[Files]
Source: "..\target\release\community-dental.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"
Source: "..\LICENSE-GPL-2.0.txt"; DestDir: "{app}"
Source: "..\LICENSE-GPL-3.0.txt"; DestDir: "{app}"
Source: "..\NOTICE"; DestDir: "{app}"; DestName: "NOTICE.txt"
Source: "..\README.md"; DestDir: "{app}"
Source: "..\REMAINING.md"; DestDir: "{app}"

[Icons]
Name: "{group}\Community Dental"; Filename: "{app}\community-dental.exe"
Name: "{group}\Uninstall Community Dental"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Community Dental"; Filename: "{app}\community-dental.exe"; Tasks: desktopicon

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Run]
Filename: "{app}\community-dental.exe"; Description: "{cm:LaunchProgram,Community Dental}"; Flags: nowait postinstall skipifsilent
