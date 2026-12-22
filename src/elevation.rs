//! Elevação (administrador) no Windows e o arrastar arquivo.
//!
//! O Windows (UIPI) NÃO entrega drag-and-drop de um processo comum
//! (Explorer, navegador) pra um processo elevado: o cursor vira o
//! símbolo de bloqueio e nenhum evento chega — não é o app recusando
//! o arquivo, o drop nem acontece. O registro do drop target (OLE,
//! via winit, `with_drag_and_drop(true)`) está certo; o que quebra é
//! o app estar rodando como administrador, seja pela caixinha
//! "executar como administrador" nas propriedades (flag RUNASADMIN
//! persistente no registro), seja herdando elevação de quem lançou
//! (instalador/atualizador elevados lançando o app direto).
//!
//! Correção: detectar elevação de verdade (token do processo),
//! avisar na tela com o motivo, e oferecer "Reiniciar sem
//! administrador": limpa a flag RUNASADMIN do .exe (senão o Windows
//! eleva de novo na abertura) e relança pelo Explorer, que roda como
//! usuário comum.

use std::path::Path;

/// O processo atual está elevado (administrador) no Windows?
/// Fora do Windows, sempre falso (não há UIPI bloqueando drop).
pub fn is_elevated() -> bool {
    #[cfg(windows)]
    {
        windows_impl::token_is_elevated()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Tira o token RUNASADMIN de um valor de compatibilidade
/// (AppCompatFlags\Layers). Devolve o valor restante, ou None se
/// não sobra nada (o valor inteiro pode ser apagado). Tokens são
/// separados por espaço e podem vir com "~" na frente
/// (ex.: "~ RUNASADMIN HIGHDPIAWARE").
pub fn strip_runasadmin(value: &str) -> Option<String> {
    let kept: Vec<&str> = value
        .split_whitespace()
        .filter(|t| *t != "~" && !t.eq_ignore_ascii_case("RUNASADMIN"))
        .collect();
    if kept.is_empty() {
        None
    } else {
        Some(format!("~ {}", kept.join(" ")))
    }
}

/// O valor de compatibilidade força administrador?
pub fn forces_admin(value: &str) -> bool {
    value
        .split_whitespace()
        .any(|t| t.eq_ignore_ascii_case("RUNASADMIN"))
}

/// Extrai o dado (REG_SZ) da saída de `reg query ... /v <nome>`:
/// linhas no formato "    <nome>    REG_SZ    <dado>".
pub fn parse_reg_sz(output: &str) -> Option<String> {
    for line in output.lines() {
        if let Some(idx) = line.find("REG_SZ") {
            let data = line[idx + "REG_SZ".len()..].trim();
            if !data.is_empty() {
                return Some(data.to_string());
            }
        }
    }
    None
}

/// Limpa a flag "executar como administrador" (RUNASADMIN) do .exe
/// no registro (usuário atual e máquina), preservando outros flags
/// de compatibilidade. Sem isso, relançar des-elevado não adianta:
/// o Windows eleva de novo na abertura. Melhor esforço: falha aqui
/// não impede a tentativa de relançar.
pub fn clear_runasadmin_flag(exe: &Path) {
    #[cfg(windows)]
    {
        windows_impl::clear_runasadmin_flag(exe);
    }
    #[cfg(not(windows))]
    {
        let _ = exe;
    }
}

/// Relança o app como usuário comum (pelo Explorer) depois de
/// limpar a flag RUNASADMIN. Quem chama fecha o processo atual em
/// seguida. Erro = não conseguiu nem disparar o Explorer.
pub fn relaunch_unelevated(exe: &Path) -> Result<(), String> {
    clear_runasadmin_flag(exe);
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(exe)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("não consegui relançar pelo Explorer: {e}"))
    }
    #[cfg(not(windows))]
    {
        let _ = exe;
        Err("reiniciar sem administrador só existe no Windows".to_string())
    }
}

#[cfg(windows)]
mod windows_impl {
    use super::{forces_admin, parse_reg_sz, strip_runasadmin};
    use std::ffi::c_void;
    use std::path::Path;

    type Handle = *mut c_void;

    #[link(name = "advapi32")]
    extern "system" {
        fn OpenProcessToken(process: Handle, access: u32, token: *mut Handle) -> i32;
        fn GetTokenInformation(
            token: Handle,
            class: u32,
            info: *mut c_void,
            len: u32,
            ret_len: *mut u32,
        ) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> Handle;
        fn CloseHandle(handle: Handle) -> i32;
    }

    const TOKEN_QUERY: u32 = 0x0008;
    /// TokenElevation: TOKEN_ELEVATION { TokenIsElevated: DWORD }.
    const TOKEN_ELEVATION: u32 = 20;

    /// Elevação real do token do processo (não depende de como o
    /// app foi lançado nem de flag em atalho).
    pub fn token_is_elevated() -> bool {
        unsafe {
            let mut token: Handle = std::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return false;
            }
            let mut elevated: u32 = 0;
            let mut ret_len: u32 = 0;
            let ok = GetTokenInformation(
                token,
                TOKEN_ELEVATION,
                &mut elevated as *mut u32 as *mut c_void,
                std::mem::size_of::<u32>() as u32,
                &mut ret_len,
            );
            CloseHandle(token);
            ok != 0 && elevated != 0
        }
    }

    const LAYERS: &str =
        r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers";

    fn reg(args: &[&str]) -> Option<String> {
        let out = std::process::Command::new("reg.exe")
            .args(args)
            .output()
            .ok()?;
        if out.status.success() {
            Some(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            None
        }
    }

    pub fn clear_runasadmin_flag(exe: &Path) {
        let exe = exe.to_string_lossy().into_owned();
        for hive in ["HKCU", "HKLM"] {
            let key = format!(r"{hive}\{LAYERS}");
            let Some(out) = reg(&["query", &key, "/v", &exe]) else {
                continue;
            };
            let Some(value) = parse_reg_sz(&out) else {
                continue;
            };
            if !forces_admin(&value) {
                continue;
            }
            match strip_runasadmin(&value) {
                // Sobrou outro flag: regrava sem o RUNASADMIN.
                Some(rest) => {
                    let _ = reg(&[
                        "add", &key, "/v", &exe, "/t", "REG_SZ", "/d", &rest, "/f",
                    ]);
                }
                // Era só o RUNASADMIN: apaga o valor inteiro.
                None => {
                    let _ = reg(&["delete", &key, "/v", &exe, "/f"]);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{forces_admin, parse_reg_sz, strip_runasadmin};

    #[test]
    fn strip_runasadmin_preserva_outros_flags() {
        assert_eq!(strip_runasadmin("~ RUNASADMIN"), None);
        assert_eq!(strip_runasadmin("RUNASADMIN"), None);
        assert_eq!(
            strip_runasadmin("~ RUNASADMIN HIGHDPIAWARE").as_deref(),
            Some("~ HIGHDPIAWARE")
        );
        assert_eq!(
            strip_runasadmin("~ HIGHDPIAWARE runasadmin").as_deref(),
            Some("~ HIGHDPIAWARE")
        );
        assert_eq!(
            strip_runasadmin("~ HIGHDPIAWARE").as_deref(),
            Some("~ HIGHDPIAWARE")
        );
    }

    #[test]
    fn forces_admin_e_parse_reg() {
        assert!(forces_admin("~ RUNASADMIN"));
        assert!(!forces_admin("~ HIGHDPIAWARE"));
        let out = "\r\nHKEY_CURRENT_USER\\Software\\...\\Layers\r\n    \
                   C:\\Program Files\\cybergrunge-video\\cybergrunge-video.exe    \
                   REG_SZ    ~ RUNASADMIN\r\n";
        assert_eq!(parse_reg_sz(out).as_deref(), Some("~ RUNASADMIN"));
        assert_eq!(parse_reg_sz("ERROR: nao achou"), None);
    }
}
