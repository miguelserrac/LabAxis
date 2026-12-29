; Instalador de LabAxis (Inno Setup 6)
; ISCC.exe /DAppVersion=0.1.0 installer\LabAxis.iss

#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif
#define AppName "LabAxis"
#define AppPublisher "Miguel Serra Cortés"
#define AppURL "https://github.com/miguelserrac/LabAxis"

[Setup]
AppId={{87A64507-39EA-4660-B550-DEF4F0F60694}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppURL}
AppSupportURL={#AppURL}/issues
AppUpdatesURL={#AppURL}/releases
AppCopyright=Copyright (c) 2026 Miguel Serra Cortés
VersionInfoCompany={#AppPublisher}
VersionInfoCopyright=Copyright (c) 2026 Miguel Serra Cortés
VersionInfoDescription=LabAxis Setup
VersionInfoProductName={#AppName}
VersionInfoProductTextVersion={#AppVersion}
DefaultDirName={autopf}\LabAxis
DefaultGroupName=LabAxis
DisableProgramGroupPage=yes
LicenseFile=..\LICENSE
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\LabAxis.exe
UninstallDisplayName={#AppName}
OutputDir=..\dist
OutputBaseFilename=LabAxis-Setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
PrivilegesRequired=admin
PrivilegesRequiredOverridesAllowed=dialog commandline
ChangesAssociations=yes
CloseApplications=yes

[Languages]
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
spanish.ProjectFile=Proyecto de LabAxis
english.ProjectFile=LabAxis project

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\dist\LabAxis.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\labaxis-mcp.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\licenses.txt"; DestDir: "{app}"; DestName: "LICENCIAS-TERCEROS.txt"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\LabAxis"; Filename: "{app}\LabAxis.exe"
Name: "{autodesktop}\LabAxis"; Filename: "{app}\LabAxis.exe"; Tasks: desktopicon

[Registry]
Root: HKA; Subkey: "Software\Classes\.labaxis"; ValueType: string; ValueData: "LabAxis.Project"; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.labaxis\OpenWithProgids"; ValueType: string; ValueName: "LabAxis.Project"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\LabAxis.Project"; ValueType: string; ValueData: "{cm:ProjectFile}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\LabAxis.Project\DefaultIcon"; ValueType: string; ValueData: "{app}\LabAxis.exe,0"
Root: HKA; Subkey: "Software\Classes\LabAxis.Project\shell\open\command"; ValueType: string; ValueData: """{app}\LabAxis.exe"" ""%1"""

[Run]
Filename: "{app}\LabAxis.exe"; Description: "{cm:LaunchProgram,LabAxis}"; Flags: nowait postinstall skipifsilent
