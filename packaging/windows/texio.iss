; Inno Setup script for texio. Expects the windeployqt output in dist\ (see release.yml):
;   iscc /DAppVersion=0.1.0 packaging\windows\texio.iss
#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif

[Setup]
AppId={{6F3E6C8A-2B6D-4C1B-9E4A-7A5D2C1F0B11}
AppName=texio
AppVersion={#AppVersion}
AppPublisher=texio contributors
AppPublisherURL=https://github.com/jakld/texio
DefaultDirName={autopf}\texio
DefaultGroupName=texio
DisableProgramGroupPage=yes
LicenseFile=..\..\LICENSE
OutputDir=..\..\build
OutputBaseFilename=texio-{#AppVersion}-setup
SetupIconFile=..\..\assets\logo\texio.ico
UninstallDisplayIcon={app}\texio.exe
Compression=lzma2
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequiredOverridesAllowed=dialog
WizardStyle=modern
ChangesAssociations=yes

[Files]
Source: "..\..\dist\*"; DestDir: "{app}"; Flags: recursesubdirs ignoreversion
Source: "..\..\assets\logo\texio.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\..\third_party\README.md"; DestDir: "{app}\licenses"; DestName: "THIRD_PARTY.md"; Flags: ignoreversion
Source: "..\..\assets\fonts\OFL.txt"; DestDir: "{app}\licenses"; DestName: "OFL-fonts.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\texio"; Filename: "{app}\texio.exe"; IconFilename: "{app}\texio.ico"
Name: "{autodesktop}\texio"; Filename: "{app}\texio.exe"; IconFilename: "{app}\texio.ico"; Tasks: desktopicon

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "assoctex"; Description: "Open .tex files with texio"; GroupDescription: "File associations:"; Flags: unchecked

[Registry]
Root: HKA; Subkey: "Software\Classes\.tex\OpenWithProgids"; ValueType: string; ValueName: "texio.tex"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoctex
Root: HKA; Subkey: "Software\Classes\texio.tex"; ValueType: string; ValueName: ""; ValueData: "LaTeX document"; Flags: uninsdeletekey; Tasks: assoctex
Root: HKA; Subkey: "Software\Classes\texio.tex\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\texio.ico"; Tasks: assoctex
Root: HKA; Subkey: "Software\Classes\texio.tex\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\texio.exe"" ""%1"""; Tasks: assoctex

[Run]
Filename: "{app}\texio.exe"; Description: "{cm:LaunchProgram,texio}"; Flags: nowait postinstall skipifsilent
