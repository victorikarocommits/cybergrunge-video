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
        // O .ico é binário e não sobe pelo push de texto: ele vai
        // como assets/icon.ico.b64 e é recriado aqui antes de embutir.
        if !std::path::Path::new("assets/icon.ico").exists() {
            if let Ok(b64) = std::fs::read_to_string("assets/icon.ico.b64") {
                let bytes = decode_b64(&b64);
                if !bytes.is_empty() {
                    let _ = std::fs::create_dir_all("assets");
                    let _ = std::fs::write("assets/icon.ico", bytes);
                }
            }
        }
        println!("cargo:rerun-if-changed=assets/icon.ico.b64");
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

fn decode_b64(s: &str) -> Vec<u8> {
    let mut vals = Vec::new();
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => continue,
        };
        vals.push(v);
    }
    let mut out = Vec::with_capacity(vals.len() * 3 / 4);
    for chunk in vals.chunks(4) {
        let n = chunk.len();
        if n < 2 { break; }
        let mut acc: u32 = 0;
        for i in 0..4 {
            acc = (acc << 6) | *chunk.get(i).unwrap_or(&0) as u32;
        }
        out.push((acc >> 16) as u8);
        if n > 2 { out.push((acc >> 8) as u8); }
        if n > 3 { out.push(acc as u8); }
    }
    out
}
