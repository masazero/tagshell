; TagShell Inno Setup Installer Script (Windows 11 x64) — v0.3.0
#define MyAppName "TagShell"
#define MyAppVersion "0.3.0"
#define MyAppPublisher "TagShell"
#define MyAppURL "https://github.com/masazero/tagshell"
#define MyAppExeName "tagshell.exe"

[Setup]
AppId={{8E5A4F10-9B2C-4D3E-8F1A-110000000099}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
DefaultDirName={localappdata}\TagShell
DefaultGroupName={#MyAppName}
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
SetupIconFile=..\crates\editor-app\assets\tagshell.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
OutputDir=out
OutputBaseFilename=TagShell-Setup-v{#MyAppVersion}-x64
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes

[Languages]
Name: "japanese"; MessagesFile: "compiler:Languages\Japanese.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Files]
Source: "staging\tagshell.exe"; DestDir: "{app}"; Flags: ignoreversion restartreplace uninsrestartdelete
Source: "staging\tagshell_ext.dll"; DestDir: "{app}"; Flags: ignoreversion restartreplace uninsrestartdelete
Source: "staging\TagShellSparse.msix"; DestDir: "{app}"; Flags: ignoreversion
Source: "staging\TagShellDev.cer"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "install.ps1"; DestDir: "{app}"; Flags: ignoreversion
Source: "uninstall.ps1"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\TagShell 設定"; Filename: "{app}\{#MyAppExeName}"; Parameters: "--settings"
Name: "{group}\TagShell ホバープレビューを起動"; Filename: "{app}\{#MyAppExeName}"; Parameters: "--hover-daemon"
Name: "{group}\TagShell アップデートを確認"; Filename: "{app}\{#MyAppExeName}"; Parameters: "--check-update"
Name: "{group}\TagShell をアンインストール"; Filename: "{uninstallexe}"

[Run]
Filename: "{app}\{#MyAppExeName}"; Parameters: "--register"; StatusMsg: "COM シェル拡張を登録しています..."; Flags: runhidden waituntilterminated
Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -Command ""try {{ if (Test-Path '{app}\TagShellDev.cer') {{ Import-Certificate -FilePath '{app}\TagShellDev.cer' -CertStoreLocation 'Cert:\CurrentUser\TrustedPeople' | Out-Null }}; Add-AppxPackage -Path '{app}\TagShellSparse.msix' -ExternalLocation '{app}' }} catch {{ }}"""; StatusMsg: "Windows 11 新右クリックメニューを登録しています..."; Flags: runhidden waituntilterminated
Filename: "{app}\{#MyAppExeName}"; Parameters: "--hover-daemon"; Description: "ジャケット付きホバープレビュー常駐を起動する"; Flags: nowait postinstall skipifsilent
Filename: "{app}\{#MyAppExeName}"; Parameters: "--settings"; Description: "TagShell 設定画面を開く"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -Command ""Get-AppxPackage -Name 'TagShell.ExplorerExtension' -ErrorAction SilentlyContinue | Remove-AppxPackage"""; Flags: runhidden waituntilterminated
Filename: "{app}\{#MyAppExeName}"; Parameters: "--unregister"; Flags: runhidden waituntilterminated
