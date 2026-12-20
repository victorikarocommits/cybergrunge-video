; cybergrunge video — instalador Windows (Inno Setup, v2.0.01)
; ======================================================
; Gera o CybergrungeVideo-Setup-v2.0.01.exe: assistente de instalação,
; pasta padrão %LOCALAPPDATA%\Programs\cybergrunge-video (sem admin), atalhos no Menu Iniciar
; e na Área de Trabalho, e desinstalador (Painel de Controle).
;
; COMO GERAR O SETUP.EXE (no Windows):
;   1. Instale o Inno Setup 6 (https://jrsoftware.org/isdl.php).
;   2. Compile o app: cargo build --release
;      (gera target\release\cybergrunge-video.exe e cybergrunge-video-updater.exe).
;   3. Abra este arquivo no Inno Setup Compiler e clique em Build >
;      Compile (ou rode: iscc cybergrunge-setup.iss).
;   4. O instalador sai em installer\CybergrungeVideo-Setup-v2.0.01.exe.
;
; O instalador é PARA USAR o app (não instala o código-fonte). Para
; compilar/desenvolver, use o zip cybergrunge-video-v2.0.01-windows.zip, que
; traz Cargo.toml + todos os src/*.rs.
;
; Os arquivos de origem abaixo são relativos à pasta deste .iss
; (a raiz do projeto). O SetupIconFile usa o ícone oficial do app
; (assets\icon.ico) — o mesmo do .exe e da janela.

#define MyAppName "cybergrunge video"
#define MyAppVersion "2.0.01"
#define MyAppVersionInfo "2.0.1.0"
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
DefaultDirName={localappdata}\Programs\cybergrunge-video
DefaultGroupName=cybergrunge video
DisableProgramGroupPage=yes
LicenseFile=README.md
; Ícone do Setup e do desinstalador (o ícone oficial do app).
SetupIconFile=assets\icon.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
; O instalador sai na pasta installer\ (ao lado do projeto).
OutputDir=installer
OutputBaseFilename=CybergrungeVideo-Setup-v2.0.01
Compression=lzma
SolidCompression=yes
WizardStyle=modern
; 64 bits (o .exe é x86_64).
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
; Mostra a versão na tela do assistente.
VersionInfoDescription=cybergrunge video v2.0.01 — editor de vídeo cyber grunge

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

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: filesandordirs; Name: "{app}\bin"
Type: files; Name: "{app}\cybergrunge-video.exe.bak"
Type: files; Name: "{app}\cybergrunge-video-updater.exe.new"

[Code]
// Mesma trava do NSIS: Program Files sem admin quebra a atualização
// automática e o download do FFmpeg — avisa antes de instalar.
function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  if CurPageID = wpSelectDir then
  begin
    if Pos('Program Files', WizardDirValue) > 0 then
    begin
      MsgBox('Não instala em Program Files: sem admin o app não consegue se atualizar sozinho nem baixar o FFmpeg.' + #13#10 + #13#10 +
        'Deixa a pasta padrão (AppData) ou escolhe uma pasta tua, fora do Program Files.',
        mbError, MB_OK);
      Result := False;
    end;
  end;
end;
