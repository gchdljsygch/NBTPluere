#ifndef MyAppVersion
  #error MyAppVersion must be set by cargo xtask dist (/DMyAppVersion=x.y.z)
#endif

#ifndef MyAppBinaryDir
  #define MyAppBinaryDir "..\target\release"
#endif

#ifndef MyAppOutputDir
  #define MyAppOutputDir "..\dist"
#endif

#define MyAppName "NBTExplorer"
#define MyAppPublisher "NBTExplorer contributors"
#define MyAppURL "https://github.com/jaquadro/NBTExplorer"
#define MyAppExeName "nbtexplorer.exe"

[Setup]
; Keep this AppId stable across releases so Setup recognizes and upgrades an
; existing installation instead of installing a second copy side by side.
AppId={{7F59E70A-BA97-4E58-A9F5-0B6C9C22D8A4}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}/issues
AppUpdatesURL={#MyAppURL}/releases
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
OutputBaseFilename=NBTExplorer-{#MyAppVersion}-win64-setup
SetupIconFile=NBTExplorer.ico
UninstallDisplayIcon={app}\NBTExplorer.ico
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
Source: "{#MyAppBinaryDir}\nbtexplorer.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#MyAppBinaryDir}\nbtutil.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "NBTExplorer.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\*"; DestDir: "{app}\docs"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\NBTExplorer.ico"
Name: "{group}\Uninstall {#MyAppName}"; Filename: "{uninstallexe}"; IconFilename: "{app}\NBTExplorer.ico"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\NBTExplorer.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#MyAppName}}"; Flags: nowait postinstall skipifsilent
