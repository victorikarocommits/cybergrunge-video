//! Notificação nativa do Windows (toast no canto inferior
//! direito), estilo Hydra Launcher: ícone do app, título e texto.
//!
//! Sem crate nova: um PowerShell escondido registra o
//! AppUserModelID do app (nome + ícone, em HKCU, sem admin) e
//! mostra o toast via WinRT. O clique no toast abre o app pelo
//! protocolo `cybergrunge-video:` registrado na mesma passada.
//! Roda numa thread separada — nunca trava a UI — e fora do
//! Windows é no-op silencioso.
//!
//! Título/texto/ícone/exe vão por variável de ambiente, nunca
//! interpolados no script: nome de arquivo com aspas ou `$` não
//! vira comando nem quebra o XML (o script escapa o XML).

/// Identidade do app nas notificações do Windows.
pub(crate) const APP_ID: &str = "victorikarocommits.cybergrunge-video";
pub(crate) const APP_NAME: &str = "cybergrunge-video";

/// Toast principal (print do Hydra que o Victor mandou):
/// título "Versão X disponível", texto mandando reiniciar.
pub(crate) fn update_available_text(version: &str) -> (String, String) {
    (
        format!("Versão {version} disponível"),
        format!("Reinicie o {APP_NAME} para instalar a nova versão"),
    )
}

/// Atualização já instalada (app abriu na versão nova).
pub(crate) fn update_installed_text(version: &str) -> (String, String) {
    (
        format!("Versão {version} instalada"),
        format!("O {APP_NAME} foi atualizado e já está na versão nova"),
    )
}

pub(crate) fn export_done_text(file_name: &str) -> (String, String) {
    (
        "Exportação concluída".to_string(),
        file_name.to_string(),
    )
}

pub(crate) fn export_error_text(error: &str) -> (String, String) {
    // toast não é lugar de textão: corta com reticências
    let mut body: String = error.chars().take(140).collect();
    if error.chars().count() > 140 {
        body.push('…');
    }
    ("Exportação falhou".to_string(), body)
}

/// Script PowerShell do toast. Valores vêm do ambiente
/// (CGV_TOAST_*); o XML é escapado aqui dentro.
const TOAST_SCRIPT: &str = r#"
$ErrorActionPreference = 'SilentlyContinue'
$appId = $env:CGV_TOAST_APP_ID
$title = [System.Security.SecurityElement]::Escape($env:CGV_TOAST_TITLE)
$body = [System.Security.SecurityElement]::Escape($env:CGV_TOAST_BODY)
$icon = $env:CGV_TOAST_ICON
$exe = $env:CGV_TOAST_EXE
# Nome + ícone do app na notificação (HKCU, sem admin)
$key = "HKCU:\Software\Classes\AppUserModelId\$appId"
New-Item -Path $key -Force | Out-Null
Set-ItemProperty -Path $key -Name DisplayName -Value $env:CGV_TOAST_APP_NAME
if ($icon -and (Test-Path $icon)) {
    Set-ItemProperty -Path $key -Name IconUri -Value $icon
}
# Clique no toast abre o app (protocolo próprio, HKCU)
if ($exe -and (Test-Path $exe)) {
    $proto = 'HKCU:\Software\Classes\cybergrunge-video'
    New-Item -Path "$proto\shell\open\command" -Force | Out-Null
    Set-ItemProperty -Path $proto -Name '(Default)' -Value 'URL:cybergrunge-video'
    Set-ItemProperty -Path $proto -Name 'URL Protocol' -Value ''
    Set-ItemProperty -Path "$proto\shell\open\command" -Name '(Default)' -Value "`"$exe`" `"%1`""
}
$img = ''
if ($icon -and (Test-Path $icon)) {
    $src = [System.Security.SecurityElement]::Escape('file:///' + $icon.Replace('\', '/'))
    $img = "<image placement='appLogoOverride' src='$src'/>"
}
$xml = "<toast activationType='protocol' launch='cybergrunge-video:open'><visual><binding template='ToastGeneric'>$img<text>$title</text><text>$body</text></binding></visual></toast>"
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null
[Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] | Out-Null
$doc = New-Object Windows.Data.Xml.Dom.XmlDocument
$doc.LoadXml($xml)
$toast = [Windows.UI.Notifications.ToastNotification]::new($doc)
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($appId).Show($toast)
"#;

/// Ícone do app pra notificação: assets ao lado do exe
/// (instalador leva assets/icon.ico; dev tem icon.png).
fn icon_path() -> Option<std::path::PathBuf> {
    let dir = crate::appdata::exe_dir()?;
    [
        dir.join("assets").join("icon.png"),
        dir.join("assets").join("icon.ico"),
        dir.join("icon.png"),
        dir.join("icon.ico"),
    ]
    .into_iter()
    .find(|p| p.is_file())
}

/// Mostra o toast (Windows) ou não faz nada (outros sistemas).
/// Nunca bloqueia: PowerShell roda escondido numa thread.
pub(crate) fn toast(title: &str, body: &str) {
    #[cfg(windows)]
    {
        let title = title.to_string();
        let body = body.to_string();
        std::thread::spawn(move || {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let exe = std::env::current_exe()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            let icon = icon_path()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            let child = std::process::Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-WindowStyle",
                    "Hidden",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-Command",
                    TOAST_SCRIPT,
                ])
                .env("CGV_TOAST_APP_ID", APP_ID)
                .env("CGV_TOAST_APP_NAME", APP_NAME)
                .env("CGV_TOAST_TITLE", &title)
                .env("CGV_TOAST_BODY", &body)
                .env("CGV_TOAST_ICON", &icon)
                .env("CGV_TOAST_EXE", &exe)
                .creation_flags(CREATE_NO_WINDOW)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
            // espera com prazo: PowerShell travado não fica órfão
            if let Ok(mut child) = child {
                for _ in 0..150 {
                    match child.try_wait() {
                        Ok(Some(_)) | Err(_) => return,
                        Ok(None) => {
                            std::thread::sleep(std::time::Duration::from_millis(100))
                        }
                    }
                }
                let _ = child.kill();
            }
        });
    }
    #[cfg(not(windows))]
    {
        let _ = (title, body);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texto_atualizacao_estilo_hydra() {
        let (title, body) = update_available_text("0.40.07");
        assert_eq!(title, "Versão 0.40.07 disponível");
        assert_eq!(
            body,
            "Reinicie o cybergrunge-video para instalar a nova versão"
        );
        let (title, _) = update_installed_text("0.40.07");
        assert_eq!(title, "Versão 0.40.07 instalada");
    }

    #[test]
    fn texto_exportacao() {
        assert_eq!(
            export_done_text("video.mp4"),
            ("Exportação concluída".into(), "video.mp4".into())
        );
        let (title, body) = export_error_text(&"x".repeat(300));
        assert_eq!(title, "Exportação falhou");
        assert_eq!(body.chars().count(), 141);
    }

    #[test]
    fn script_nao_interpola_valores() {
        // título/texto só pelo ambiente, escapados pro XML
        assert!(TOAST_SCRIPT.contains("$env:CGV_TOAST_TITLE"));
        assert!(TOAST_SCRIPT.contains("SecurityElement]::Escape"));
        assert!(TOAST_SCRIPT.contains("CreateToastNotifier($appId)"));
        assert!(TOAST_SCRIPT.contains("AppUserModelId"));
    }
}
