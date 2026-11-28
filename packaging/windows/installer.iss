; Instalador de Windows (Inno Setup 6). Se compila desde la raíz del repositorio:
;   iscc /DAppVersion=1.0.1 /DOutputName=OneDrive-Downloader-1.0.1-windows-x86_64-setup packaging\windows\installer.iss
; Espera target\release\onedrive-copier.exe y rclone.exe en la raíz.

#ifndef AppVersion
  #define AppVersion "dev"
#endif
#ifndef OutputName
  #define OutputName "OneDrive-Downloader-setup"
#endif

#define AppName "Copiar de OneDrive"
#define AppExe "onedrive-copier.exe"

[Setup]
AppId={{6F1C2B7E-4A3D-4E8B-9C1F-2D5A7B9E0C41}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=adgllorente
AppPublisherURL=https://github.com/adgllorente/onedrive-downloader
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
; Instalación por usuario (sin pedir permisos de administrador); el usuario puede elegir instalar para todos.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SourceDir=..\..
OutputDir=dist
OutputBaseFilename={#OutputName}
SetupIconFile=assets\icon.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes

[Languages]
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "rclone.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{group}\{cm:UninstallProgram,{#AppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
