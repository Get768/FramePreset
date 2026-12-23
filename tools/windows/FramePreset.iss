#ifndef AppBuildVersion
  #error AppBuildVersion is required.
#endif
#ifndef AppPayload
  #error AppPayload is required.
#endif
#ifndef InstallerOutput
  #error InstallerOutput is required.
#endif
#ifndef RepoHome
  #define RepoHome "https://github.com/Get768/FramePreset"
#endif

[Setup]
AppId={{ACE78D58-7184-4B6D-B71B-B731D376FD99}
AppName=FramePreset
AppVersion={#AppBuildVersion}
VersionInfoVersion={#AppBuildVersion}
VersionInfoCompany=Get768
VersionInfoDescription=FramePreset Setup
AppPublisher=Get768
AppPublisherURL={#RepoHome}
AppSupportURL={#RepoHome}/issues
AppUpdatesURL={#RepoHome}/releases
DefaultDirName={localappdata}\Programs\FramePreset
DefaultGroupName=FramePreset
UsePreviousAppDir=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\FramePreset.exe
UninstallDisplayName=FramePreset
OutputDir={#InstallerOutput}
OutputBaseFilename=FramePreset-{#AppBuildVersion}-Windows-x64-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=no
RestartApplications=no
SetupMutex=FramePresetInstallerMutex
AppMutex=Local\FramePresetDesktopMutex
LicenseFile={#AppPayload}\LICENSE.txt
#ifdef AppSetupIcon
SetupIconFile={#AppSetupIcon}
#endif

[Files]
Source: "{#AppPayload}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\FramePreset"; Filename: "{app}\FramePreset.exe"; WorkingDir: "{app}"

[Run]
Filename: "{app}\FramePreset.exe"; Description: "Start FramePreset"; Flags: nowait postinstall skipifsilent unchecked
