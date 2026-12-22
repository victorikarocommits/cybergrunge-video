; cybergrunge video — instalador Windows (Inno Setup, v0.39.12)
; ======================================================
; Gera o CybergrungeVideo-Setup-v0.39.12.exe: assistente de instalação,
; pasta padrão Program Files\cybergrunge-video, atalhos no Menu Iniciar
; e na Área de Trabalho (todos os usuários), e desinstalador (Painel de Controle).
; O instalador pede administrador (UAC) no começo — ninguém precisa
; clicar com botão direito > "executar como administrador" pra instalar
; em Program Files ou outro disco. O app roda como usuário comum:
; prefs/autosave/FFmpeg vão pra %LOCALAPPDATA%\cybergrunge-video e o
; atualizador pede UAC sozinho pra trocar o .exe.
;
; COMO GERAR O SETUP.EXE (no Windows):
;   1. Instale o Inno Setup 6 (https://jrsoftware.org/isdl.php).
;   2. Compile o app: cargo build --release
;      (gera target\release\cybergrunge-video.exe e cybergrunge-video-updater.exe).
;   3. Abra este arquivo no Inno Setup Compiler e clique em Build >
;      Compile (ou rode: iscc cybergrunge-setup.iss).
;   4. O instalador sai em installer\CybergrungeVideo-Setup-v0.39.12.exe.
;
; O instalador é PARA USAR o app (não instala o código-fonte). Para
; compilar/desenvolver, use o zip cybergrunge-video-v0.38-windows.zip, que
; traz Cargo.toml + todos os src/*.rs.
;
; Os arquivos de origem abaixo são relativos à pasta deste .iss
; (a raiz do projeto). O SetupIconFile usa o ícone oficial do app
; (assets\icon.ico) — o mesmo do .exe e da janela.

#define MyAppName "cybergrunge video"
#define MyAppVersion "0.39.12"
#define MyAppVersionInfo "0.39.4"
#define MyAppPublisher "Victor Ícaro"
#define MyAppURL "https://github.com/victorikarocommits/cybergrunge-video"
#define MyAppExeName "cybergrunge-video.exe"

[Setup]
AppId={{B7E2A91C-3D4F-4A6B-9C1E-5F8D2A7B3C40}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
VersionInfoVersion={#MyAppVersionInfo}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}
AppUpdatesURL={#MyAppURL}
DefaultDirName={autopf}\cybergrunge-video
DefaultGroupName=cybergrunge video
DisableProgramGroupPage=yes
LicenseFile=README.md
; Ícone do Setup e do desinstalador (o ícone oficial do app).
SetupIconFile=assets\icon.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
; O instalador sai na pasta installer\ (ao lado do projeto).
OutputDir=installer
OutputBaseFilename=CybergrungeVideo-Setup-v0.39.12
Compression=lzma
SolidCompression=yes
WizardStyle=modern
; 64 bits (o .exe é x86_64).
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
; Mostra a versão na tela do assistente.
VersionInfoDescription=cybergrunge video v0.39.12 — editor de vídeo cyber grunge

[Languages]
Name: "brazilianportuguese"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
; O app e o atualizador (o atualizador tem que andar junto do .exe,
; senão o "Atualizar agora" não funciona).
Source: "target\release\cybergrunge-video.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "target\release\cybergrunge-video-updater.exe"; DestDir: "{app}"; Flags: ignoreversion
; Documentação e ícone (o ícone também fica disponível p/ trocar).
Source: "README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "assets\icon.ico"; DestDir: "{app}\assets"; Flags: ignoreversion
; NÃO instala o código-fonte: o Setup é para usar o app.

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\{#MyAppExeName}"
Name: "{group}\{cm:UninstallProgram,{#MyAppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Registry]
; Tira a marca "executar como administrador" (RUNASADMIN) anterior:
; com ela o app abre elevado e o Windows bloqueia arrastar arquivo.
Root: HKLM; Subkey: "Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers"; ValueName: "{app}\{#MyAppExeName}"; Flags: deletevalue
Root: HKCU; Subkey: "Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers"; ValueName: "{app}\{#MyAppExeName}"; Flags: deletevalue

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent runasoriginaluser

[UninstallDelete]
Type: filesandordirs; Name: "{app}\bin"
Type: files; Name: "{app}\cybergrunge-video.exe.bak"
Type: files; Name: "{app}\cybergrunge-video-updater.exe.new"
Type: files; Name: "{app}\cybergrunge-video-updater.exe.old"
Type: filesandordirs; Name: "{app}\.cgv-update-cache"

