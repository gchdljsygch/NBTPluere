#ifndef MyAppVersion
  #error MyAppVersion must be set by cargo xtask dist (/DMyAppVersion=x.y.z)
#endif

#ifndef MyAppBinaryDir
  #define MyAppBinaryDir "..\target\release"
#endif

#ifndef MyAppOutputDir
  #define MyAppOutputDir "..\dist"
#endif

#define MyAppName "NBTPluere"
#define MyAppPublisher "NBTPluere contributors"
#define MyAppExeName "nbtpluere.exe"

[Setup]
; Keep this AppId stable across releases so Setup recognizes and upgrades an
; existing installation instead of installing a second copy side by side.
AppId={{A363121C-019A-4308-AA3B-8EFD19826AED}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
VersionInfoVersion={#MyAppVersion}
VersionInfoCompany={#MyAppPublisher}
VersionInfoDescription={#MyAppName} Windows x64 installer
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
UsePreviousAppDir=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
LicenseFile=..\LICENSE.txt
OutputDir={#MyAppOutputDir}
OutputBaseFilename=NBTPluere-{#MyAppVersion}-win64-setup
SetupIconFile=NBTPluere.ico
UninstallDisplayIcon={app}\NBTPluere.ico
UninstallDisplayName={#MyAppName} {#MyAppVersion}
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
DisableProgramGroupPage=yes
CloseApplications=yes
RestartApplications=no
ChangesAssociations=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "chinesesimplified"; MessagesFile: "Languages\ChineseSimplified.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: checkedonce

[Files]
Source: "{#MyAppBinaryDir}\nbtpluere.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#MyAppBinaryDir}\nbtutil.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "NBTPluere.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE-MIT.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\*"; DestDir: "{app}\docs"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\NBTPluere.ico"
Name: "{group}\Uninstall {#MyAppName}"; Filename: "{uninstallexe}"; IconFilename: "{app}\NBTPluere.ico"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\NBTPluere.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#MyAppName}}"; Flags: nowait postinstall skipifsilent
