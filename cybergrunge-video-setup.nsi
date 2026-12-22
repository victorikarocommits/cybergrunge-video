; cybergrunge video — instalador Windows (NSIS, v0.39.08)
; ======================================================
; Gera o CybergrungeVideo-Setup-v0.39.08.exe: assistente de instalação,
; pasta padrão Program Files\cybergrunge-video, atalhos no Menu Iniciar
; e na Área de Trabalho (todos os usuários), e desinstalador (Painel de Controle).
;
; Este script é a alternativa ao Inno Setup (cybergrunge-setup.iss):
; ele compila no Linux com o makensis, então o Setup.exe pode ser
; gerado aqui mesmo. Os dois instaladores instalam a mesma coisa.
;
; COMO GERAR O SETUP.EXE (no Linux, onde o makensis está instalado):
;   1. Compile o app p/ Windows: cargo build --release --target x86_64-pc-windows-gnu
;      (gera target\x86_64-pc-windows-gnu\release\cybergrunge-video.exe e cybergrunge-video-updater.exe)
;   2. Rode: makensis cybergrunge-setup.nsi
;   3. O instalador sai em installer\CybergrungeVideo-Setup-v0.39.08.exe
;
; O instalador pede administrador (UAC) logo no começo: assim dá
; pra instalar em Program Files ou em outro disco protegido sem
; ninguém precisar clicar com botão direito > "executar como
; administrador". O APP em si roda como usuário comum (admin no
; app quebra arrastar arquivo do Explorer): prefs/autosave/FFmpeg
; vão pra %LOCALAPPDATA%\cybergrunge-video quando a pasta do .exe
; é protegida, e o atualizador pede UAC sozinho na hora de trocar
; o .exe. Quem já tinha instalado em %LOCALAPPDATA%\Programs é
; detectado e atualizado no mesmo lugar.
;
; O instalador é PARA USAR o app (não instala o código-fonte). Para
; compilar/desenvolver, use o zip cybergrunge-video-v0.38-windows.zip, que
; traz Cargo.toml + todos os src/*.rs.

!define APP_NAME "cybergrunge video"
!define APP_VERSION "0.39.08"
!define APP_PUBLISHER "Victor Ícaro"
!define APP_URL "https://github.com/victorikarocommits/cybergrunge-video"
!define APP_EXE "cybergrunge-video.exe"

; --- Interface moderna (assistente) ---
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "StrFunc.nsh"
${StrStr}

Name "${APP_NAME} v${APP_VERSION}"
OutFile "installer\CybergrungeVideo-Setup-v0.39.08.exe"
InstallDir "$PROGRAMFILES64\cybergrunge-video"
InstallDirRegKey HKLM "Software\cybergrunge-video" "InstallDir"
RequestExecutionLevel admin
ShowInstDetails show
ShowUninstDetails show
; Ícone do Setup, do desinstalador e dos atalhos (o ícone oficial).
Icon "assets\icon.ico"
UninstallIcon "assets\icon.ico"

; Páginas do assistente: boas-vindas, pasta, atalhos, instalar, fim.
!define MUI_WELCOMEPAGE_TITLE "Bem-vindo ao instalador do ${APP_NAME} v${APP_VERSION}"
!define MUI_WELCOMEPAGE_TEXT "Este assistente vai instalar o ${APP_NAME} no seu computador.$\r$\n$\r$\nO ${APP_NAME} é um editor de vídeo estilo CapCut/Clipchamp, cheio de efeito de distorção (106 efeitos empilháveis e reordenáveis)."
!define MUI_DIRECTORYPAGE_TEXT_TOP "Escolha a pasta onde o ${APP_NAME} vai ser instalado."
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_FUNCTION "LaunchAppUnelevated"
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

; Atalhos/registro pra TODOS os usuários (o instalador roda
; elevado; sem isso $SMPROGRAMS/$DESKTOP/HKCU cairiam no perfil
; da conta admin que digitou a senha, não no de quem usa o app).
; Instalação antiga por usuário (%LOCALAPPDATA%\Programs, registro
; HKCU) é detectada e atualizada no mesmo lugar.
Function .onInit
  SetShellVarContext all
  ReadRegStr $0 HKLM "Software\cybergrunge-video" "InstallDir"
  StrCmp $0 "" 0 done
  ReadRegStr $0 HKCU "Software\cybergrunge-video" "InstallDir"
  StrCmp $0 "" done
  StrCpy $INSTDIR $0
  done:
FunctionEnd

; Abre o app no fim SEM admin (pelo Explorer): instalador elevado
; lançando o app direto deixaria o app como administrador, o que
; quebra arrastar arquivo do Explorer pra timeline.
Function LaunchAppUnelevated
  Exec '"$WINDIR\explorer.exe" "$INSTDIR\${APP_EXE}"'
FunctionEnd

; A pasta precisa aceitar escrita do instalador (que já roda
; elevado, então Program Files e outro disco protegido passam).
; Sem trava pelo NOME da pasta: quem decide é o teste de escrita.
Function .onVerifyInstDir
  CreateDirectory "$INSTDIR"
  ClearErrors
  FileOpen $1 "$INSTDIR\.write-test" w
  IfErrors 0 +3
    MessageBox MB_OK|MB_ICONEXCLAMATION "Sem permissão pra gravar em $INSTDIR, mesmo como administrador.$\r$\n$\r$\nEscolhe outra pasta (Program Files ou uma pasta tua funcionam)."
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
  WriteRegStr HKLM "Software\cybergrunge-video" "InstallDir" "$INSTDIR"
  WriteRegStr HKLM "Software\cybergrunge-video" "Version" "${APP_VERSION}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\cybergrunge-video" "DisplayName" "${APP_NAME} v${APP_VERSION}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\cybergrunge-video" "UninstallString" "$INSTDIR\Uninstall.exe"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\cybergrunge-video" "DisplayIcon" "$INSTDIR\${APP_EXE}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\cybergrunge-video" "Publisher" "${APP_PUBLISHER}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\cybergrunge-video" "URLInfoAbout" "${APP_URL}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\cybergrunge-video" "DisplayVersion" "${APP_VERSION}"
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\cybergrunge-video" "EstimatedSize" "$0"
  ; Limpa o registro antigo por usuário (instalação pré-admin),
  ; pra não sobrar entrada duplicada no Painel de Controle.
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\cybergrunge-video"
  DeleteRegKey HKCU "Software\cybergrunge-video"
  ; Tira a marca "executar como administrador" (RUNASADMIN) de
  ; instalações/uso anterior: com ela, o app abre elevado e o
  ; Windows bloqueia arrastar arquivo do Explorer pra timeline.
  DeleteRegValue HKLM "Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers" "$INSTDIR\${APP_EXE}"
  DeleteRegValue HKCU "Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers" "$INSTDIR\${APP_EXE}"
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
Function un.onInit
  SetShellVarContext all
FunctionEnd

Section "Uninstall"
  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\cybergrunge-video-updater.exe"
  Delete "$INSTDIR\cybergrunge-video.exe.bak"
  Delete "$INSTDIR\cybergrunge-video-updater.exe.new"
  Delete "$INSTDIR\cybergrunge-video-updater.exe.old"
  RMDir /r "$INSTDIR\.cgv-update-cache"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\assets\icon.ico"
  RMDir "$INSTDIR\assets"
  RMDir /r "$INSTDIR\bin"
  Delete "$INSTDIR\Uninstall.exe"
  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\Desinstalar ${APP_NAME}.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"
  Delete "$DESKTOP\${APP_NAME}.lnk"
  DeleteRegKey HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\cybergrunge-video"
  DeleteRegKey HKLM "Software\cybergrunge-video"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\cybergrunge-video"
  DeleteRegKey HKCU "Software\cybergrunge-video"
  ; Atalhos antigos por usuário (instalação pré-admin), se existirem.
  SetShellVarContext current
  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\Desinstalar ${APP_NAME}.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"
  Delete "$DESKTOP\${APP_NAME}.lnk"
  SetShellVarContext all
  ; Prefs/autosave em %LOCALAPPDATA%\cybergrunge-video ficam
  ; (dados do usuário, não do programa) — igual a maioria dos apps.
  RMDir "$INSTDIR"
SectionEnd
