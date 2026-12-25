#ifndef AppVersion
  #error AppVersion must be defined via /DAppVersion=...
#endif
#ifndef StageDir
  #error StageDir must be defined via /DStageDir=...
#endif
#ifndef OutputDir
  #error OutputDir must be defined via /DOutputDir=...
#endif

[Setup]
AppId={{B4E7C1F2-9D6A-4E83-A1C5-7F2B8E3D9A04}}
AppName=mivio (Debug)
AppVersion={#AppVersion}
AppVerName=mivio {#AppVersion} (Debug)
AppPublisher=minetan1229
AppPublisherURL=https://github.com/minetan1229/mivio
AppSupportURL=https://github.com/minetan1229/mivio/issues
AppUpdatesURL=https://github.com/minetan1229/mivio/releases
DefaultDirName={autopf}\mivio
DefaultGroupName=mivio
AllowNoIcons=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=commandline dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#OutputDir}
OutputBaseFilename=mivio-windows-x64-debug-setup
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
LicenseFile={#StageDir}\LICENSE
SetupIconFile=..\assets\mivio.ico
UninstallDisplayIcon={app}\mivio.exe
UninstallDisplayName=mivio
AppMutex=mivio_app_mutex
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "japanese"; MessagesFile: "compiler:Languages\Japanese.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#StageDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\mivio"; Filename: "{app}\mivio.exe"
Name: "{autoprograms}\mivio (Debug)"; Filename: "{app}\mivio-debug.exe"
Name: "{autodesktop}\mivio (Debug)"; Filename: "{app}\mivio-debug.exe"; Tasks: desktopicon

[UninstallDelete]
Type: filesandordirs; Name: "{userappdata}\mivio"
Type: filesandordirs; Name: "{localappdata}\mivio"

[Run]
Filename: "{app}\mivio-debug.exe"; Description: "{cm:LaunchProgram,mivio (Debug)}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\mivio-debug.exe"; Flags: nowait skipifnotsilent
