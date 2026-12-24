; Inno Setup script for zcel's Windows installer. Build it with
; tools/bundle/windows.sh (or `just installer`), which passes:
;
;   /DAppVersion=<version>   the workspace version, e.g. 0.1.0 or 0.1.0-rc.1
;   /DSourceDir=<dir>        the directory holding the release zcel.exe
;   /DOutputDir=<dir>        where zcel-<version>-windows-<arch>-setup.exe goes
;   /DArch=<arch>            x86_64 or aarch64
;
; The installer is per-user by default, so it needs no administrator
; rights; the first page offers an all-users install instead. zcel joins
; Explorer's "Open with" list for the formats it reads but takes over no
; default, as on macOS, where it registers at rank Alternate.

#ifndef AppVersion
  #error AppVersion must be defined (/DAppVersion=x.y.z)
#endif
#ifndef SourceDir
  #error SourceDir must be defined (/DSourceDir=<dir holding zcel.exe>)
#endif
#ifndef OutputDir
  #define OutputDir "."
#endif
#ifndef Arch
  #define Arch "x86_64"
#endif

; Inno Setup's architecture names. x64compatible also admits Windows 11 on
; arm64, which runs the x86_64 build under emulation.
#if Arch == "aarch64"
  #define ArchAllowed "arm64"
#else
  #define ArchAllowed "x64compatible"
#endif

#define RepoRoot AddBackslash(SourcePath) + "..\.."
#define ProgId "zcel.Workbook"
; Windows version resources take numbers only: 0.1.0-rc.1 becomes 0.1.0.
#define NumericVersion Copy(AppVersion, 1, Pos("-", AppVersion + "-") - 1)

[Setup]
; Never change AppId: Windows uses it to match upgrades and uninstalls.
AppId={{07E2B528-A3F4-4669-9DD1-D87D80E25A2D}
AppName=zcel
AppVersion={#AppVersion}
AppVerName=zcel {#AppVersion}
AppPublisher=zcel contributors
AppPublisherURL=https://zcel.org/
AppSupportURL=https://github.com/RAGTUX-COM/ZCEL/issues
AppUpdatesURL=https://github.com/RAGTUX-COM/ZCEL/releases
VersionInfoVersion={#NumericVersion}
DefaultDirName={autopf}\zcel
DefaultGroupName=zcel
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed={#ArchAllowed}
ArchitecturesInstallIn64BitMode={#ArchAllowed}
ChangesAssociations=yes
CloseApplications=yes
SetupIconFile={#RepoRoot}\assets\icon\zcel.ico
UninstallDisplayIcon={app}\zcel.exe
OutputDir={#OutputDir}
OutputBaseFilename=zcel-{#AppVersion}-windows-{#Arch}-setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\zcel.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#RepoRoot}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#RepoRoot}\CHANGELOG.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#RepoRoot}\LICENSE-APACHE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#RepoRoot}\LICENSE-MIT"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#RepoRoot}\assets\dictionaries\en_US\LICENSE"; DestDir: "{app}"; DestName: "LICENSE-DICTIONARY"; Flags: ignoreversion
Source: "{#RepoRoot}\assets\unicode\LICENSE"; DestDir: "{app}"; DestName: "LICENSE-UNICODE"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\zcel"; Filename: "{app}\zcel.exe"
Name: "{autodesktop}\zcel"; Filename: "{app}\zcel.exe"; Tasks: desktopicon

[Registry]
; HKA is HKCU for a per-user install and HKLM for an all-users one.
; The ProgID Explorer uses to open a file with zcel.
Root: HKA; Subkey: "Software\Classes\{#ProgId}"; ValueType: string; ValueName: ""; ValueData: "Spreadsheet"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\{#ProgId}\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\zcel.exe"",0"
Root: HKA; Subkey: "Software\Classes\{#ProgId}\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\zcel.exe"" ""%1"""
; Describes zcel.exe to "Open with" and Default Apps.
Root: HKA; Subkey: "Software\Classes\Applications\zcel.exe"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "zcel"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\zcel.exe\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\zcel.exe"" ""%1"""
; Each format zcel reads: offered under "Open with", never made the default.
#define Assoc(Ext) \
  'Root: HKA; Subkey: "Software\Classes\' + Ext + '\OpenWithProgids"; ValueType: string; ValueName: "' + ProgId + '"; ValueData: ""; Flags: uninsdeletevalue' + NewLine + \
  'Root: HKA; Subkey: "Software\Classes\Applications\zcel.exe\SupportedTypes"; ValueType: string; ValueName: "' + Ext + '"; ValueData: ""' + NewLine
#emit Assoc(".xlsx")
#emit Assoc(".xlsm")
#emit Assoc(".xltx")
#emit Assoc(".xltm")
#emit Assoc(".xls")
#emit Assoc(".xlsb")
#emit Assoc(".ods")
#emit Assoc(".csv")
#emit Assoc(".tsv")

[Run]
Filename: "{app}\zcel.exe"; Description: "{cm:LaunchProgram,zcel}"; Flags: nowait postinstall skipifsilent
