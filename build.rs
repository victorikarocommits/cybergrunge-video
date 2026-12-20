// build.rs — ícone do .exe no Windows (v1).
// Embute o assets/icon.ico no executável (Explorer, atalhos e barra
// de tarefas mostram o ícone). Só roda quando o alvo é Windows
// (TARGET contém "windows"); no Linux não faz nada. Se o compilador
// de recursos não estiver disponível (ex.: cross-compile sem o
// windres do MinGW, ou Windows sem o SDK), só avisa — o build
// continua, sem ícone.
fn main() {
    let target = std::env::var("TARGET").unwrap_or_default();
    if target.contains("windows") {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        // No Linux, o windres do MinGW se chama
        // x86_64-w64-mingw32-windres (o padrão "windres" não existe no
        // PATH) — aponta explicitamente quando ele existir.
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
            && std::process::Command::new("x86_64-w64-mingw32-windres")
                .arg("--version")
                .output()
                .is_ok()
        {
            res.set_windres_path("x86_64-w64-mingw32-windres");
        }
        match res.compile() {
            Ok(()) => {
                // No alvo GNU (MinGW), o winres empacota o recurso num
                // .a estático e o ld descarta o objeto (ele não define
                // símbolos) — o .exe sairia sem a seção .rsrc. Linkar
                // o resource.o direto na linha de comando resolve:
                // objeto passado assim sempre entra no .exe. (No MSVC
                // o caminho do winres já funciona, então não mexe.)
                if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
                    if let Ok(out) = std::env::var("OUT_DIR") {
                        let obj = format!("{}/resource.o", out);
                        if std::path::Path::new(&obj).exists() {
                            println!("cargo:rustc-link-arg={}", obj);
                        }
                    }
                }
            }
            Err(e) => {
                println!("cargo:warning=winres: não consegui embutir o ícone ({}). O .exe vai sem ícone — no Windows, compile com o Windows SDK instalado.", e);
            }
        }
    }
}
