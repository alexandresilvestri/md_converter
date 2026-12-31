#ifndef AppVersion
  #error Pass /DAppVersion=<version>
#endif

[Setup]
AppId={{E3F2CCE8-AC67-4913-AA9D-36CB5180C814}
AppName=MD Converter
AppVersion={#AppVersion}
AppPublisher=Alexandre Silvestri
AppPublisherURL=https://github.com/alexandresilvestri/md_converter
VersionInfoVersion={#AppVersion}
DefaultDirName={autopf}\MD Converter
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=MD-Converter-Setup-{#AppVersion}
SetupIconFile=..\rust\app\assets\icon.ico
UninstallDisplayIcon={app}\MD Converter.exe
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "ptbr"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\rust\target\release\md-converter.exe"; DestDir: "{app}"; DestName: "MD Converter.exe"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\MD Converter"; Filename: "{app}\MD Converter.exe"
Name: "{autodesktop}\MD Converter"; Filename: "{app}\MD Converter.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\MD Converter.exe"; Description: "{cm:LaunchProgram,MD Converter}"; Flags: nowait postinstall skipifsilent
