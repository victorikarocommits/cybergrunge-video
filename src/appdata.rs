//! Onde o app guarda os arquivos dele (prefs, autosave, presets,
//! FFmpeg baixado, cache de atualização...).
//!
//! Regra: se a pasta do .exe é gravável pelo usuário comum
//! (instalação antiga em %LOCALAPPDATA%\Programs, pasta de dev,
//! outro disco do usuário), continua tudo ao lado do .exe, como
//! sempre foi — nada muda pra quem já instalou assim.
//!
//! Se a pasta do .exe é protegida (Program Files), o app NÃO
//! precisa rodar como administrador no dia a dia: os dados vão
//! pra pasta do usuário (%LOCALAPPDATA%\cybergrunge-video no
//! Windows). Só o instalador e o atualizador pedem UAC, na hora
//! de trocar o .exe.
//!
//! Leitura enxerga os dois lugares: arquivo que já existia ao
//! lado do .exe (ex.: prefs gravadas quando o app rodava como
//! admin) continua sendo lido, e a próxima gravação cai na pasta
//! gravável.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Pasta do .exe atual.
pub fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.to_path_buf()))
}

/// A pasta aceita escrita do processo atual? Teste de verdade
/// (cria e apaga um arquivo), não chute pelo nome da pasta:
/// "E:\Program Files" pode ser pasta do usuário e gravar normal.
pub fn dir_writable(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let probe = dir.join(format!(".cgv-write-test-{}", std::process::id()));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(f) => {
            drop(f);
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Pasta de dados do usuário a partir das variáveis de ambiente
/// (função pura, testável): Windows = %LOCALAPPDATA%, Linux =
/// $XDG_DATA_HOME ou ~/.local/share. Sem nada disso, temporária.
pub fn user_data_dir_from(
    local_app_data: Option<&str>,
    xdg_data_home: Option<&str>,
    home: Option<&str>,
    temp: &Path,
) -> PathBuf {
    if let Some(local) = local_app_data.filter(|s| !s.trim().is_empty()) {
        return PathBuf::from(local).join("cybergrunge-video");
    }
    if let Some(xdg) = xdg_data_home.filter(|s| !s.trim().is_empty()) {
        return PathBuf::from(xdg).join("cybergrunge-video");
    }
    if let Some(home) = home.filter(|s| !s.trim().is_empty()) {
        return PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("cybergrunge-video");
    }
    temp.join("cybergrunge-video")
}

pub fn user_data_dir() -> PathBuf {
    user_data_dir_from(
        std::env::var("LOCALAPPDATA").ok().as_deref(),
        std::env::var("XDG_DATA_HOME").ok().as_deref(),
        std::env::var("HOME")
            .ok()
            .or_else(|| std::env::var("USERPROFILE").ok())
            .as_deref(),
        &std::env::temp_dir(),
    )
}

/// Escolha da pasta de dados (função pura com o teste de escrita
/// injetado, pra testar sem depender de permissão real):
/// pasta do .exe gravável ganha (compatibilidade); senão, a
/// pasta do usuário.
pub fn choose_data_dir(
    exe_dir: Option<&Path>,
    user_dir: &Path,
    writable: impl Fn(&Path) -> bool,
) -> PathBuf {
    match exe_dir {
        Some(dir) if writable(dir) => dir.to_path_buf(),
        _ => user_dir.to_path_buf(),
    }
}

/// Pasta gravável onde o app guarda os dados dele. Calculada uma
/// vez por abertura (o teste de escrita não roda a cada uso).
pub fn data_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = choose_data_dir(exe_dir().as_deref(), &user_data_dir(), dir_writable);
        let _ = std::fs::create_dir_all(&dir);
        dir
    })
    .clone()
}

/// Caminho de um arquivo de dados na pasta gravável.
pub fn data_path(name: &str) -> PathBuf {
    data_dir().join(name)
}

/// Lê um arquivo de dados: primeiro a pasta gravável; se não
/// estiver lá, o legado ao lado do .exe (instalação antiga ou
/// arquivo gravado quando o app rodava como admin).
pub fn read_data_file(name: &str) -> Option<String> {
    if let Ok(text) = std::fs::read_to_string(data_path(name)) {
        return Some(text);
    }
    let legacy = exe_dir()?.join(name);
    if legacy == data_path(name) {
        return None;
    }
    std::fs::read_to_string(legacy).ok()
}

/// Grava um arquivo de dados na pasta gravável.
pub fn write_data_file(name: &str, contents: &str) -> std::io::Result<()> {
    let dir = data_dir();
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join(name), contents)
}

/// Apaga um arquivo de dados dos dois lugares possíveis
/// (pasta gravável e legado ao lado do .exe, se der).
pub fn remove_data_file(name: &str) {
    let _ = std::fs::remove_file(data_path(name));
    if let Some(dir) = exe_dir() {
        let legacy = dir.join(name);
        if legacy != data_path(name) {
            let _ = std::fs::remove_file(legacy);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exe_writable_keeps_data_beside_exe() {
        // Instalação antiga em %LOCALAPPDATA%\Programs: nada muda.
        let exe = Path::new(r"C:\Users\v\AppData\Local\Programs\cybergrunge-video");
        let user = Path::new(r"C:\Users\v\AppData\Local\cybergrunge-video");
        assert_eq!(choose_data_dir(Some(exe), user, |_| true), exe);
    }

    #[test]
    fn protected_exe_falls_back_to_user_dir() {
        // Program Files sem admin: dados na pasta do usuário,
        // app roda normal (sem "executar como administrador").
        let exe = Path::new(r"C:\Program Files\cybergrunge-video");
        let user = Path::new(r"C:\Users\v\AppData\Local\cybergrunge-video");
        assert_eq!(choose_data_dir(Some(exe), user, |_| false), user);
        assert_eq!(choose_data_dir(None, user, |_| true), user);
    }

    #[test]
    fn user_data_dir_prefers_localappdata() {
        let temp = Path::new("/tmp");
        assert_eq!(
            user_data_dir_from(Some(r"C:\Users\v\AppData\Local"), None, None, temp),
            PathBuf::from(r"C:\Users\v\AppData\Local").join("cybergrunge-video")
        );
        assert_eq!(
            user_data_dir_from(None, Some("/home/v/.local/share"), None, temp),
            PathBuf::from("/home/v/.local/share/cybergrunge-video")
        );
        assert_eq!(
            user_data_dir_from(Some(""), None, Some("/home/v"), temp),
            PathBuf::from("/home/v/.local/share/cybergrunge-video")
        );
        assert_eq!(
            user_data_dir_from(None, None, None, temp),
            PathBuf::from("/tmp/cybergrunge-video")
        );
    }

    #[test]
    fn dir_writable_real_probe() {
        let dir = std::env::temp_dir().join(format!("cgv-writable-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        assert!(dir_writable(&dir));
        assert!(!dir_writable(&dir.join("nao-existe")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
