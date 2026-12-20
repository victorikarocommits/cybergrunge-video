; cybergrunge video — instalador Windows (NSIS, v2.0.01)
; ======================================================
; Gera o CybergrungeVideo-Setup-v2.0.01.exe: assistente de instalação,
; pasta padrão %LOCALAPPDATA%\Programs\cybergrunge-video, atalhos no Menu Iniciar
; e na Área de Trabalho, e desinstalador (Painel de Controle).
;
; Este script é a alternativa ao Inno Setup (cybergrunge-setup.iss):
; ele compila no Linux com o makensis, então o Setup.exe pode ser
; gerado aqui mesmo. Os dois instaladores instalam a mesma coisa.
;
; COMO GERAR O SETUP.EXE (no Linux, onde o makensis está instalado):
;   1. Compile o app p/ Windows: cargo build --release --target x86_64-pc-windows-gnu
;      (gera target\x86_64-pc-windows-gnu\release\cybergrunge-video.exe e cybergrunge-video-updater.exe)
;   2. Rode: makensis cybergrunge-setup.nsi
;   3. O instalador sai em installer\CybergrungeVideo-Setup-v2.0.01.exe
;
; Instala na pasta do usuário (sem pedir admin), igual ao VS Code:
; é o que permite a atualização automática trocar o .exe sozinha e
; o app baixar o FFmpeg pra própria pasta na primeira vez.
;
; O instalador é PARA USAR o app (não instala o código-fonte). Para
; compilar/desenvolver, use o zip cybergrunge-video-v2.0.01-windows.zip, que
; traz Cargo.toml + todos os src/*.rs.

!define APP_NAME "cybergrunge video"
!define APP_VERSION "2.0.01"
!define APP_PUBLISHER "Victor Ícaro"
!define APP_URL "https://github.com/victorikarocommits/cybergrunge-video"
!define APP_EXE "cybergrunge-video.exe"

; --- Interface moderna (assistente) ---
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "StrFunc.nsh"
${StrStr}

Name "${APP_NAME} v${APP_VERSION}"
OutFile "installer\CybergrungeVideo-Setup-v2.0.01.exe"
InstallDir "$LOCALAPPDATA\Programs\cybergrunge-video"
InstallDirRegKey HKCU "Software\cybergrunge-video" "InstallDir"
RequestExecutionLevel user
ShowInstDetails show
ShowUninstDetails show
; Ícone do Setup, do desinstalador e dos atalhos (o ícone oficial).
Icon "assets\icon.ico"
UninstallIcon "assets\icon.ico"

; Páginas do assistente: boas-vindas, pasta, atalhos, instalar, fim.
!define MUI_WELCOMEPAGE_TITLE "Bem-vindo ao instalador do ${APP_NAME} v${APP_VERSION}"
!define MUI_WELCOMEPAGE_TEXT "Este assistente vai instalar o ${APP_NAME} no seu computador.$\r$\n$\r$\nO ${APP_NAME} é um editor de vídeo estilo CapCut/Clipchamp, cheio de efeito de distorção (106 efeitos empilháveis e reordenáveis)."
!define MUI_DIRECTORYPAGE_TEXT_TOP "Escolha a pasta onde o ${APP_NAME} vai ser instalado."
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Abrir o ${APP_NAME} agora"
!define MUI_FINISHPAGE_LINK "cybergrunge video no GitHub"
!define MUI_FINISHPAGE_LINK_LOCATION "${APP_URL}"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "PortugueseBR"
!insertmacro MUI_LANGUAGE "English"

; A pasta de instalação precisa ser gravável SEM admin (a
; atualização automática troca o .exe e o FFmpeg baixa pra pasta do
; app). Program Files não serve — avisa na página da pasta em vez
; de dar "erro ao abrir arquivo para gravação" no meio.
Function .onVerifyInstDir
  ${StrStr} $0 $INSTDIR "Program Files"
  StrCmp $0 "" +3
    MessageBox MB_OK|MB_ICONEXCLAMATION "Não instala em Program Files: sem admin o app não consegue se atualizar sozinho nem baixar o FFmpeg.$\r$\n$\r$\nDeixa a pasta padrão (AppData) ou escolhe uma pasta tua, fora do Program Files."
    Abort
  CreateDirectory "$INSTDIR"
  ClearErrors
  FileOpen $1 "$INSTDIR\.write-test" w
  IfErrors 0 +3
    MessageBox MB_OK|MB_ICONEXCLAMATION "Sem permissão pra gravar em $INSTDIR.$\r$\n$\r$\nEscolhe uma pasta tua (a padrão em AppData funciona e é onde a atualização automática consegue trocar o .exe)."
    Abort
  FileClose $1
  Delete "$INSTDIR\.write-test"
FunctionEnd

; --- Seções ---
Section "${APP_NAME} (obrigatório)" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"
  ; O app e o atualizador (o atualizador tem que andar junto do .exe,
  ; senão o "Atualizar agora" não funciona).
  File "target\x86_64-pc-windows-gnu\release\cybergrunge-video.exe"
  File "target\x86_64-pc-windows-gnu\release\cybergrunge-video-updater.exe"
  ; Documentação e ícone.
  File "README.md"
  SetOutPath "$INSTDIR\assets"
  File "assets\icon.ico"
  ; Atalhos no Menu Iniciar.
  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\Desinstalar ${APP_NAME}.lnk" "$INSTDIR\Uninstall.exe"
  ; Registro p/ o desinstalador aparecer no Painel de Controle.
  WriteRegStr HKCU "Software\cybergrunge-video" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\cybergrunge-video" "Version" "${APP_VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\cybergrunge-video" "DisplayName" "${APP_NAME} v${APP_VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\cybergrunge-video" "UninstallString" "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\cybergrunge-video" "DisplayIcon" "$INSTDIR\${APP_EXE}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\cybergrunge-video" "Publisher" "${APP_PUBLISHER}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\cybergrunge-video" "URLInfoAbout" "${APP_URL}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\cybergrunge-video" "DisplayVersion" "${APP_VERSION}"
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\cybergrunge-video" "EstimatedSize" "$0"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
SectionEnd

Section "Atalho na Área de Trabalho" SecDesktop
  CreateShortcut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0
SectionEnd

; --- Descrições das seções ---
LangString DESC_SecMain ${LANG_PORTUGUESEBR} "O aplicativo ${APP_NAME} e o atualizador automático."
LangString DESC_SecMain ${LANG_ENGLISH} "The ${APP_NAME} application and the automatic updater."
LangString DESC_SecDesktop ${LANG_PORTUGUESEBR} "Cria um atalho na Área de Trabalho."
LangString DESC_SecDesktop ${LANG_ENGLISH} "Creates a shortcut on the Desktop."
!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} $(DESC_SecMain)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} $(DESC_SecDesktop)
!insertmacro MUI_FUNCTION_DESCRIPTION_END

; --- Desinstalador ---
Section "Uninstall"
  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\cybergrunge-video-updater.exe"
  Delete "$INSTDIR\cybergrunge-video.exe.bak"
  Delete "$INSTDIR\cybergrunge-video-updater.exe.new"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\assets\icon.ico"
  RMDir "$INSTDIR\assets"
  RMDir /r "$INSTDIR\bin"
  Delete "$INSTDIR\Uninstall.exe"
  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\Desinstalar ${APP_NAME}.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"
  Delete "$DESKTOP\${APP_NAME}.lnk"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\cybergrunge-video"
  DeleteRegKey HKCU "Software\cybergrunge-video"
  RMDir "$INSTDIR"
SectionEnd
