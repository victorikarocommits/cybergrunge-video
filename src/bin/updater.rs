//! cybergrunge-video-updater (v1): atualizador separado do app principal.
//!
//! O .exe principal não consegue se substituir sozinho no Windows
//! (o arquivo fica travado enquanto roda), então ele fecha e lança
//! este programa, que faz tudo sozinho:
//!   1. espera o app principal fechar;
//!   2. verifica se o cargo (Rust) está instalado;
//!   3. baixa o código-fonte mais novo do GitHub (zip da branch main);
//!   4. recompila com `cargo build --release`;
//!   5. faz backup do .exe antigo (`.exe.bak`) e instala o novo;
//!   6. relança o app atualizado e fecha.
//!
//! Se algum passo falhar, o .exe antigo é preservado (o backup só é
//! substituído depois que a compilação dá certo) e a janela mostra o
//! erro em linguagem simples, com "Tentar de novo" e "Abrir o app
//! antigo". Sem internet, sem cargo ou com erro de compilação, o
//! usuário nunca fica sem app funcionando.
//!
//! Uso: cybergrunge-video-updater --exe <caminho do cybergrunge.exe>
//!        --dir <pasta do .exe> [--version <n>]

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use std::path::{Path, PathBuf};

// Mesma lógica de pasta de dados do app principal (prefs/autosave
// na pasta do usuário quando o exe está em Program Files).
#[path = "../appdata.rs"]
#[allow(dead_code)] // o atualizador usa só parte da lógica de pastas
mod appdata;
// Detecção de elevação real + limpar flag RUNASADMIN: o app nunca
// pode voltar aberto como administrador (quebra arrastar arquivo).
#[path = "../elevation.rs"]
#[allow(dead_code)]
mod elevation;
use std::sync::mpsc::{channel, Receiver, Sender};

/// Zip do código-fonte da branch main (o mesmo do update.rs).
const REPO_ZIP_URL: &str =
    "https://github.com/victorikarocommits/cybergrunge-video/archive/refs/heads/main.zip";

/// Mensagens da thread de atualização p/ a UI.
#[derive(Debug, Clone)]
enum Msg {
    Status(String, f32),
    Log(String),
    Failed(String),
    Done,
}

#[derive(Clone, Debug)]
struct Args {
    exe: PathBuf,
    dir: PathBuf,
    version: String,
    elevated: bool,
    /// Cache de compilação decidido ANTES de elevar (pasta do
    /// usuário original): o elevado reaproveita o mesmo cache em
    /// vez de cair no perfil de outra conta admin.
    cache: Option<PathBuf>,
    /// Cargo do usuário original (caminho + CARGO_HOME/RUSTUP_HOME):
    /// elevado com outra conta admin, o cargo dela pode nem existir.
    cargo: Option<PathBuf>,
    cargo_home: Option<PathBuf>,
    rustup_home: Option<PathBuf>,
}

fn parse_args() -> Option<Args> {
    let mut exe: Option<PathBuf> = None;
    let mut dir: Option<PathBuf> = None;
    let mut version = String::new();
    let mut elevated = false;
    let mut cache: Option<PathBuf> = None;
    let mut cargo: Option<PathBuf> = None;
    let mut cargo_home: Option<PathBuf> = None;
    let mut rustup_home: Option<PathBuf> = None;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--exe" => exe = it.next().map(PathBuf::from),
            "--dir" => dir = it.next().map(PathBuf::from),
            "--version" => version = it.next().unwrap_or_default(),
            "--elevated" => elevated = true,
            "--cache" => cache = it.next().map(PathBuf::from),
            "--cargo" => cargo = it.next().map(PathBuf::from),
            "--cargo-home" => cargo_home = it.next().map(PathBuf::from),
            "--rustup-home" => rustup_home = it.next().map(PathBuf::from),
            _ => {}
        }
    }
    let exe = exe?;
    let dir = dir.or_else(|| exe.parent().map(|p| p.to_path_buf()))?;
    Some(Args { exe, dir, version, elevated, cache, cargo, cargo_home, rustup_home })
}

/// A pasta do .exe é gravável sem admin? Instalado em
/// "Program Files" não é — e aí abrir o .exe pra escrita falha
/// pra sempre, o que parecia "app principal não fechou" (travava
/// em 5%). Nesse caso o atualizador se relança elevado (UAC).
fn dir_writable(dir: &Path) -> bool {
    appdata::dir_writable(dir)
}

/// Onde fica o cache de compilação: ao lado do exe se a pasta é
/// gravável (instalação antiga em %LOCALAPPDATA%\Programs mantém
/// o cache que já tem); senão na pasta de dados do usuário
/// (%LOCALAPPDATA%\cybergrunge-video) — nunca exige admin só
/// pelo cache, e o elevado recebe esse caminho pronto.
fn choose_cache_dir(dir: &Path, user_data: &Path, writable: impl Fn(&Path) -> bool) -> PathBuf {
    if writable(dir) {
        dir.join(".cgv-update-cache")
    } else {
        user_data.join(".cgv-update-cache")
    }
}

/// Acha o cargo do usuário atual: CARGO_HOME, ~/.cargo/bin ou PATH.
fn find_cargo() -> Option<PathBuf> {
    let name = if cfg!(windows) { "cargo.exe" } else { "cargo" };
    if let Ok(home) = std::env::var("CARGO_HOME") {
        let cand = PathBuf::from(home).join("bin").join(name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    if let Ok(profile) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        let cand = PathBuf::from(profile).join(".cargo").join("bin").join(name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    // PATH (where/which)
    let finder = if cfg!(windows) { "where" } else { "which" };
    if let Ok(out) = std::process::Command::new(finder).arg("cargo").output() {
        if out.status.success() {
            if let Some(first) = String::from_utf8_lossy(&out.stdout).lines().next() {
                let cand = PathBuf::from(first.trim());
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
    }
    None
}

/// Comando do cargo com o ambiente do usuário original (quando o
/// elevado roda noutra conta, CARGO_HOME/RUSTUP_HOME dela não têm
/// o Rust de quem usa o app).
fn cargo_cmd(args: &Args) -> std::process::Command {
    let mut cmd = match &args.cargo {
        Some(path) if path.is_file() => std::process::Command::new(path),
        _ => std::process::Command::new("cargo"),
    };
    if let Some(home) = &args.cargo_home {
        cmd.env("CARGO_HOME", home);
    }
    if let Some(home) = &args.rustup_home {
        cmd.env("RUSTUP_HOME", home);
    }
    cmd
}

/// Relança este atualizador como administrador (UAC) com os
/// mesmos argumentos + --elevated. Ok = o elevado assumiu.
fn relaunch_elevated(args: &Args) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let q = |p: &Path| p.to_string_lossy().replace('\'', "''");
    let mut parts = vec![
        format!("'--exe','{}'", q(&args.exe)),
        format!("'--dir','{}'", q(&args.dir)),
        format!("'--version','{}'", args.version.replace('\'', "''")),
        "'--elevated'".to_string(),
    ];
    // Cache e cargo do usuário original atravessam a elevação:
    // se o UAC for de outra conta admin, o perfil dela não tem
    // nem o cache nem (às vezes) o Rust de quem usa o app.
    if let Some(cache) = &args.cache {
        parts.push(format!("'--cache','{}'", q(cache)));
    }
    if let Some(cargo) = &args.cargo {
        parts.push(format!("'--cargo','{}'", q(cargo)));
    }
    if let Some(home) = &args.cargo_home {
        parts.push(format!("'--cargo-home','{}'", q(home)));
    }
    if let Some(home) = &args.rustup_home {
        parts.push(format!("'--rustup-home','{}'", q(home)));
    }
    let arg_list = parts.join(",");
    // $ErrorActionPreference + exit 1: sem isso o PowerShell sai
    // com código 0 mesmo quando o usuário recusa o UAC, e o
    // atualizador comum fechava achando que o elevado assumiu —
    // era o "atualizar buga sem executar como administrador".
    let cmd = format!(
        "$ErrorActionPreference='Stop'; try {{ Start-Process -FilePath '{}' -ArgumentList {} -Verb RunAs }} catch {{ Write-Error $_; exit 1 }}",
        q(&me),
        arg_list
    );
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &cmd])
        .output()
        .map_err(|e| format!("não consegui pedir permissão de administrador: {}", e))?;
    if out.status.success() {
        Ok(())
    } else {
        Err("a permissão de administrador foi recusada — a pasta do app (Program Files) precisa dela pra trocar o .exe. Rode o Setup da nova versão ou aceite o UAC.".to_string())
    }
}

/// Por que abrir o .exe pra escrita falhou? Separar isso é o que
/// evita o travamento em 5%: "app ainda aberto" (trava de
/// compartilhamento) se espera um pouco; "sem permissão" (pasta
/// protegida/Program Files) NUNCA se resolve esperando — eleva
/// via UAC na hora ou falha rápido com mensagem clara.
#[derive(Debug, PartialEq)]
enum ExeProbe {
    Writable,
    /// App principal ainda rodando (Windows: sharing/lock violation).
    Locked,
    /// Sem permissão de escrita no .exe (Windows: access denied).
    PermissionDenied,
    Other(String),
}

fn classify_open_error(kind: std::io::ErrorKind, raw: Option<i32>) -> ExeProbe {
    // Windows: 5 = ERROR_ACCESS_DENIED, 32 = ERROR_SHARING_VIOLATION,
    // 33 = ERROR_LOCK_VIOLATION.
    if cfg!(windows) && raw == Some(5) {
        return ExeProbe::PermissionDenied;
    }
    if cfg!(windows) && matches!(raw, Some(32) | Some(33)) {
        return ExeProbe::Locked;
    }
    if kind == std::io::ErrorKind::PermissionDenied {
        return ExeProbe::PermissionDenied;
    }
    ExeProbe::Other(format!("{:?}", kind))
}

fn probe_exe(exe: &Path) -> ExeProbe {
    match std::fs::OpenOptions::new().write(true).open(exe) {
        Ok(f) => {
            drop(f);
            ExeProbe::Writable
        }
        Err(e) => classify_open_error(e.kind(), e.raw_os_error()),
    }
}

/// Precisa elevar ANTES de começar? Pasta não gravável ou .exe
/// sem permissão de escrita. Detectado no pré-voo, antes de
/// baixar/compilar qualquer coisa — nunca no meio, travado.
fn needs_elevation(dir_writable: bool, probe: &ExeProbe) -> bool {
    !dir_writable || *probe == ExeProbe::PermissionDenied
}

/// Espera o app principal fechar, com prazo curto e contagem
/// visível na janela (nada de ficar parado em 5% sem dizer por
/// quê). Sem permissão não espera: devolve erro na hora pra quem
/// chama elevar ou mostrar o botão de tentar como administrador.
fn wait_for_app_exit(exe: &Path, tx: &Sender<Msg>, timeout: std::time::Duration) -> Result<(), String> {
    let started = std::time::Instant::now();
    let mut last_shown = u64::MAX;
    loop {
        match probe_exe(exe) {
            ExeProbe::Writable => return Ok(()),
            ExeProbe::PermissionDenied => {
                return Err(
                    "sem permissão pra trocar o .exe nesta pasta (Program Files?) — precisa aceitar o UAC de administrador."
                        .to_string(),
                );
            }
            ExeProbe::Locked | ExeProbe::Other(_) => {
                let elapsed = started.elapsed();
                if elapsed >= timeout {
                    return Err(format!(
                        "o app principal não fechou em {}s — feche o cybergrunge video (confere se não ficou outra janela dele aberta) e tente de novo.",
                        timeout.as_secs()
                    ));
                }
                let secs = elapsed.as_secs();
                if secs != last_shown {
                    last_shown = secs;
                    let _ = tx.send(Msg::Status(
                        format!(
                            "Esperando o app principal fechar... ({}s de {}s)",
                            secs,
                            timeout.as_secs()
                        ),
                        0.05,
                    ));
                }
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
        }
    }
}

/// Eleva via UAC agora (status visível antes) ou falha rápido.
/// Ok(()) = processo elevado assumiu e este pode fechar.
fn elevate_or_fail(args: &Args, tx: &Sender<Msg>) -> Result<(), String> {
    let _ = tx.send(Msg::Status(
        "A pasta do app precisa de permissão de administrador — aceita o aviso do Windows (UAC) pra continuar...".to_string(),
        0.03,
    ));
    relaunch_elevated(args)
}

fn cargo_version(args: &Args) -> Result<String, String> {
    let out = cargo_cmd(args)
        .arg("--version")
        .output()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                "o cargo (Rust) não está instalado neste computador. Instale o Rust em https://rustup.rs e tente de novo — sem ele não dá p/ compilar a nova versão.".to_string()
            } else {
                format!("não consegui rodar o cargo: {}", e)
            }
        })?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err("o cargo respondeu com erro — reinstale o Rust e tente de novo.".to_string())
    }
}

/// Baixa um arquivo por HTTP com o curl (vem no Windows 10+ e no
/// Linux — sem depender de git).
fn download_file(url: &str, dest: &Path) -> Result<(), String> {
    let status = std::process::Command::new("curl")
        .args(["-fsSL", "--max-time", "180", "-o"])
        .arg(dest)
        .arg(url)
        .status()
        .map_err(|e| format!("não consegui rodar o curl: {}", e))?;
    if !status.success() {
        return Err("download falhou — sem internet?".to_string());
    }
    Ok(())
}

/// Extrai o zip com o tar (vem no Windows 10+ e no Linux).
fn extract_zip(zip: &Path, dest: &Path) -> Result<(), String> {
    let out = std::process::Command::new("tar")
        .arg("-xf")
        .arg(zip)
        .arg("-C")
        .arg(dest)
        .output()
        .map_err(|e| format!("não consegui rodar o tar: {}", e))?;
    if !out.status.success() {
        return Err(format!(
            "não consegui extrair o zip: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

/// Compila mostrando a saída do cargo ao vivo na janela (sem isso a
/// barra fica parada em 60% por minutos e parece travada — a 1ª
/// compilação baixa e compila todas as dependências). Se o cargo
/// estiver esperando o lock de outra compilação, avisa em português.
fn cargo_build(args: &Args, project_dir: &Path, target_dir: &Path, tx: &Sender<Msg>) -> Result<(), String> {
    // limpa só o nosso pacote: cache incremental velho já misturou
    // versão antiga com nova e quebrou a compilação (E0004)
    let _ = cargo_cmd(args)
        .args(["clean", "--release", "-p", "cybergrunge-video"])
        .current_dir(project_dir)
        .env("CARGO_TARGET_DIR", target_dir)
        .status();
    // --offline primeiro: dependências já estão no cache do cargo,
    // sem esperar o índice da internet. Se faltar algo, tenta online.
    match cargo_build_once(args, project_dir, target_dir, true, tx) {
        Ok(()) => Ok(()),
        Err(_) => cargo_build_once(args, project_dir, target_dir, false, tx),
    }
}

fn cargo_build_once(args: &Args, project_dir: &Path, target_dir: &Path, offline: bool, tx: &Sender<Msg>) -> Result<(), String> {
    use std::io::{BufRead, BufReader};
    let mut cmd = cargo_cmd(args);
    cmd.args(["build", "--release"]);
    if offline {
        cmd.arg("--offline");
    }
    let mut child = cmd
        .env("CARGO_TERM_COLOR", "never")
        .env("CARGO_TARGET_DIR", target_dir)
        .env("CARGO_INCREMENTAL", "1")
        .current_dir(project_dir)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                "o cargo (Rust) não está instalado neste computador. Instale o Rust em https://rustup.rs e tente de novo.".to_string()
            } else {
                format!("não consegui rodar o cargo: {}", e)
            }
        })?;
    let started = std::time::Instant::now();
    let mut tail: Vec<String> = Vec::new();
    let mut compiled = 0usize;
    if let Some(stderr) = child.stderr.take() {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            let l = line.trim().to_string();
            if l.is_empty() {
                continue;
            }
            tail.push(l.clone());
            if tail.len() > 8 {
                tail.remove(0);
            }
            let secs = started.elapsed().as_secs();
            if l.contains("Blocking waiting for file lock") {
                let _ = tx.send(Msg::Status(
                    "Outra compilação do cargo está rodando e travou a pasta — esperando ela terminar (fecha qualquer outro atualizador/cargo aberto)...".to_string(),
                    0.6,
                ));
            } else if let Some(rest) = l.strip_prefix("Compiling ") {
                compiled += 1;
                let crate_name = rest.split_whitespace().next().unwrap_or(rest);
                // progresso anda de 60% a 84% conforme compila
                let p = 0.6 + (compiled as f32).min(120.0) / 120.0 * 0.24;
                let _ = tx.send(Msg::Status(
                    format!("Compilando {} ({} pacotes, {}s)...", crate_name, compiled, secs),
                    p,
                ));
            } else if l.starts_with("Downloading") || l.starts_with("Updating") || l.starts_with("Downloaded") {
                let _ = tx.send(Msg::Status(
                    format!("Baixando dependências do Rust ({}s)...", secs),
                    0.6,
                ));
                let _ = tx.send(Msg::Log(l));
            } else {
                let _ = tx.send(Msg::Log(l));
            }
        }
    }
    let status = child
        .wait()
        .map_err(|e| format!("não consegui esperar o cargo: {}", e))?;
    if status.success() {
        let _ = tx.send(Msg::Log(format!(
            "compilação pronta em {}s",
            started.elapsed().as_secs()
        )));
        return Ok(());
    }
    Err(format!("a compilação falhou:\n{}", tail.join("\n")))
}

/// Instala o .exe novo: backup do antigo, cópia do novo, atualizador
/// novo como `.new` (o app principal troca na próxima abertura) e,
/// se a pasta for de desenvolvimento (tem Cargo.toml + src/), copia
/// o fonte novo junto.
fn install(exe: &Path, dir: &Path, project_dir: &Path, target_dir: &Path) -> Result<(), String> {
    let new_exe = {
        let cand = target_dir.join("release/cybergrunge-video.exe");
        if cand.is_file() {
            cand
        } else {
            target_dir.join("release/cybergrunge-video")
        }
    };
    if !new_exe.is_file() {
        return Err(
            "a compilação terminou, mas o .exe novo não apareceu em target/release.".to_string(),
        );
    }
    let backup = exe.with_extension("exe.bak");
    if exe.is_file() {
        std::fs::copy(exe, &backup)
            .map_err(|e| format!("não consegui fazer backup do .exe antigo: {}", e))?;
    }
    if let Err(e) = std::fs::copy(&new_exe, exe) {
        // Restaura o backup p/ nunca deixar o usuário sem app.
        let _ = std::fs::copy(&backup, exe);
        return Err(format!("não consegui instalar o .exe novo: {}", e));
    }
    // Atualizador novo: não dá p/ substituir o que está rodando, então
    // fica como `.new` e o app principal troca na próxima abertura.
    let new_updater = {
        let cand = target_dir.join("release/cybergrunge-video-updater.exe");
        if cand.is_file() {
            Some(cand)
        } else {
            let cand2 = target_dir.join("release/cybergrunge-video-updater");
            if cand2.is_file() {
                Some(cand2)
            } else {
                None
            }
        }
    };
    if let Some(nu) = new_updater {
        let (dest, old, new) = if exe.extension().map(|e| e == "exe").unwrap_or(false) {
            (
                dir.join("cybergrunge-video-updater.exe"),
                dir.join("cybergrunge-video-updater.exe.old"),
                dir.join("cybergrunge-video-updater.exe.new"),
            )
        } else {
            (
                dir.join("cybergrunge-video-updater"),
                dir.join("cybergrunge-video-updater.old"),
                dir.join("cybergrunge-video-updater.new"),
            )
        };
        // Troca o atualizador de verdade, mesmo ele rodando: no
        // Windows dá pra RENOMEAR o .exe em execução (não dá pra
        // apagar/sobrescrever). Sem isso, em Program Files o .new
        // nunca era trocado pelo app comum e o atualizador velho
        // ficava pra sempre. O app apaga o .old na próxima abertura.
        let _ = std::fs::remove_file(&old);
        if dest.is_file() && std::fs::rename(&dest, &old).is_ok() {
            if std::fs::copy(&nu, &dest).is_err() {
                let _ = std::fs::rename(&old, &dest);
                let _ = std::fs::copy(&nu, &new);
            }
        } else if std::fs::copy(&nu, &dest).is_err() {
            let _ = std::fs::copy(&nu, &new);
        }
    }
    // Pasta de dev: o fonte novo acompanha o .exe novo.
    if dir.join("Cargo.toml").is_file() && dir.join("src").is_dir() {
        for name in ["Cargo.toml", "Cargo.lock", "README.md", "VERSION", "build.rs",
             "cybergrunge-video-setup.nsi", "cybergrunge-video-setup.iss", ".gitignore"] {
            let _ = std::fs::copy(project_dir.join(name), dir.join(name));
        }
        copy_rs_recursive(&project_dir.join("src"), &dir.join("src"));
        let _ = std::fs::create_dir_all(dir.join("assets"));
        let _ = std::fs::copy(
            project_dir.join("assets/icon.ico"),
            dir.join("assets/icon.ico"),
        );
    }
    Ok(())
}

/// Copia os .rs de uma pasta p/ outra, incluindo subpastas
/// (src/bin/updater.rs).
fn copy_rs_recursive(from: &Path, to: &Path) {
    let _ = std::fs::create_dir_all(to);
    if let Ok(rd) = std::fs::read_dir(from) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if let Some(name) = p.file_name() {
                    copy_rs_recursive(&p, &to.join(name));
                }
            } else if p.extension().map(|x| x == "rs").unwrap_or(false) {
                if let Some(fname) = p.file_name() {
                    let _ = std::fs::copy(&p, to.join(fname));
                }
            }
        }
    }
}

/// Completa cache/cargo do usuário original (antes de elevar, pra
/// atravessar o UAC) — chamado na UI também, pro botão "tentar
/// como administrador" relançar com tudo pronto.
fn prepare_args(mut args: Args) -> Args {
    // Elevação REAL do processo, não só a flag --elevated: se o app
    // estava aberto como administrador, este atualizador herdou a
    // elevação sem a flag — e relançava o app elevado de novo
    // (arrastar arquivo bloqueado pra sempre). Detectando aqui, o
    // relançamento volta pelo Explorer, como usuário comum, e o
    // pré-voo não pede UAC à toa.
    if elevation::is_elevated() {
        args.elevated = true;
    }
    if args.cache.is_none() {
        args.cache = Some(choose_cache_dir(
            &args.dir,
            &appdata::user_data_dir(),
            dir_writable,
        ));
    }
    if args.cargo.is_none() {
        args.cargo = find_cargo();
    }
    if args.cargo_home.is_none() {
        args.cargo_home = std::env::var_os("CARGO_HOME").map(PathBuf::from).or_else(|| {
            std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .map(|p| PathBuf::from(p).join(".cargo"))
        });
    }
    if args.rustup_home.is_none() {
        args.rustup_home = std::env::var_os("RUSTUP_HOME").map(PathBuf::from).or_else(|| {
            std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .map(|p| PathBuf::from(p).join(".rustup"))
        });
    }
    args
}

/// O pipeline inteiro, rodando na thread de fundo.
fn run_update(args: Args, tx: Sender<Msg>) {
    let send = |m: Msg| {
        let _ = tx.send(m);
    };
    let fail = |tx: &Sender<Msg>, e: String| {
        let _ = tx.send(Msg::Failed(e));
    };
    // Cache persistente: reaproveita a compilação anterior (target/)
    // em vez de recompilar todas as dependências do zero a cada
    // atualização — era isso que deixava o updater lento demais.
    let args = prepare_args(args);
    // PRÉ-VOO antes de qualquer escrita/download: pasta ou .exe
    // sem permissão eleva via UAC AGORA (3%), em vez de travar em
    // 5% esperando uma escrita que nunca vem. Recusou o UAC =
    // erro claro na hora, com botão de tentar como administrador.
    if cfg!(windows) && !args.elevated && needs_elevation(dir_writable(&args.dir), &probe_exe(&args.exe)) {
        match elevate_or_fail(&args, &tx) {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                fail(&tx, e);
                return;
            }
        }
    }
    let cache = args.cache.clone().unwrap();
    let work = if std::fs::create_dir_all(&cache).is_ok() && dir_writable(&cache) {
        cache
    } else {
        let w = std::env::temp_dir().join("cybergrunge-video-update-cache");
        let _ = std::fs::create_dir_all(&w);
        w
    };
    let target_dir = work.join("target");

    send(Msg::Status("Esperando o app principal fechar...".to_string(), 0.05));
    if let Err(e) = wait_for_app_exit(&args.exe, &tx, std::time::Duration::from_secs(15)) {
        // Sem permissão descoberto aqui (ex.: .exe com ACL própria
        // numa pasta gravável): eleva na hora em vez de travar.
        if cfg!(windows) && !args.elevated && e.contains("sem permissão") {
            match elevate_or_fail(&args, &tx) {
                Ok(()) => std::process::exit(0),
                Err(e2) => fail(&tx, e2),
            }
        } else {
            fail(&tx, e);
        }
        return;
    }
    send(Msg::Status("Verificando o cargo (Rust)...".to_string(), 0.15));
    match cargo_version(&args) {
        Ok(v) => send(Msg::Log(format!("cargo encontrado: {}", v))),
        Err(e) => {
            fail(&tx, e);
            return;
        }
    }
    send(Msg::Status("Baixando a nova versão do GitHub...".to_string(), 0.3));
    let zip = work.join("main.zip");
    if let Err(e) = download_file(REPO_ZIP_URL, &zip) {
        fail(&tx, e);
        return;
    }
    send(Msg::Log(format!(
        "zip baixado ({} KB)",
        zip.metadata().map(|m| m.len() / 1024).unwrap_or(0)
    )));
    send(Msg::Status("Extraindo os arquivos...".to_string(), 0.45));
    if let Err(e) = extract_zip(&zip, &work) {
        fail(&tx, e);
        return;
    }
    let project_dir = work.join("cybergrunge-video-main");
    if !project_dir.join("Cargo.toml").is_file() {
        fail(
            &tx,
            "o zip baixado não tem o projeto (Cargo.toml) — tente de novo.".to_string(),
        );
        return;
    }
    send(Msg::Status(
        "Compilando a nova versão (isso pode levar alguns minutos)...".to_string(),
        0.6,
    ));
    if let Err(e) = cargo_build(&args, &project_dir, &target_dir, &tx) {
        fail(&tx, e);
        return;
    }
    send(Msg::Status("Instalando a nova versão...".to_string(), 0.85));
    if let Err(e) = install(&args.exe, &args.dir, &project_dir, &target_dir) {
        fail(&tx, e);
        return;
    }
    // cache fica: próxima atualização compila só o que mudou
    send(Msg::Status("Abrindo o app atualizado...".to_string(), 1.0));
    match launch_app(&args.exe, args.elevated) {
        Ok(_) => {
            send(Msg::Done);
        }
        Err(e) => {
            fail(
                &tx,
                format!(
                    "a nova versão foi instalada, mas não consegui abrir o app: {} — abra o cybergrunge-video.exe na pasta.",
                    e
                ),
            );
        }
    }
}

/// Abre o app principal. Se este atualizador está elevado (UAC),
/// abre pelo Explorer pra o app voltar a rodar como usuário
/// comum — app como admin quebra arrastar arquivo do Explorer
/// pra timeline e grava prefs na pasta protegida. Ninguém precisa
/// marcar "executar como administrador" no app: só instalador e
/// atualizador pedem UAC, na hora de trocar o .exe.
fn launch_app(exe: &Path, elevated: bool) -> std::io::Result<()> {
    if elevated && cfg!(windows) {
        // Limpa a flag RUNASADMIN antes: com ela marcada nas
        // propriedades, até o lançamento pelo Explorer eleva de
        // novo (com UAC) e o app volta administrador.
        if elevation::relaunch_unelevated(exe).is_ok() {
            return Ok(());
        }
        // Explorer falhou: abrir direto (elevado) é melhor que não
        // abrir — o banner do app explica e oferece reiniciar sem
        // administrador.
    }
    std::process::Command::new(exe).spawn().map(|_| ())
}

enum State {
    Running,
    Failed(String),
    Done,
}

struct UpdaterApp {
    rx: Receiver<Msg>,
    args: Args,
    status: String,
    progress: f32,
    logs: Vec<String>,
    state: State,
}

impl UpdaterApp {
    fn new(args: Args) -> Self {
        let args = prepare_args(args);
        let (tx, rx) = channel();
        let args2 = args.clone();
        std::thread::spawn(move || run_update(args2, tx));
        UpdaterApp {
            rx,
            args,
            status: "Começando...".to_string(),
            progress: 0.0,
            logs: Vec::new(),
            state: State::Running,
        }
    }

    fn retry(&mut self) {
        let (tx, rx) = channel();
        self.rx = rx;
        let args = self.args.clone();
        std::thread::spawn(move || run_update(args, tx));
        self.status = "Começando de novo...".to_string();
        self.progress = 0.0;
        self.state = State::Running;
    }

    fn open_old_app(&self) {
        // O .exe antigo está intacto (o backup só é substituído depois
        // que a compilação dá certo); se o .exe sumiu, tenta o .bak.
        let exe = if self.args.exe.is_file() {
            self.args.exe.clone()
        } else {
            self.args.exe.with_extension("exe.bak")
        };
        let _ = launch_app(&exe, self.args.elevated);
        std::process::exit(0);
    }
}

impl eframe::App for UpdaterApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Status(s, p) => {
                    self.status = s;
                    self.progress = p;
                }
                Msg::Log(l) => {
                    self.logs.push(l);
                    if self.logs.len() > 30 {
                        self.logs.remove(0);
                    }
                }
                Msg::Failed(e) => {
                    self.state = State::Failed(e);
                }
                Msg::Done => {
                    self.state = State::Done;
                    std::process::exit(0);
                }
            }
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading(format!(
                "Atualizando o cybergrunge video{}",
                if !self.args.version.is_empty() {
                    format!(" para a v{}", self.args.version)
                } else {
                    String::new()
                }
            ));
            ui.add_space(8.0);
            ui.label(&self.status);
            ui.add_space(4.0);
            ui.add(egui::ProgressBar::new(self.progress).show_percentage());
            ui.add_space(8.0);
            match &self.state {
                State::Running => {
                    ui.label("Não feche esta janela — o app principal já fechou e volta sozinho quando terminar.");
                    if !self.logs.is_empty() {
                        ui.separator();
                        egui::ScrollArea::vertical().max_height(120.0).show(ui, |ui| {
                            for l in &self.logs {
                                ui.label(l);
                            }
                        });
                    }
                    ctx.request_repaint();
                }
                State::Failed(e) => {
                    ui.colored_label(
                        egui::Color32::from_rgb(255, 100, 100),
                        format!("Não consegui atualizar: {}", e),
                    );
                    ui.label("O app antigo continua intacto — nada foi apagado.");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("🔄  Tentar de novo").clicked() {
                            self.retry();
                        }
                        if cfg!(windows) && !self.args.elevated
                            && ui.button("Tentar como administrador").clicked()
                        {
                            match relaunch_elevated(&self.args) {
                                Ok(()) => std::process::exit(0),
                                Err(e) => self.state = State::Failed(e),
                            }
                        }
                        if ui.button("Abrir o app antigo").clicked() {
                            self.open_old_app();
                        }
                    });
                }
                State::Done => {
                    ui.label("Pronto! Abrindo o app atualizado...");
                }
            }
        });
    }
}

fn main() -> eframe::Result<()> {
    let Some(args) = parse_args() else {
        eprintln!("uso: cybergrunge-video-updater --exe <caminho do cybergrunge-video.exe> --dir <pasta> [--version <n>]");
        std::process::exit(1);
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([520.0, 380.0])
            .with_title("Atualizando o cybergrunge video"),
        ..Default::default()
    };
    eframe::run_native(
        "cybergrunge-video-updater",
        options,
        Box::new(|cc| {
            // mesmo visual do manual Purple Cybergrunge
            let mut visuals = egui::Visuals::dark();
            visuals.panel_fill = egui::Color32::from_rgb(0x15, 0x14, 0x1B);
            visuals.window_fill = egui::Color32::from_rgb(0x15, 0x14, 0x1B);
            visuals.extreme_bg_color = egui::Color32::from_rgb(0x09, 0x09, 0x0D);
            visuals.override_text_color =
                Some(egui::Color32::from_rgb(0xF2, 0xF0, 0xF5));
            visuals.selection.bg_fill = egui::Color32::from_rgb(0xA8, 0x55, 0xF7);
            cc.egui_ctx.set_visuals(visuals);
            Ok(Box::new(UpdaterApp::new(args)))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_stays_beside_exe_when_writable() {
        let dir = Path::new(r"C:\Users\v\AppData\Local\Programs\cybergrunge-video");
        let user = Path::new(r"C:\Users\v\AppData\Local\cybergrunge-video");
        assert_eq!(
            choose_cache_dir(dir, user, |_| true),
            dir.join(".cgv-update-cache")
        );
    }

    #[test]
    fn permission_denied_elevates_instead_of_waiting() {
        // O travamento em 5%: sem permissão não é "app aberto".
        assert!(needs_elevation(true, &ExeProbe::PermissionDenied));
        assert!(needs_elevation(false, &ExeProbe::Writable));
        assert!(!needs_elevation(true, &ExeProbe::Locked));
        assert!(!needs_elevation(true, &ExeProbe::Writable));
        assert_eq!(
            classify_open_error(std::io::ErrorKind::PermissionDenied, None),
            ExeProbe::PermissionDenied
        );
    }

    #[test]
    fn wait_for_app_exit_times_out_fast_and_visibly() {
        let (tx, rx) = channel();
        // Pasta como "exe": abrir pra escrita falha sempre (não é
        // permissão) -> espera só até o prazo e erra dizendo o quê.
        let dir = std::env::temp_dir();
        let err = wait_for_app_exit(&dir, &tx, std::time::Duration::from_millis(300))
            .unwrap_err();
        assert!(err.contains("não fechou"), "{err}");
        // E avisou o progresso em vez de ficar parado em 5%.
        assert!(rx.try_iter().any(|m| matches!(m, Msg::Status(_, p) if (p - 0.05).abs() < 0.001)));
    }

    #[test]
    fn cache_falls_back_to_user_dir_when_protected() {
        let dir = Path::new(r"C:\Program Files\cybergrunge-video");
        let user = Path::new(r"C:\Users\v\AppData\Local\cybergrunge-video");
        assert_eq!(
            choose_cache_dir(dir, user, |_| false),
            user.join(".cgv-update-cache")
        );
    }
}
