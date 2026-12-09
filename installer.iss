; Instalador de Windows (Inno Setup 6) de Cortar PDF 2027.
;
; La version NO se escribe aqui: la inyecta build_instalador.ps1 desde
; Cargo.toml (fuente unica de verdad):
;     iscc /DAppVersion=2.0.0 "/DAppTitle=Cortar PDF 2027 2.0.0" ^
;          /DOutputName=Cortar_PDF_2027_2.0.0_Win_x64_Installer installer.iss
;
; Requiere "Cortar PDF 2027.exe" en la raiz (build.ps1 / cargo build --release).
;
; AppId fijo: permite actualizar sobre la version anterior y que el
; desinstalador sea el mismo entre versiones. NO cambiar.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef AppTitle
  #define AppTitle "Cortar PDF 2027"
#endif
#ifndef OutputName
  #define OutputName "Cortar_PDF_2027_Win_x64_Installer"
#endif

#define AppName "Cortar PDF 2027"
#define AppExe "Cortar PDF 2027.exe"

[Setup]
AppId={{160402C0-3C06-4FCF-BB48-7FE5B863E82B}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppTitle}
AppPublisher=JAPR
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
OutputDir=dist-installers
OutputBaseFilename={#OutputName}
SetupIconFile=icono.ico
UninstallDisplayIcon={app}\{#AppExe}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
; Instala en C:\Archivos de programa (pide permisos de administrador).
PrivilegesRequired=admin
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
; La app no guarda preferencias; el resultado del corte se escribe en el
; Escritorio (%USERPROFILE%\Desktop). Cierra la app si estuviera abierta.
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "Cortar PDF 2027.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"
; Alias en el Escritorio (marcado por defecto en la pantalla de tareas).
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
