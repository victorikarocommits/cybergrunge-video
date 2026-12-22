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

/// Versão deste build: (maior, funcionalidade, correção).
/// Regra do Victor: super mega atualização sobe o primeiro (3.0.0), funcionalidade
/// nova sobe o meio (2.1.0), correção de bug sobe o fim (2.0.01...).
/// Subir junto com o arquivo VERSION.
pub(crate) type Version = (u32, u32, u32);
pub(crate) const APP_VERSION: Version = (0, 39, 12);

/// "2.0.01" — correção sempre com dois dígitos.
pub(crate) fn fmt_version(v: Version) -> String {
    format!("{}.{}.{:02}", v.0, v.1, v.2)
}

pub(crate) const UPDATE_VERSION_URL: &str =
    "https://raw.githubusercontent.com/victorikarocommits/cybergrunge-video/main/VERSION";
pub(crate) const UPDATE_REPO_URL: &str =
    "https://github.com/victorikarocommits/cybergrunge-video";

/// "2", "v2.1.0", "2.0.01 # comentário" -> Some((2,0,1)).
/// Formato antigo (só o maior) continua valendo: "2" -> (2,0,0).
pub(crate) fn parse_remote_version(text: &str) -> Option<Version> {
    let t = text.trim().trim_start_matches('v').trim_start_matches('V');
    let token: String = t
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let mut parts = token.split('.').filter(|p| !p.is_empty());
    let major: u32 = parts.next()?.parse().ok()?;
    let minor: u32 = parts.next().map(|p| p.parse().ok()).unwrap_or(Some(0))?;
    let patch: u32 = parts.next().map(|p| p.parse().ok()).unwrap_or(Some(0))?;
    Some((major, minor, patch))
}

/// Baixa o VERSION do GitHub e devolve a versão remota.
/// Chamada numa thread de fundo, para não travar a abertura do app.
pub(crate) fn check_update() -> Result<Version, String> {
    let text = download_text(UPDATE_VERSION_URL)?;
    parse_remote_version(&text)
        .ok_or_else(|| "VERSION do GitHub não tem número válido".to_string())
}

/// Baixa um texto curto pela URL com o curl (vem no Windows 10+ e
/// no Linux) — sem dependência nova.
fn download_text(url: &str) -> Result<String, String> {
    // cache-buster: o CDN do raw.githubusercontent segura versão velha
    let bust = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let url = format!("{url}?t={bust}");
    let curl = std::process::Command::new("curl")
        .args(["-fsSL", "--max-time", "15", &url])
        .output();
    if let Ok(out) = &curl {
        if out.status.success() {
            if let Ok(text) = String::from_utf8(out.stdout.clone()) {
                if !text.trim().is_empty() {
                    return Ok(text);
                }
            }
        }
    }
    // plano B no Windows: PowerShell (curl pode faltar/falhar)
    #[cfg(windows)]
    {
        let ps = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                &format!("(Invoke-WebRequest -UseBasicParsing -TimeoutSec 15 '{url}').Content"),
            ])
            .output();
        if let Ok(out) = ps {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout).into_owned();
                if !text.trim().is_empty() {
                    return Ok(text);
                }
            }
        }
    }
    Err("download falhou (sem internet?)".to_string())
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
    // Limpa o atualizador antigo renomeado pela atualização
    // anterior (ele se renomeia pra .old pra conseguir se trocar
    // mesmo rodando, inclusive em Program Files elevado).
    let old = if cfg!(windows) {
        dir.join("cybergrunge-video-updater.exe.old")
    } else {
        dir.join("cybergrunge-video-updater.old")
    };
    let _ = std::fs::remove_file(&old);
    if new.is_file() {
        // Em pasta protegida isso falha sem admin — tudo bem: o
        // atualizador atual continua funcionando e se eleva
        // sozinho na próxima atualização (e lá se troca).
        let _ = std::fs::remove_file(&cur);
        let _ = std::fs::rename(&new, &cur);
    }
}

/// Lança o atualizador e fecha o app principal (o .exe fica
/// travado enquanto roda no Windows; o atualizador espera fechar,
/// baixa, recompila e relança o app novo).
pub(crate) fn launch_updater(remote_version: Version) -> Result<(), String> {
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
        .arg(fmt_version(remote_version))
        .spawn()
        .map_err(|e| format!("não consegui abrir o atualizador: {}", e))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_version_formats() {
        assert_eq!(parse_remote_version("2"), Some((2, 0, 0)));
        assert_eq!(parse_remote_version("v2.1.0\n"), Some((2, 1, 0)));
        assert_eq!(parse_remote_version("2.0.01 # correção"), Some((2, 0, 1)));
        assert!(parse_remote_version("2.0.03").unwrap() > parse_remote_version("2.0.01").unwrap());
        assert!(parse_remote_version("2.1.0").unwrap() > parse_remote_version("2.0.99").unwrap());
        assert_eq!(fmt_version((2, 0, 1)), "2.0.01");
        assert_eq!(fmt_version((2, 1, 0)), "2.1.00");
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
