#ifndef AppBuildVersion
  #error AppBuildVersion is required.
#endif
#ifndef AppPayload
  #error AppPayload is required.
#endif
#ifndef InstallerOutput
  #error InstallerOutput is required.
#endif

[Setup]
AppId={{1EEF16F5-A058-4A81-8315-7B7B31E57010}
AppName=FramePreset Rust Preview
AppVersion={#AppBuildVersion}
AppPublisher=Get768
AppPublisherURL=https://github.com/Get768/FramePreset
AppSupportURL=https://github.com/Get768/FramePreset/issues
VersionInfoVersion={#AppBuildVersion}
VersionInfoCompany=Get768
VersionInfoDescription=FramePreset Rust Preview Setup
DefaultDirName={localappdata}\Programs\FramePreset Rust Preview
DefaultGroupName=FramePreset Rust Preview
PrivilegesRequired=lowest
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0.17763
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\FramePreset.exe
UninstallDisplayName=FramePreset Rust Preview
OutputDir={#InstallerOutput}
OutputBaseFilename=FramePreset-{#AppBuildVersion}-RustPreview-Windows-x64-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=no
RestartApplications=no
SetupMutex=FramePresetRustPreviewInstallerMutex
LicenseFile={#AppPayload}\LICENSE.txt

[Files]
Source: "{#AppPayload}\FramePreset.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#AppPayload}\LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#AppPayload}\Third-party notices\*.txt"; DestDir: "{app}\Third-party notices"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\FramePreset Rust Preview"; Filename: "{app}\FramePreset.exe"; WorkingDir: "{app}"

[Run]
Filename: "{app}\FramePreset.exe"; Description: "Start FramePreset Rust Preview"; Flags: nowait postinstall skipifsilent unchecked
