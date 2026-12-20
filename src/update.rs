// Atualização automática: checagem de versão no GitHub.
//
// Igual ao cybergrunge: ao abrir, o app baixa o arquivo VERSION do
// repo (numa thread, sem travar a abertura) e, se a versão remota
// for maior que APP_VERSION, mostra o diálogo "Atualização
// disponível". Clicando em "Atualizar agora", o app fecha e lança o
// cybergrunge-video-updater, que baixa o código novo do GitHub,
// recompila com cargo e troca o .exe (com backup .bak).
//
// APP_VERSION e o arquivo VERSION da raiz têm que subir juntos a
// cada versão nova (o teste no fim deste arquivo quebra se
// divergirem).

/// Versão deste build. Subir junto com o arquivo VERSION.
pub(crate) const APP_VERSION: u32 = 1;

pub(crate) const UPDATE_VERSION_URL: &str =
    "https://raw.githubusercontent.com/victorikarocommits/cybergrunge-video/main/VERSION";
pub(crate) const UPDATE_REPO_URL: &str =
    "https://github.com/victorikarocommits/cybergrunge-video";

/// "1", "v1" ou "1 # comentário" -> Some(1). Qualquer outra coisa -> None.
pub(crate) fn parse_remote_version(text: &str) -> Option<u32> {
    let t = text.trim().trim_start_matches('v').trim_start_matches('V');
    let num: String = t.chars().take_while(|c| c.is_ascii_digit()).collect();
    if num.is_empty() {
        None
    } else {
        num.parse().ok()
    }
}

/// Baixa o VERSION do GitHub e devolve a versão remota.
/// Chamada numa thread de fundo, para não travar a abertura do app.
pub(crate) fn check_update() -> Result<u32, String> {
    let text = download_text(UPDATE_VERSION_URL)?;
    parse_remote_version(&text)
        .ok_or_else(|| "VERSION do GitHub não tem número válido".to_string())
}

/// Baixa um texto curto pela URL com o curl (vem no Windows 10+ e
/// no Linux) — sem dependência nova.
fn download_text(url: &str) -> Result<String, String> {
    let out = std::process::Command::new("curl")
        .args(["-fsSL", "--max-time", "10", url])
        .output()
        .map_err(|e| format!("não consegui rodar o curl: {}", e))?;
    if !out.status.success() {
        return Err("download falhou (sem internet?)".to_string());
    }
    String::from_utf8(out.stdout).map_err(|e| e.to_string())
}

/// Caminho do atualizador, ao lado do .exe principal.
pub(crate) fn updater_path() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let name = if cfg!(windows) {
        "cybergrunge-video-updater.exe"
    } else {
        "cybergrunge-video-updater"
    };
    let p = dir.join(name);
    if p.is_file() {
        Some(p)
    } else {
        None
    }
}

/// Se uma atualização anterior deixou um atualizador novo como
/// `.new` (ele não consegue se substituir rodando), troca agora,
/// na abertura do app principal.
pub(crate) fn swap_pending_updater() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(dir) = exe.parent() else {
        return;
    };
    let (cur, new) = if cfg!(windows) {
        (
            dir.join("cybergrunge-video-updater.exe"),
            dir.join("cybergrunge-video-updater.exe.new"),
        )
    } else {
        (
            dir.join("cybergrunge-video-updater"),
            dir.join("cybergrunge-video-updater.new"),
        )
    };
    if new.is_file() {
        let _ = std::fs::remove_file(&cur);
        let _ = std::fs::rename(&new, &cur);
    }
}

/// Lança o atualizador e fecha o app principal (o .exe fica
/// travado enquanto roda no Windows; o atualizador espera fechar,
/// baixa, recompila e relança o app novo).
pub(crate) fn launch_updater(remote_version: u32) -> Result<(), String> {
    let updater = updater_path().ok_or_else(|| {
        "não achei o cybergrunge-video-updater ao lado do app — reinstale pelo Setup.".to_string()
    })?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_default();
    std::process::Command::new(&updater)
        .arg("--exe")
        .arg(&exe)
        .arg("--dir")
        .arg(&dir)
        .arg("--version")
        .arg(remote_version.to_string())
        .spawn()
        .map_err(|e| format!("não consegui abrir o atualizador: {}", e))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_version_formats() {
        assert_eq!(parse_remote_version("1"), Some(1));
        assert_eq!(parse_remote_version("v2\n"), Some(2));
        assert_eq!(parse_remote_version("3 # comentário"), Some(3));
        assert_eq!(parse_remote_version(""), None);
        assert_eq!(parse_remote_version("abc"), None);
    }

    #[test]
    fn app_version_matches_version_file() {
        let file = include_str!("../VERSION");
        assert_eq!(
            parse_remote_version(file),
            Some(APP_VERSION),
            "APP_VERSION e o arquivo VERSION divergem — subir os dois juntos"
        );
    }
}
