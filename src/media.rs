//! Ponte com o FFmpeg: probe, prévia em streaming, áudio da prévia,
//! miniaturas e download do FFmpeg quando ele não existe na máquina.

use crate::effects::Frame;
use crate::model::{AudioVisual, Clip, FitMode, MediaKind, IMAGE_EXTS};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, TrySendError};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub fn hide_console(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let _ = cmd;
}

fn exe_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// Procura a ferramenta: pasta do app, pasta bin/, pasta de
/// dados do usuário (onde o FFmpeg baixa quando o app está em
/// Program Files), variável de ambiente, PATH.
pub fn tool_path(name: &str) -> PathBuf {
    let mut dirs = Vec::new();
    if let Some(dir) = crate::appdata::exe_dir() {
        dirs.push(dir);
    }
    let data = crate::appdata::data_dir();
    if !dirs.contains(&data) {
        dirs.push(data);
    }
    for dir in dirs {
        for cand in [dir.join(exe_name(name)), dir.join("bin").join(exe_name(name))] {
            if cand.exists() {
                return cand;
            }
        }
    }
    if let Ok(p) = std::env::var(format!("CYBERGRUNGE_{}", name.to_uppercase())) {
        return PathBuf::from(p);
    }
    PathBuf::from(exe_name(name))
}

pub fn tool_available(name: &str) -> bool {
    let mut cmd = Command::new(tool_path(name));
    cmd.arg("-version").stdout(Stdio::null()).stderr(Stdio::null());
    hide_console(&mut cmd);
    cmd.status().map(|s| s.success()).unwrap_or(false)
}

#[derive(Clone, Debug)]
pub struct MediaInfo {
    pub kind: MediaKind,
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    pub has_audio: bool,
    pub has_alpha: bool,
    pub codec: String,
}

/// Pixel format com canal alpha (yuva420p do VP9 transparente,
/// rgba/bgra de PNG, pal8 de GIF...).
pub fn pix_fmt_has_alpha(pix_fmt: &str) -> bool {
    matches!(
        pix_fmt,
        "yuva420p" | "yuva422p" | "yuva444p" | "yuva420p10le" | "yuva422p10le"
            | "yuva444p10le" | "yuva420p12le" | "yuva422p12le" | "yuva444p12le"
            | "rgba" | "bgra" | "argb" | "abgr" | "rgbaf16le" | "rgbaf32le"
            | "ya8" | "ya16le" | "ya16be" | "pal8" | "gbrap" | "gbrap10le"
            | "gbrap12le" | "gbrapf32le"
    )
}

/// Extensão normalizada (minúscula, sem ponto): "VIDEO.MP4" e
/// "musica.Mp3" entram igual aos minúsculos.
pub fn normalized_ext(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().trim().to_lowercase())
        .unwrap_or_default()
}

/// Arquivo ainda baixando no navegador: Chrome usa .crdownload,
/// Firefox .part, Edge/Safari .download. Importar esse caminho é
/// armadilha: quando o download termina o navegador RENOMEIA o
/// arquivo e o clipe fica apontando pra um caminho que sumiu —
/// era parte do "às vezes vai, às vezes não". Recusa com aviso
/// claro pra arrastar de novo quando terminar.
pub fn is_temp_download(path: &Path) -> bool {
    matches!(
        normalized_ext(path).as_str(),
        "crdownload" | "part" | "download" | "partial" | "opdownload" | "tmpdownload"
    )
}

/// Classificação por CONTEÚDO (streams/codec), não pela extensão:
/// áudio de pasta normal entra mesmo com extensão estranha ou
/// maiúscula, e vídeo baixado sem extensão certa também. A
/// extensão só ajuda a reconhecer imagem parada.
pub fn classify_media(
    ext: &str,
    codec: &str,
    has_video: bool,
    has_audio: bool,
    nb_frames: u64,
    duration: f64,
) -> Option<MediaKind> {
    const IMAGE_CODECS: &[&str] = &[
        "png", "mjpeg", "bmp", "webp", "tiff", "targa", "avif", "heic", "heif", "jpegxl",
        "qoi", "ppm", "pgm", "pbm", "pam", "dds", "pcx", "xbm", "xpm", "svg", "jpeg2000",
        "exr", "hdr", "ico",
    ];
    if ext == "gif" || codec == "gif" {
        Some(MediaKind::Gif)
    } else if has_audio && !has_video {
        Some(MediaKind::Audio)
    } else if has_video
        && (IMAGE_EXTS.contains(&ext)
            || IMAGE_CODECS.contains(&codec)
            || nb_frames == 1
            || (duration > 0.0 && duration <= 0.05))
    {
        Some(MediaKind::Image)
    } else if has_video {
        Some(MediaKind::Video)
    } else {
        None
    }
}

/// Duração da tag DURATION do Matroska ("00:01:23.456000000"),
/// quando o formato não traz duration numérica (webm/mkv de
/// download às vezes vêm assim e o vídeo era recusado).
pub fn parse_duration_tag(tag: &str) -> Option<f64> {
    let parts: Vec<&str> = tag.trim().split(':').collect();
    let secs = |t: &str| t.parse::<f64>().ok().filter(|v| *v >= 0.0);
    match parts.len() {
        3 => Some(secs(parts[0])? * 3600.0 + secs(parts[1])? * 60.0 + secs(parts[2])?),
        2 => Some(secs(parts[0])? * 60.0 + secs(parts[1])?),
        1 => secs(parts[0]),
        _ => None,
    }
}

fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

pub fn probe(path: &Path) -> Result<MediaInfo, String> {
    // Recusas claras ANTES do ffprobe: nada some em silêncio.
    if is_temp_download(path) {
        return Err(format!(
            "{} ainda está baixando no navegador — espera terminar e arrasta de novo",
            file_label(path)
        ));
    }
    match std::fs::metadata(path) {
        Err(_) => {
            return Err(format!(
                "{} não foi encontrado (o download pode ter sido movido ou ainda não terminou)",
                file_label(path)
            ))
        }
        Ok(m) if m.is_dir() => {
            return Err(format!("{} é uma pasta", file_label(path)));
        }
        Ok(m) if m.len() == 0 => {
            return Err(format!(
                "{} está vazio (0 bytes) — o download provavelmente não terminou",
                file_label(path)
            ));
        }
        Ok(_) => {}
    }
    // Arquivo recém-baixado pode estar travado pelo navegador por
    // um instante: tenta de novo algumas vezes em vez de recusar
    // na primeira. Arquivo inválido de verdade só demora ~0,5s a
    // mais pra mostrar o aviso.
    let mut last_err = String::new();
    for attempt in 0..3 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(250));
        }
        match probe_once(path) {
            Ok(info) => return Ok(info),
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}

fn probe_once(path: &Path) -> Result<MediaInfo, String> {
    let mut cmd = Command::new(tool_path("ffprobe"));
    cmd.args(["-v", "error", "-show_streams", "-show_format", "-of", "json"])
        .arg(path);
    hide_console(&mut cmd);
    let out = cmd.output().map_err(|e| format!("ffprobe não rodou: {e}"))?;
    if !out.status.success() {
        let reason = String::from_utf8_lossy(&out.stderr);
        let reason = reason.lines().next().unwrap_or("").trim();
        return Err(if reason.is_empty() {
            format!(
                "não consegui ler {} (pode estar travado, incompleto ou corrompido)",
                file_label(path)
            )
        } else {
            format!("não consegui ler {}: {reason}", file_label(path))
        });
    }
    let v: serde_json::Value =
        serde_json::from_slice(&out.stdout).map_err(|e| format!("ffprobe estranho: {e}"))?;
    let ext = normalized_ext(path);
    let mut width = 0u32;
    let mut height = 0u32;
    let mut has_audio = false;
    let mut has_video = false;
    let mut codec = String::new();
    let mut has_alpha = false;
    let mut nb_frames: u64 = 0;
    let mut stream_duration = 0.0f64;
    let mut fps = 0.0f64;
    if let Some(streams) = v["streams"].as_array() {
        for st in streams {
            // duração da tag DURATION (Matroska) vale pra qualquer stream
            if stream_duration <= 0.0 {
                if let Some(d) = st["tags"]["DURATION"]
                    .as_str()
                    .and_then(parse_duration_tag)
                {
                    stream_duration = d;
                }
            }
            match st["codec_type"].as_str() {
                Some("video") => {
                    // capa de álbum em MP3 etc. não é vídeo
                    if st["disposition"]["attached_pic"].as_i64() == Some(1) {
                        continue;
                    }
                    if !has_video {
                        has_video = true;
                        width = st["width"]
                            .as_u64()
                            .or_else(|| st["coded_width"].as_u64())
                            .unwrap_or(0) as u32;
                        height = st["height"]
                            .as_u64()
                            .or_else(|| st["coded_height"].as_u64())
                            .unwrap_or(0) as u32;
                        codec = st["codec_name"].as_str().unwrap_or("").to_string();
                        // VP9 transparente: pix_fmt vem yuv420p e o
                        // alpha mora na tag alpha_mode=1 do WebM
                        has_alpha = pix_fmt_has_alpha(st["pix_fmt"].as_str().unwrap_or(""))
                            || st["tags"]["alpha_mode"].as_str() == Some("1");
                        nb_frames = st["nb_frames"].as_str().and_then(|n| n.parse().ok()).unwrap_or(0);
                        if let Some(d) = st["duration"].as_str().and_then(|d| d.parse().ok()) {
                            stream_duration = stream_duration.max(d);
                        }
                        if let Some(rate) = st["avg_frame_rate"].as_str().or_else(|| st["r_frame_rate"].as_str()) {
                            if let Some((a, b)) = rate.split_once('/') {
                                let (a, b): (f64, f64) =
                                    (a.parse().unwrap_or(0.0), b.parse().unwrap_or(0.0));
                                if b > 0.0 {
                                    fps = a / b;
                                }
                            }
                        }
                    }
                }
                Some("audio") => has_audio = true,
                _ => {}
            }
        }
    }
    let mut duration = v["format"]["duration"]
        .as_str()
        .and_then(|d| d.parse::<f64>().ok())
        .unwrap_or(0.0);
    if duration <= 0.0 {
        duration = v["format"]["tags"]["DURATION"]
            .as_str()
            .and_then(parse_duration_tag)
            .unwrap_or(0.0);
    }
    if duration <= 0.0 {
        duration = stream_duration;
    }
    // sem duração em lugar nenhum, mas com frames e fps: estima
    if duration <= 0.0 && nb_frames > 1 && fps > 0.0 {
        duration = nb_frames as f64 / fps;
    }

    let Some(kind) = classify_media(&ext, &codec, has_video, has_audio, nb_frames, duration)
    else {
        return Err(format!(
            "{} não tem vídeo, imagem nem áudio que o FFmpeg entenda",
            file_label(path)
        ));
    };

    match kind {
        MediaKind::Audio => Ok(MediaInfo {
            kind,
            duration: if duration > 0.0 { duration } else { 5.0 },
            width: 1280,
            height: 720,
            has_audio: true,
            has_alpha: false,
            codec: String::new(),
        }),
        MediaKind::Image => Ok(MediaInfo { kind, duration: 0.0, width, height, has_audio: false, has_alpha, codec }),
        MediaKind::Gif => Ok(MediaInfo {
            kind,
            duration: if duration > 0.05 { duration } else { 3.0 },
            width,
            height,
            has_audio: false,
            has_alpha,
            codec: codec.clone(),
        }),
        MediaKind::Video => {
            if width == 0 {
                return Err(format!("{} não parece ter vídeo", file_label(path)));
            }
            // vídeo válido sem duração nos metadados entra com
            // duração provisória em vez de ser recusado em silêncio
            Ok(MediaInfo {
                kind,
                duration: if duration > 0.0 { duration } else { 5.0 },
                width,
                height,
                has_audio,
                has_alpha,
                codec,
            })
        }
        // texto gerado não vem de arquivo; probe nunca cai aqui
        MediaKind::Text => Ok(MediaInfo {
            kind,
            duration: 4.0,
            width: 1920,
            height: 1080,
            has_audio: false,
            has_alpha: false,
            codec: String::new(),
        }),
    }
}

/// Como decodificar frames de um clipe (prévia, miniatura e exportação
/// usam o mesmo caminho — o que você vê é o que exporta).
pub struct DecodeSpec<'a> {
    pub clip: &'a Clip,
    pub source_start: f64,
    pub source_len: Option<f64>,
    pub w: u32,
    pub h: u32,
    pub fps_src: f64,
    pub frames: Option<u64>,
    pub reverse: bool,
}

fn fit_chain(clip: &Clip, w: u32, h: u32) -> String {
    let mut pre: Vec<String> = Vec::new();
    match clip.rotation {
        90 => pre.push("transpose=1".into()),
        180 => pre.push("hflip,vflip".into()),
        270 => pre.push("transpose=2".into()),
        _ => {}
    }
    if clip.flip_h {
        pre.push("hflip".into());
    }
    if clip.flip_v {
        pre.push("vflip".into());
    }
    let pre = if pre.is_empty() { String::new() } else { format!("{},", pre.join(",")) };
    let zoom = if clip.crop_zoom > 1.01 {
        format!(",crop=iw/{:.3}:ih/{:.3},scale={w}:{h}", clip.crop_zoom, clip.crop_zoom)
    } else {
        String::new()
    };
    match clip.fit {
        FitMode::Fill => format!(
            "{pre}scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}{zoom}"
        ),
        FitMode::Fit => format!(
            "{pre}scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:{}{zoom}",
            // mídia transparente: barra transparente, não preta —
            // senão o fundo some mas a barra fica
            if clip_has_alpha(clip) { "black@0" } else { "black" }
        ),
        FitMode::BlurBg => format!(
            "split[a][b];[a]{pre}scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},gblur=sigma=24[bg];[b]{pre}scale={w}:{h}:force_original_aspect_ratio=decrease[fg];[bg][fg]overlay=(W-w)/2:(H-h)/2{zoom}"
        ),
    }
}

/// Decoder que entrega o alpha da fonte, se ela tiver alpha.
/// Projeto antigo não tem has_alpha/codec salvos: pra .webm sem
/// codec conhecido, confere uma vez no ffprobe (cache por caminho)
/// se é VP9/VP8 com alpha_mode — é o caso do CD 3D gerado antes.
fn alpha_decoder(clip: &Clip) -> Option<&'static str> {
    if clip.has_alpha {
        return match clip.video_codec.as_str() {
            "vp9" => Some("libvpx-vp9"),
            "vp8" => Some("libvpx"),
            _ => None,
        };
    }
    if !clip.video_codec.is_empty() || normalized_ext(&clip.path) != "webm" {
        return None;
    }
    use std::collections::HashMap;
    use std::sync::Mutex;
    static CACHE: Mutex<Option<HashMap<PathBuf, Option<&'static str>>>> = Mutex::new(None);
    let mut guard = CACHE.lock().ok()?;
    let cache = guard.get_or_insert_with(HashMap::new);
    if let Some(v) = cache.get(&clip.path) {
        return *v;
    }
    let found = probe(&clip.path).ok().and_then(|info| {
        if info.has_alpha {
            match info.codec.as_str() {
                "vp9" => Some("libvpx-vp9"),
                "vp8" => Some("libvpx"),
                _ => None,
            }
        } else {
            None
        }
    });
    cache.insert(clip.path.clone(), found);
    found
}

/// O clipe tem alpha utilizável (salvo no projeto ou detectado
/// no arquivo, projeto antigo)?
pub fn clip_has_alpha(clip: &Clip) -> bool {
    clip.has_alpha || alpha_decoder(clip).is_some()
}

pub fn decode_command(spec: &DecodeSpec) -> Command {
    decode_command_fmt(spec, "rgba")
}

/// Igual ao decode_command, mas o frame cru sai no formato
/// pedido ("rgba" pra processar, "yuv420p" pro caminho rápido
/// da exportação sem processamento).
pub fn decode_command_fmt(spec: &DecodeSpec, pix_fmt: &str) -> Command {
    let clip = spec.clip;
    let (w, h) = (spec.w, spec.h);
    let fps = spec.fps_src.max(0.1);
    let mut cmd = Command::new(tool_path("ffmpeg"));
    cmd.args(["-v", "error"]);

    // entrada por tipo de mídia
    match clip.kind {
        MediaKind::Text => {
            // clipe de texto gerado não tem arquivo: frame preto
            // sintético (o fundo/texto de verdade é desenhado em
            // Rust no process_clip_frame, com alpha)
            cmd.args([
                "-f",
                "lavfi",
                "-i",
                &format!("color=c=black:s={w}x{h}:r={fps:.4}"),
            ]);
            if let Some(len) = spec.source_len {
                cmd.args(["-t", &format!("{len:.3}")]);
            }
        }
        MediaKind::Image => {
            cmd.args(["-loop", "1", "-framerate", &format!("{fps:.4}"), "-i"]).arg(&clip.path);
            if let Some(len) = spec.source_len {
                cmd.args(["-t", &format!("{len:.3}")]);
            }
        }
        MediaKind::Gif => {
            cmd.args(["-stream_loop", "-1", "-i"]).arg(&clip.path);
            cmd.args(["-ss", &format!("{:.3}", spec.source_start)]);
            if let Some(len) = spec.source_len {
                cmd.args(["-t", &format!("{len:.3}")]);
            }
        }
        MediaKind::Video | MediaKind::Audio => {
            if clip.kind == MediaKind::Video {
                // VP9/VP8 com alpha: o decoder padrão (e o de
                // hardware) IGNORA o canal alpha e o fundo
                // transparente vira preto — só o libvpx entrega.
                match alpha_decoder(clip) {
                    Some(dec) => {
                        cmd.args(["-c:v", dec]);
                    }
                    None => {
                        cmd.args(["-hwaccel", "auto"]);
                    }
                }
            }
            cmd.args(["-ss", &format!("{:.3}", spec.source_start)]);
            if let Some(len) = spec.source_len {
                cmd.args(["-t", &format!("{len:.3}")]);
            }
            cmd.arg("-i").arg(&clip.path);
        }
    }

    // filtro que vira frame RGBA no tamanho do canvas
    let reverse = if spec.reverse { ",reverse" } else { "" };
    if clip.kind == MediaKind::Audio {
        let visual = match clip.audio_visual {
            AudioVisual::Wave => format!(
                "showwaves=s={w}x{h}:mode=cline:rate={fps:.4}:colors=magenta|cyan"
            ),
            AudioVisual::Spectrum => format!(
                "showspectrum=s={w}x{h}:mode=separate:color=channel:slide=scroll:scale=cbrt:gain=3,fps={fps:.4}"
            ),
            AudioVisual::Bars => format!(
                "showfreqs=s={w}x{h}:mode=bar:ascale=log:fscale=log:colors=magenta|cyan,fps={fps:.4}"
            ),
            // estilos novos: frame base barato, o desenho de verdade
            // é feito em Rust por cima (process_clip_frame)
            _ => format!(
                "showwaves=s={w}x{h}:mode=cline:rate={fps:.4}:colors=magenta|cyan"
            ),
        };
        let zoom = if clip.crop_zoom > 1.01 {
            format!(",crop=iw/{:.3}:ih/{:.3},scale={w}:{h}", clip.crop_zoom, clip.crop_zoom)
        } else {
            String::new()
        };
        let fc = format!("[0:a]{visual}{reverse}{zoom},format={pix_fmt}[v]");
        cmd.args(["-filter_complex", &fc, "-map", "[v]"]);
    } else {
        let chain = fit_chain(clip, w, h);
        if chain.contains(';') {
            // BlurBg usa filter_complex
            let fc = format!("[0:v]{chain}{reverse},fps={fps:.4},format={pix_fmt}[v]");
            cmd.args(["-filter_complex", &fc, "-map", "[v]"]);
        } else {
            let vf = format!("{chain}{reverse},fps={fps:.4}");
            cmd.args(["-vf", &vf, "-an"]);
        }
    }
    if let Some(frames) = spec.frames {
        cmd.args(["-frames:v", &frames.to_string()]);
    }
    cmd.args(["-f", "rawvideo", "-pix_fmt", pix_fmt, "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .stdin(Stdio::null());
    hide_console(&mut cmd);
    cmd
}

/// Miniatura 192x108 do clipe (RGBA cru).
pub fn thumbnail(clip: &Clip) -> Option<Frame> {
    let at = match clip.kind {
        MediaKind::Image => 0.0,
        // com loop, a miniatura fica dentro do trecho que repete
        _ => clip.source_time_at(1.0_f64.min(clip.duration() / 2.0)),
    };
    let spec = DecodeSpec {
        clip,
        source_start: at,
        source_len: None,
        w: 192,
        h: 108,
        fps_src: 30.0,
        frames: Some(1),
        reverse: false,
    };
    let out = decode_command(&spec).output().ok()?;
    if out.stdout.len() == 192 * 108 * 4 {
        let mut frame = Frame { w: 192, h: 108, data: out.stdout };
        if clip.kind == MediaKind::Audio && clip.audio_visual.is_custom() {
            let (amp, bands) = visualizer_levels(
                &clip.path,
                clip.in_sec,
                clip.loop_segment_len().unwrap_or(clip.out_sec - clip.in_sec),
                at - clip.in_sec,
            );
            crate::effects::draw_visualizer(
                &mut frame,
                clip.audio_visual,
                at - clip.in_sec,
                amp,
                &bands,
            );
        }
        if clip.kind == MediaKind::Text {
            // miniatura mostra o texto gerado, não o preto sintético
            let t = 1.0_f64.min(clip.duration() / 2.0);
            crate::effects::process_clip_frame(
                &mut frame,
                clip,
                t,
                t,
                &mut crate::effects::FxState::default(),
            );
            // sobre fundo escuro pra enxergar o transparente
            for px in frame.data.chunks_exact_mut(4) {
                let a = px[3] as f32 / 255.0;
                for c in 0..3 {
                    px[c] = (px[c] as f32 * a + 24.0 * (1.0 - a)) as u8;
                }
                px[3] = 255;
            }
        }
        Some(frame)
    } else {
        None
    }
}

/// Extrai o frame atual pra um PNG (congelar frame).
pub fn extract_frame_png(clip: &Clip, source_t: f64, w: u32, h: u32, out: &Path) -> Result<(), String> {
    let spec = DecodeSpec {
        clip,
        source_start: source_t,
        source_len: None,
        w,
        h,
        fps_src: 30.0,
        frames: Some(1),
        reverse: false,
    };
    let mut output = decode_command(&spec)
        .output()
        .map_err(|e| format!("ffmpeg não rodou: {e}"))?;
    if output.stdout.len() != (w * h * 4) as usize {
        return Err("não consegui extrair o frame".into());
    }
    if clip.kind == MediaKind::Audio && clip.audio_visual.is_custom() {
        let mut frame = Frame {
            w,
            h,
            data: std::mem::take(&mut output.stdout),
        };
        let (amp, bands) = visualizer_levels(
            &clip.path,
            clip.in_sec,
            clip.loop_segment_len().unwrap_or(clip.out_sec - clip.in_sec),
            source_t - clip.in_sec,
        );
        crate::effects::draw_visualizer(
            &mut frame,
            clip.audio_visual,
            source_t - clip.in_sec,
            amp,
            &bands,
        );
        output.stdout = frame.data;
    }
    // BMP 32-bit simples (sem precisar de encoder de PNG)
    let mut bmp: Vec<u8> = Vec::with_capacity(54 + output.stdout.len());
    let file_size = 54 + output.stdout.len() as u32;
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&file_size.to_le_bytes());
    bmp.extend_from_slice(&[0; 4]);
    bmp.extend_from_slice(&54u32.to_le_bytes());
    bmp.extend_from_slice(&40u32.to_le_bytes());
    bmp.extend_from_slice(&(w as i32).to_le_bytes());
    bmp.extend_from_slice(&(-(h as i32)).to_le_bytes()); // top-down
    bmp.extend_from_slice(&1u16.to_le_bytes());
    bmp.extend_from_slice(&32u16.to_le_bytes());
    bmp.extend_from_slice(&[0; 24]);
    for px in output.stdout.chunks(4) {
        bmp.extend_from_slice(&[px[2], px[1], px[0], 255]);
    }
    std::fs::write(out, bmp).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- prévia

pub enum PreviewCmd {
    Start {
        /// Geração do stream: frames de gerações antigas (fila de
        /// antes de um seek/loop) são descartados pela UI.
        gen: u64,
        clip: Clip,
        source_start: f64,
        local_start: f64,
        timeline_start: f64,
        w: u32,
        h: u32,
        playing: bool,
    },
    Stop,
}

pub struct PreviewFrame {
    pub gen: u64,
    pub clip_id: u64,
    pub timeline_t: f64,
    pub local_t: f64,
    pub frame: Frame,
}

pub struct Preview {
    pub cmd_tx: Sender<PreviewCmd>,
    pub frame_rx: Receiver<PreviewFrame>,
}

pub fn spawn_preview() -> Preview {
    let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<PreviewCmd>();
    let (frame_tx, frame_rx) = std::sync::mpsc::sync_channel::<PreviewFrame>(3);
    std::thread::spawn(move || preview_thread(cmd_rx, frame_tx));
    Preview { cmd_tx, frame_rx }
}

fn preview_thread(cmd_rx: Receiver<PreviewCmd>, frame_tx: SyncSender<PreviewFrame>) {
    let mut pending: Option<PreviewCmd> = None;
    loop {
        let cmd = match pending.take() {
            Some(c) => c,
            None => match cmd_rx.recv() {
                Ok(c) => c,
                Err(_) => return,
            },
        };
        if let PreviewCmd::Start { gen, clip, source_start, local_start, timeline_start, w, h, playing } = cmd {
            pending = run_preview_stream(
                &cmd_rx, &frame_tx, gen, &clip, source_start, local_start, timeline_start, w, h, playing,
            );
        }
    }
}

/// Roda um stream de prévia. Retorna o próximo comando se foi interrompido.
/// Clipe esticado além da fonte (loop): quando o decoder chega no
/// fim do trecho, reabre no in_sec e repete — é assim que um vídeo
/// de 6s esticado até 2min toca o mesmo trecho várias vezes.
#[allow(clippy::too_many_arguments)]
fn run_preview_stream(
    cmd_rx: &Receiver<PreviewCmd>,
    frame_tx: &SyncSender<PreviewFrame>,
    gen: u64,
    clip: &Clip,
    source_start: f64,
    local_start: f64,
    timeline_start: f64,
    w: u32,
    h: u32,
    playing: bool,
) -> Option<PreviewCmd> {
    let frame_bytes = (w * h * 4) as usize;
    let started = Instant::now();
    let mut i: u64 = 0;
    let mut cycle_start = source_start;
    'cycles: loop {
        let local_now = local_start + i as f64 / 30.0;
        let remaining_timeline = (clip.duration() - local_now).max(0.0);
        let source_len = match clip.kind {
            MediaKind::Image => None,
            _ if clip.loop_active() || clip.kind == MediaKind::Gif => {
                // só até o fim deste ciclo; o próximo reabre no in
                let seg = clip.loop_segment_len().unwrap_or(clip.source_duration);
                let phase = (clip.loop_phase + local_now * clip.speed.max(0.05)).rem_euclid(seg);
                Some(((seg - phase).min(remaining_timeline * clip.speed.max(0.05))).max(0.05))
            }
            _ => Some((clip.out_sec - cycle_start).max(0.05)),
        };
        let spec = DecodeSpec {
            clip,
            source_start: cycle_start,
            source_len,
            w,
            h,
            fps_src: 30.0 / clip.speed.max(0.05),
            frames: if playing { None } else { Some(1) },
            reverse: false,
        };
        let mut child = decode_command(&spec).spawn().ok()?;
        let mut stdout = child.stdout.take()?;
        let mut frames_in_cycle: u64 = 0;
        let result = loop {
            let mut buf = vec![0u8; frame_bytes];
            if stdout.read_exact(&mut buf).is_err() {
                break None;
            }
            if playing {
                let deadline = started + Duration::from_secs_f64(i as f64 / 30.0);
                loop {
                    let now = Instant::now();
                    if now >= deadline {
                        break;
                    }
                    match cmd_rx.recv_timeout((deadline - now).min(Duration::from_millis(10))) {
                        Ok(c) => {
                            let _ = child.kill();
                            let _ = child.wait();
                            return Some(c);
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                        Err(_) => {
                            let _ = child.kill();
                            return None;
                        }
                    }
                }
            }
            let local_t = local_start + i as f64 / 30.0;
            let mut msg = PreviewFrame {
                gen,
                clip_id: clip.id,
                timeline_t: timeline_start + local_t,
                local_t,
                frame: Frame { w, h, data: buf },
            };
            loop {
                match frame_tx.try_send(msg) {
                    Ok(()) => break,
                    Err(TrySendError::Full(m)) => {
                        msg = m;
                        match cmd_rx.recv_timeout(Duration::from_millis(8)) {
                            Ok(c) => {
                                let _ = child.kill();
                                let _ = child.wait();
                                return Some(c);
                            }
                            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                            Err(_) => {
                                let _ = child.kill();
                                return None;
                            }
                        }
                    }
                    Err(TrySendError::Disconnected(_)) => {
                        let _ = child.kill();
                        return None;
                    }
                }
            }
            i += 1;
            frames_in_cycle += 1;
            if !playing {
                break None;
            }
            if let Ok(c) = cmd_rx.try_recv() {
                break Some(c);
            }
        };
        let _ = child.kill();
        let _ = child.wait();
        if result.is_some() {
            return result;
        }
        // fim do ciclo: repete o trecho se ainda falta clipe
        let local_now = local_start + i as f64 / 30.0;
        let repeats = clip.loop_active() || clip.kind == MediaKind::Gif;
        if playing && repeats && frames_in_cycle > 0 && local_now < clip.duration() - 0.02 {
            cycle_start = clip.in_sec;
            continue 'cycles;
        }
        return None;
    }
}

// ---------------------------------------------------------------- áudio prévia

/// Dispositivo de reprodução escolhido nas Configurações
/// ("" = padrão do sistema). O ffplay (SDL) não aceita escolher
/// saída por parâmetro; no Linux/PulseAudio dá pra aplicar via
/// PULSE_SINK, no Windows a prévia usa a saída padrão do sistema
/// (a UI avisa isso, sem prometer o que não aplica).
static AUDIO_OUTPUT: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
pub fn set_audio_output(name: &str) {
    if let Ok(mut g) = AUDIO_OUTPUT.lock() {
        *g = name.to_string();
    }
}
pub fn audio_output() -> String {
    AUDIO_OUTPUT.lock().map(|g| g.clone()).unwrap_or_default()
}
fn apply_audio_output(cmd: &mut Command) {
    let out = audio_output();
    if !out.is_empty() && !cfg!(windows) {
        cmd.env("PULSE_SINK", out);
    }
}

pub struct AudioPreview {
    child: Option<Child>,
}

impl AudioPreview {
    pub fn new() -> Self {
        Self { child: None }
    }
    pub fn stop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
    /// ffplay ainda tocando? (processo que já saiu = trecho
    /// acabou ou morreu cedo; quem chama decide religar)
    pub fn is_running(&mut self) -> bool {
        match self.child.as_mut() {
            Some(c) => matches!(c.try_wait(), Ok(None)),
            None => false,
        }
    }
    pub fn play(&mut self, path: &Path, source_start: f64, source_len: f64, speed: f64, volume: f32, pitch_follow: bool) {
        self.play_with_fades(path, source_start, source_len, speed, volume, pitch_follow, 0.0, 0.0, 0.0);
    }

    /// Igual ao play, mas com fade in/out (crossfade do overlap
    /// estilo FL na prévia): fade_in_dur a partir do começo,
    /// fade_out começando em fade_out_start (segundos de saída)
    /// durando fade_out_dur.
    #[allow(clippy::too_many_arguments)]
    pub fn play_with_fades(
        &mut self,
        path: &Path,
        source_start: f64,
        source_len: f64,
        speed: f64,
        volume: f32,
        pitch_follow: bool,
        fade_in_dur: f64,
        fade_out_start: f64,
        fade_out_dur: f64,
    ) {
        self.stop();
        if volume <= 0.01 || source_len <= 0.0 {
            return;
        }
        // corte exato do trecho no filtro (além do -ss/-t):
        // o pedaço toca só [source_start, source_start+len) e
        // para na emenda, sem vazar pro trecho seguinte
        let mut filters = vec![
            format!("atrim=end={source_len:.3}"),
            "asetpts=PTS-STARTPTS".to_string(),
        ];
        filters.extend(speed_chain(speed, pitch_follow));
        if fade_in_dur > 0.01 {
            filters.push(format!("afade=t=in:st=0:d={fade_in_dur:.3}"));
        }
        if fade_out_dur > 0.01 {
            filters.push(format!(
                "afade=t=out:st={:.3}:d={fade_out_dur:.3}",
                fade_out_start.max(0.0)
            ));
        }
        filters.push(format!("volume={volume:.2}"));
        let mut cmd = Command::new(tool_path("ffplay"));
        cmd.args([
            "-v", "error", "-nodisp", "-autoexit",
            "-ss", &format!("{source_start:.3}"),
            "-t", &format!("{source_len:.3}"),
            "-af", &filters.join(","),
        ])
        .arg(path)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .stdin(Stdio::null());
        apply_audio_output(&mut cmd);
        hide_console(&mut cmd);
        self.child = cmd.spawn().ok();
    }

    /// Áudio de clipe esticado além da fonte: repete o trecho
    /// [in_sec, source_end) com aloop, começando na fase atual
    /// (source_start dentro do trecho) pelo tempo que falta.
    #[allow(clippy::too_many_arguments)]
    pub fn play_looping(
        &mut self,
        path: &Path,
        in_sec: f64,
        source_end: f64,
        source_start: f64,
        total_source_len: f64,
        speed: f64,
        volume: f32,
        pitch_follow: bool,
    ) {
        self.stop();
        if volume <= 0.01 || total_source_len <= 0.0 {
            return;
        }
        let phase = (source_start - in_sec).max(0.0);
        let mut filters = vec![
            format!("atrim=start={in_sec:.3}:end={source_end:.3}"),
            "asetpts=PTS-STARTPTS".to_string(),
            "aloop=loop=-1:size=2147483647".to_string(),
            format!("atrim=start={phase:.3}:end={:.3}", phase + total_source_len),
            "asetpts=PTS-STARTPTS".to_string(),
        ];
        filters.extend(speed_chain(speed, pitch_follow));
        filters.push(format!("volume={volume:.2}"));
        let mut cmd = Command::new(tool_path("ffplay"));
        cmd.args([
            "-v", "error", "-nodisp", "-autoexit",
            "-af", &filters.join(","),
        ])
        .arg(path)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .stdin(Stdio::null());
        apply_audio_output(&mut cmd);
        hide_console(&mut cmd);
        self.child = cmd.spawn().ok();
    }
}


/// Mp3 do som de sucesso (embutido em base64 em
/// `export_done_sound.rs`), decodificado uma vez pra arquivo ao
/// lado do exe — ou na pasta temporária, se lá não der pra gravar.
fn export_done_mp3_path() -> Option<PathBuf> {
    static PATH: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    PATH.get_or_init(|| {
        let bytes = crate::export_done_sound::export_done_mp3_bytes();
        if bytes.is_empty() {
            return None;
        }
        let mut candidates = Vec::new();
        if let Some(dir) = crate::appdata::exe_dir() {
            candidates.push(dir.join(".cgv-export-done.mp3"));
        }
        // pasta de dados gravável (Program Files não aceita escrita
        // do usuário comum — sem precisar rodar como admin)
        candidates.push(crate::appdata::data_path(".cgv-export-done.mp3"));
        candidates.push(std::env::temp_dir().join("cybergrunge-video-export-done.mp3"));
        for path in candidates {
            let ja_gravado = std::fs::metadata(&path)
                .map(|m| m.len() as usize == bytes.len())
                .unwrap_or(false);
            if ja_gravado || std::fs::write(&path, &bytes).is_ok() {
                return Some(path);
            }
        }
        None
    })
    .clone()
}

/// Sobe o processo solto e recolhe numa thread pra não virar zumbi.
fn spawn_detached(cmd: &mut Command) -> bool {
    cmd.stdout(Stdio::null())
        .stderr(Stdio::null())
        .stdin(Stdio::null());
    hide_console(cmd);
    match cmd.spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            true
        }
        Err(_) => false,
    }
}

/// Sem ffplay no Windows, cai pro beep do console via PowerShell
/// escondido.
fn beep_fallback(success: bool) {
    #[cfg(windows)]
    {
        let beeps = if success {
            "[console]::beep(880,150);[console]::beep(1318,220)"
        } else {
            "[console]::beep(220,200);[console]::beep(165,280)"
        };
        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", beeps]);
        spawn_detached(&mut cmd);
    }
    #[cfg(not(windows))]
    let _ = success;
}

/// Aviso sonoro ao terminar a exportação, sem travar a UI:
/// sucesso toca o mp3 do Victor (ffplay solto); erro continua os
/// dois tons graves via lavfi (220→165Hz).
pub fn play_export_done_sound(success: bool) {
    if success {
        if let Some(path) = export_done_mp3_path() {
            let mut cmd = Command::new(tool_path("ffplay"));
            cmd.args(["-v", "error", "-nodisp", "-autoexit"]).arg(&path);
            if spawn_detached(&mut cmd) {
                return;
            }
        }
        beep_fallback(true);
        return;
    }
    let expr =
        r"aevalsrc=exprs='sin(2*PI*220*t)*lt(t\,0.2)+sin(2*PI*165*t)*gte(t\,0.2)':duration=0.5:sample_rate=44100";
    let mut cmd = Command::new(tool_path("ffplay"));
    cmd.args([
        "-v", "error", "-nodisp", "-autoexit",
        "-f", "lavfi", "-i", expr,
        "-af", "volume=0.25,afade=t=in:d=0.01,afade=t=out:st=0.34:d=0.08",
    ]);
    if !spawn_detached(&mut cmd) {
        beep_fallback(false);
    }
}

/// Cadeia de velocidade do áudio: manter pitch (atempo) ou
/// pitch junto (resample — chipmunk acelerando, grave desacelerando).
pub fn speed_chain(speed: f64, pitch_follow: bool) -> Vec<String> {
    if pitch_follow {
        if (speed - 1.0).abs() < 0.001 {
            return Vec::new();
        }
        return vec![
            "aresample=48000".to_string(),
            format!("asetrate={:.0}", 48000.0 * speed.max(0.05)),
            "aresample=48000".to_string(),
        ];
    }
    atempo_chain(speed)
}

pub fn atempo_chain(speed: f64) -> Vec<String> {
    let mut out = Vec::new();
    let mut s = speed;
    while s > 2.0 {
        out.push("atempo=2.0".to_string());
        s /= 2.0;
    }
    while s < 0.5 {
        out.push("atempo=0.5".to_string());
        s /= 0.5;
    }
    if (s - 1.0).abs() > 0.001 {
        out.push(format!("atempo={s:.4}"));
    }
    out
}

// ---------------------------------------------------------------- setup FFmpeg

pub enum SetupMsg {
    Status(String),
    Done(Result<(), String>),
}

/// Baixa o FFmpeg oficial pra pasta do app (1 clique, primeira vez só).
pub fn spawn_ffmpeg_setup(tx: Sender<SetupMsg>) {
    std::thread::spawn(move || {
        let result = download_ffmpeg(&tx);
        let _ = tx.send(SetupMsg::Done(result));
    });
}

fn download_ffmpeg(tx: &Sender<SetupMsg>) -> Result<(), String> {
    // Baixa pra pasta de dados gravável: ao lado do exe quando dá
    // (como sempre), senão %LOCALAPPDATA%\cybergrunge-video —
    // app em Program Files não precisa de admin pra isso.
    let exe_dir = crate::appdata::data_dir();
    std::fs::create_dir_all(&exe_dir).map_err(|e| e.to_string())?;
    let (url, archive) = if cfg!(windows) {
        (
            "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip",
            "ffmpeg-download.zip",
        )
    } else {
        (
            "https://johnvansickle.com/ffmpeg/releases/ffmpeg-release-amd64-static.tar.xz",
            "ffmpeg-download.tar.xz",
        )
    };
    let tmp = std::env::temp_dir().join("cybergrunge-video-setup");
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let archive_path = tmp.join(archive);
    let _ = tx.send(SetupMsg::Status(
        "baixando FFmpeg (pode demorar, são ~100 MB)…".into(),
    ));
    let curl = if cfg!(windows) { "curl.exe" } else { "curl" };
    let mut cmd = Command::new(curl);
    cmd.args(["-L", "--fail", "-o"]).arg(&archive_path).arg(url);
    hide_console(&mut cmd);
    let status = cmd.status().map_err(|e| format!("curl não rodou: {e}"))?;
    if !status.success() {
        return Err("o download falhou — confere a internet e tenta de novo".into());
    }
    let _ = tx.send(SetupMsg::Status("extraindo…".into()));
    let tar = if cfg!(windows) { "tar.exe" } else { "tar" };
    let mut cmd = Command::new(tar);
    cmd.arg("-xf").arg(&archive_path).arg("-C").arg(&tmp);
    hide_console(&mut cmd);
    let status = cmd.status().map_err(|e| format!("tar não rodou: {e}"))?;
    if !status.success() {
        return Err("não consegui extrair o FFmpeg".into());
    }
    let mut found = 0;
    for name in ["ffmpeg", "ffprobe", "ffplay"] {
        if let Some(src) = find_file(&tmp, &exe_name(name)) {
            std::fs::copy(&src, exe_dir.join(exe_name(name)))
                .map_err(|e| format!("não consegui copiar {name}: {e}"))?;
            found += 1;
        }
    }
    let _ = std::fs::remove_dir_all(&tmp);
    if found >= 2 {
        Ok(())
    } else {
        Err("download veio sem os executáveis esperados".into())
    }
}

fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(found) = find_file(&p, name) {
                return Some(found);
            }
        } else if p.file_name().map(|n| n == name).unwrap_or(false) {
            return Some(p);
        }
    }
    None
}

// ---------------------------------------------------------------- capa 3D

pub struct Cover3dOpts {
    pub front: PathBuf,
    pub back: PathBuf,
    pub spine: Option<PathBuf>,
    pub duration: f64,
    pub spins: f64, // voltas completas (ou idas-e-voltas) no clipe
    pub cover_frac: f32,
    /// true = não dá volta: só ir e voltar (ping-pong).
    pub ping_pong: bool,
    /// Ângulo máximo da ida no ping-pong, em graus (cada lado).
    pub swing_deg: f32,
}

/// Ângulo de giro no instante normalizado `t` em [0, 1).
/// Dar voltas: `spins` voltas completas. Ir e voltar: oscila
/// entre -swing e +swing com seno (suave nas pontas, sem volta
/// completa); com `spins` inteiro o fim emenda no início nos
/// dois modos (loop perfeito, inclusive a velocidade).
pub fn spin_angle(t: f64, spins: f64, ping_pong: bool, swing_deg: f32) -> f32 {
    if ping_pong {
        let swing = (swing_deg as f64).to_radians();
        (swing * (t * spins * std::f64::consts::TAU).sin()) as f32
    } else {
        (t * spins * std::f64::consts::TAU) as f32
    }
}

pub enum CoverMsg {
    Progress(u64, u64),
    Done(Result<PathBuf, String>),
}

fn decode_image_square(path: &Path, size: u32) -> Result<Frame, String> {
    let mut cmd = Command::new(tool_path("ffmpeg"));
    cmd.args(["-v", "error", "-i"])
        .arg(path)
        .args([
            "-vf",
            &format!("scale={size}:{size}:force_original_aspect_ratio=increase,crop={size}:{size}"),
            "-frames:v",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    hide_console(&mut cmd);
    let out = cmd
        .output()
        .map_err(|e| format!("não consegui ler {}: {e}", path.display()))?;
    let need = (size * size * 4) as usize;
    if out.stdout.len() < need {
        return Err(format!("não consegui ler a imagem {}", path.display()));
    }
    Ok(Frame {
        w: size,
        h: size,
        data: out.stdout[..need].to_vec(),
    })
}

/// Gera o clipe da capa girando em 3D (frente/verso) como MP4
/// temporário; o app importa ele como clipe normal da timeline.
pub fn spawn_cover3d(opts: Cover3dOpts, tx: Sender<CoverMsg>) {
    std::thread::spawn(move || {
        let result = generate_cover3d(&opts, &tx);
        let _ = tx.send(CoverMsg::Done(result));
    });
}

fn generate_cover3d(opts: &Cover3dOpts, tx: &Sender<CoverMsg>) -> Result<PathBuf, String> {
    use std::io::Write;
    let front = decode_image_square(&opts.front, 1024)?;
    let back = decode_image_square(&opts.back, 1024)?;
    let spine = match &opts.spine {
        Some(path) => Some(decode_image_square(path, 1024)?),
        None => None,
    };
    let size = 1080u32;
    let fps = 30.0f64;
    let total = (opts.duration * fps).round().max(1.0) as u64;
    let out_path = std::env::temp_dir().join(format!(
        "cybergrunge-capa3d-{}.mp4",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    ));
    let mut cmd = Command::new(tool_path("ffmpeg"));
    cmd.args([
        "-y", "-v", "error",
        "-f", "rawvideo",
        "-pix_fmt", "rgba",
        "-s", &format!("{size}x{size}"),
        "-r", "30",
        "-i", "-",
        "-an",
        "-c:v", "libx264",
        "-pix_fmt", "yuv420p",
        "-crf", "18",
        "-preset", "fast",
    ])
    .arg(&out_path)
    .stdin(Stdio::piped())
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    hide_console(&mut cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("não consegui abrir o FFmpeg: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("sem stdin do FFmpeg")?;
    for i in 0..total {
        let t = i as f64 / total as f64;
        let angle = spin_angle(t, opts.spins, opts.ping_pong, opts.swing_deg);
        let frame = crate::effects::render_cover3d(
            &front,
            &back,
            spine.as_ref(),
            angle,
            size,
            opts.cover_frac,
            [0, 0, 0],
        );
        stdin
            .write_all(&frame.data)
            .map_err(|e| format!("erro gerando a capa 3D: {e}"))?;
        if i % 10 == 0 {
            let _ = tx.send(CoverMsg::Progress(i, total));
        }
    }
    drop(stdin);
    let status = child
        .wait()
        .map_err(|e| format!("erro gerando a capa 3D: {e}"))?;
    if !status.success() || !out_path.is_file() {
        return Err("a geração da capa 3D falhou".into());
    }
    Ok(out_path)
}

pub struct Cd3dOpts {
    pub front: PathBuf,
    pub back: Option<PathBuf>,
    pub spine: Option<PathBuf>,
    pub duration: f64,
    pub spins: f64, // voltas completas (ou idas-e-voltas) no clipe
    pub cover_frac: f32,
    /// true = não dá volta: só ir e voltar (ping-pong).
    pub ping_pong: bool,
    /// Ângulo máximo da ida no ping-pong, em graus (cada lado).
    pub swing_deg: f32,
    pub tilt_v_deg: f32, // inclinação vertical (topo pra trás)
    pub tilt_h_deg: f32, // inclinação horizontal (tomba de lado)
    pub transparent_bg: bool,
}

/// Gera o clipe do CD 3D (jewel case) girando inclinado como
/// MP4 temporário (ou WebM com alpha, se fundo transparente);
/// o app importa ele como clipe normal da timeline.
pub fn spawn_cd3d(opts: Cd3dOpts, tx: Sender<CoverMsg>) {
    std::thread::spawn(move || {
        let result = generate_cd3d(&opts, &tx);
        let _ = tx.send(CoverMsg::Done(result));
    });
}

fn generate_cd3d(opts: &Cd3dOpts, tx: &Sender<CoverMsg>) -> Result<PathBuf, String> {
    use std::io::Write;
    let front = decode_image_square(&opts.front, 1024)?;
    let back = match &opts.back {
        Some(path) => Some(decode_image_square(path, 1024)?),
        None => None,
    };
    let spine = match &opts.spine {
        Some(path) => Some(decode_image_square(path, 1024)?),
        None => None,
    };
    let size = 1080u32;
    let fps = 30.0f64;
    let total = (opts.duration * fps).round().max(1.0) as u64;
    let ext = if opts.transparent_bg { "webm" } else { "mp4" };
    let out_path = std::env::temp_dir().join(format!(
        "cybergrunge-cd3d-{}.{ext}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    ));
    let mut cmd = Command::new(tool_path("ffmpeg"));
    cmd.args([
        "-y", "-v", "error",
        "-f", "rawvideo",
        "-pix_fmt", "rgba",
        "-s", &format!("{size}x{size}"),
        "-r", "30",
        "-i", "-",
        "-an",
    ]);
    if opts.transparent_bg {
        // VP9 com canal alpha (yuva420p)
        cmd.args(["-c:v", "libvpx-vp9", "-pix_fmt", "yuva420p", "-b:v", "0", "-crf", "24", "-deadline", "good", "-cpu-used", "4"]);
    } else {
        cmd.args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "18", "-preset", "fast"]);
    }
    cmd.arg(&out_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    hide_console(&mut cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("não consegui abrir o FFmpeg: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("sem stdin do FFmpeg")?;
    let tilt_v = opts.tilt_v_deg.to_radians();
    let tilt_h = opts.tilt_h_deg.to_radians();
    for i in 0..total {
        // t em [0,1): fim emenda no início (loop perfeito)
        let t = i as f64 / total as f64;
        let angle = spin_angle(t, opts.spins, opts.ping_pong, opts.swing_deg);
        let frame = crate::effects::render_cd3d(
            &front,
            back.as_ref(),
            spine.as_ref(),
            angle,
            tilt_v,
            tilt_h,
            size,
            opts.cover_frac,
            opts.transparent_bg,
        );
        stdin
            .write_all(&frame.data)
            .map_err(|e| format!("erro gerando o CD 3D: {e}"))?;
        if i % 10 == 0 {
            let _ = tx.send(CoverMsg::Progress(i, total));
        }
    }
    drop(stdin);
    let status = child
        .wait()
        .map_err(|e| format!("erro gerando o CD 3D: {e}"))?;
    if !status.success() || !out_path.is_file() {
        return Err("a geração do CD 3D falhou".into());
    }
    Ok(out_path)
}

pub struct DiscOpts {
    pub cover: PathBuf,
    pub duration: f64,
    pub spins: f64, // voltas inteiras no clipe (loop perfeito)
    pub cover_frac: f32,
    pub kind: crate::effects::DiscKind,
    pub label_use_cover: bool,
    pub label_color: [u8; 3],
    /// false = sem fundo (WebM alpha); true = chroma verde (MP4).
    pub chroma_green: bool,
}

/// Gera o clipe "Disco na capa": capa quadrada com o disco
/// (vinil/CD) saindo pela direita e girando no sentido horário.
/// Sem fundo vira WebM com alpha; chroma verde vira MP4.
pub fn spawn_disc(opts: DiscOpts, tx: Sender<CoverMsg>) {
    std::thread::spawn(move || {
        let result = generate_disc(&opts, &tx);
        let _ = tx.send(CoverMsg::Done(result));
    });
}

fn generate_disc(opts: &DiscOpts, tx: &Sender<CoverMsg>) -> Result<PathBuf, String> {
    use std::io::Write;
    let cover = decode_image_square(&opts.cover, 1024)?;
    let size = 1080u32;
    let fps = 30.0f64;
    let total = (opts.duration * fps).round().max(1.0) as u64;
    let ext = if opts.chroma_green { "mp4" } else { "webm" };
    let out_path = std::env::temp_dir().join(format!(
        "cybergrunge-disco-{}.{ext}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    ));
    let mut cmd = Command::new(tool_path("ffmpeg"));
    cmd.args([
        "-y", "-v", "error",
        "-f", "rawvideo",
        "-pix_fmt", "rgba",
        "-s", &format!("{size}x{size}"),
        "-r", "30",
        "-i", "-",
        "-an",
    ]);
    if opts.chroma_green {
        cmd.args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "18", "-preset", "fast"]);
    } else {
        cmd.args(["-c:v", "libvpx-vp9", "-pix_fmt", "yuva420p", "-b:v", "0", "-crf", "24", "-deadline", "good", "-cpu-used", "4"]);
    }
    cmd.arg(&out_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    hide_console(&mut cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("não consegui abrir o FFmpeg: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("sem stdin do FFmpeg")?;
    for i in 0..total {
        // t em [0,1): voltas inteiras, fim emenda no início
        let t = i as f64 / total as f64;
        let angle = (t * opts.spins * std::f64::consts::TAU) as f32;
        let frame = crate::effects::render_disc_overlay(
            &cover,
            angle,
            size,
            opts.cover_frac,
            opts.kind,
            opts.label_use_cover,
            opts.label_color,
            opts.chroma_green,
        );
        stdin
            .write_all(&frame.data)
            .map_err(|e| format!("erro gerando o disco: {e}"))?;
        if i % 10 == 0 {
            let _ = tx.send(CoverMsg::Progress(i, total));
        }
    }
    drop(stdin);
    let status = child
        .wait()
        .map_err(|e| format!("erro gerando o disco: {e}"))?;
    if !status.success() || !out_path.is_file() {
        return Err("a geração do disco falhou".into());
    }
    Ok(out_path)
}

// ------------------------------------------------- frame solto / tracking

/// Extrai um frame do clipe no tempo local (pra compor sobreposição
/// na prévia). Imagem ignora o tempo; GIF/vídeo buscam o instante.
pub fn extract_frame(clip: &Clip, local_t: f64, w: u32, h: u32) -> Option<Frame> {
    let src_t = clip.source_time_at(local_t);
    let spec = DecodeSpec {
        clip,
        source_start: src_t,
        source_len: Some(0.2),
        w,
        h,
        fps_src: 5.0,
        frames: Some(1),
        reverse: false,
    };
    let out = decode_command(&spec).output().ok()?;
    let need = (w * h * 4) as usize;
    if out.stdout.len() < need {
        return None;
    }
    Some(Frame { w, h, data: out.stdout[..need].to_vec() })
}

pub enum TrackMsg {
    Done(Result<Vec<crate::model::Keyframe>, String>),
}

/// Rastreia um ponto do clipe (template matching) e devolve
/// keyframes de posição seguindo o ponto.
pub fn spawn_track(
    clip: Clip,
    point_uv: (f32, f32),
    tx: Sender<TrackMsg>,
    cancel: Arc<AtomicBool>,
    progress: Arc<AtomicU64>,
) {
    std::thread::spawn(move || {
        let result = track_point(&clip, point_uv, &cancel, &progress);
        let _ = tx.send(TrackMsg::Done(result));
    });
}

/// Resultado de uma varredura de dispositivos de áudio.
/// `*_error` é motivo curto pra UI mostrar quando a lista vem
/// vazia — nunca trava nem inventa dispositivo.
#[derive(Clone, Debug, Default)]
pub struct AudioDeviceScan {
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub input_error: Option<String>,
    pub output_error: Option<String>,
}

/// Varre microfones/saídas em thread separada e manda o
/// resultado pelo canal. A UI NUNCA chama a listagem direto:
/// ffmpeg/pactl/PowerShell podem demorar segundos (ou travar),
/// e isso congelava o botão direito da timeline e a aba Áudio
/// das Configurações antes mesmo do menu desenhar.
pub fn spawn_audio_device_scan(tx: Sender<AudioDeviceScan>) {
    std::thread::spawn(move || {
        let _ = tx.send(scan_audio_devices());
    });
}

fn scan_audio_devices() -> AudioDeviceScan {
    let (inputs, outputs) = if cfg!(windows) {
        // Uma chamada só de ffmpeg pros microfones (antes eram
        // duas: a de saída rodava o ffmpeg de novo à toa, já que
        // o dshow nem lista saída) + registro do Windows pras
        // saídas, cada um com timeout próprio.
        (windows_audio_inputs(), windows_audio_outputs())
    } else {
        (linux_audio_devices(true), linux_audio_devices(false))
    };
    let (inputs, input_error) = match inputs {
        Ok(v) => (v, None),
        Err(e) => (Vec::new(), Some(e)),
    };
    let (outputs, output_error) = match outputs {
        Ok(v) => (v, None),
        Err(e) => (Vec::new(), Some(e)),
    };
    AudioDeviceScan { inputs, outputs, input_error, output_error }
}

/// Roda um comando capturando stdout+stderr com prazo: passou
/// do timeout, mata o processo e devolve erro curto. Sem isso
/// um ffmpeg/pactl travado prendia a listagem pra sempre.
/// Devolve (sucesso, stdout, stderr) mesmo com código != 0 —
/// o `ffmpeg -list_devices` lista no stderr e sai com erro.
fn run_command_timeout(
    mut cmd: Command,
    timeout: Duration,
    label: &str,
) -> Result<(bool, String, String), String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    hide_console(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            format!("{label} não encontrado")
        } else {
            format!("não consegui rodar {label}")
        }
    })?;
    // Leitores em thread: sem eles, saída grande enche o pipe
    // e o processo trava esperando alguém ler.
    let mut out_pipe = child.stdout.take();
    let out_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(p) = out_pipe.as_mut() {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });
    let mut err_pipe = child.stderr.take();
    let err_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(p) = err_pipe.as_mut() {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = out_thread.join();
                    let _ = err_thread.join();
                    return Err(format!("{label} demorou demais e foi cancelado"));
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = out_thread.join();
                let _ = err_thread.join();
                return Err(format!("não consegui rodar {label}"));
            }
        }
    };
    let stdout = out_thread.join().unwrap_or_default();
    let stderr = err_thread.join().unwrap_or_default();
    Ok((
        status.success(),
        String::from_utf8_lossy(&stdout).into_owned(),
        String::from_utf8_lossy(&stderr).into_owned(),
    ))
}

fn windows_audio_inputs() -> Result<Vec<String>, String> {
    let mut cmd = Command::new(tool_path("ffmpeg"));
    cmd.args(["-hide_banner", "-list_devices", "true", "-f", "dshow", "-i", "dummy"]);
    let (_, stdout, stderr) =
        run_command_timeout(cmd, Duration::from_secs(3), "FFmpeg")?;
    // A lista vai pro stderr; junta os dois por segurança
    // (builds diferentes já mandaram pra stdout).
    let text = format!("{stdout}\n{stderr}");
    let devices = parse_dshow_devices(&text, true);
    if devices.is_empty() {
        Err(dshow_error_reason(&text))
    } else {
        Ok(devices)
    }
}

/// Motivo curto quando o dshow não devolve microfone nenhum.
fn dshow_error_reason(text: &str) -> String {
    let lower = text.to_lowercase();
    if lower.contains("directshow audio devices") {
        return "nenhum microfone apareceu na lista do FFmpeg".into();
    }
    for line in text.lines().rev() {
        let l = line.to_lowercase();
        if l.contains("could not")
            || l.contains("unknown")
            || l.contains("not found")
            || l.contains("no such")
            || l.contains("error")
        {
            let clean = strip_log_prefix(line).trim();
            let clean: String = clean.chars().take(110).collect();
            if !clean.is_empty() {
                return format!("FFmpeg não listou os microfones: {clean}");
            }
        }
    }
    "FFmpeg não devolveu a lista de microfones".into()
}

/// Saídas no Windows: o dshow não lista reprodução, então lê
/// os endpoints ativos do registro (MMDevices\Audio\Render,
/// DeviceState 1 = ativo) via PowerShell, com timeout. Nome
/// amigável é a propriedade {a45c254e-...},2 de cada endpoint.
/// Atenção honesta: listar não quer dizer aplicar — o ffplay
/// da prévia toca na saída padrão do sistema no Windows (a UI
/// avisa); a escolha fica salva pras outras plataformas.
fn windows_audio_outputs() -> Result<Vec<String>, String> {
    const SCRIPT: &str = "[Console]::OutputEncoding=[Text.Encoding]::UTF8; \
$base='HKLM:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\MMDevices\\Audio\\Render'; \
Get-ChildItem $base -ErrorAction SilentlyContinue | ForEach-Object { \
$state=(Get-ItemProperty $_.PsPath -Name DeviceState -ErrorAction SilentlyContinue).DeviceState; \
if ($state -eq 1) { \
$props=Join-Path $_.PsPath 'Properties'; \
$name=(Get-ItemProperty $props -Name '{a45c254e-df1c-4efd-8020-67d146a850e0},2' -ErrorAction SilentlyContinue).'{a45c254e-df1c-4efd-8020-67d146a850e0},2'; \
if ($name) { Write-Output $name } } }";
    let mut cmd = Command::new("powershell");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        SCRIPT,
    ]);
    let (_, stdout, _) =
        run_command_timeout(cmd, Duration::from_secs(3), "PowerShell")?;
    let devices = parse_output_lines(&stdout);
    if devices.is_empty() {
        Err("não consegui listar as saídas pelo registro do Windows".into())
    } else {
        Ok(devices)
    }
}

/// Uma saída por linha (PowerShell): limpa, sem duplicar.
fn parse_output_lines(text: &str) -> Vec<String> {
    let mut devices: Vec<String> = Vec::new();
    for line in text.lines() {
        let name = line.trim().trim_matches('"').trim();
        if !name.is_empty()
            && !name.starts_with('@')
            && !devices.iter().any(|d: &String| d == name)
        {
            devices.push(name.to_string());
        }
    }
    devices
}

fn linux_audio_devices(input: bool) -> Result<Vec<String>, String> {
    // PulseAudio/PipeWire via pactl, com timeout
    let kind = if input { "sources" } else { "sinks" };
    let mut cmd = Command::new("pactl");
    cmd.args(["list", "short", kind]);
    if let Ok((true, stdout, _)) =
        run_command_timeout(cmd, Duration::from_secs(2), "pactl")
    {
        let names: Vec<String> = stdout
            .lines()
            .filter_map(|l| l.split_whitespace().nth(1).map(str::to_string))
            .filter(|n| !n.ends_with(".monitor"))
            .collect();
        if !names.is_empty() {
            return Ok(names);
        }
    }
    // ALSA: arecord/aplay -L (nome na primeira coluna)
    let tool = if input { "arecord" } else { "aplay" };
    let mut cmd = Command::new(tool);
    cmd.arg("-L");
    if let Ok((true, stdout, _)) =
        run_command_timeout(cmd, Duration::from_secs(2), tool)
    {
        let names: Vec<String> = stdout
            .lines()
            .filter(|l| !l.starts_with(char::is_whitespace) && !l.trim().is_empty())
            .map(|l| l.trim().to_string())
            .filter(|n| n != "null")
            .collect();
        if !names.is_empty() {
            return Ok(names);
        }
    }
    Err(if input {
        "não consegui listar os microfones (pactl/ALSA sem resposta)".into()
    } else {
        "não consegui listar as saídas (pactl/ALSA sem resposta)".into()
    })
}

/// Tira o prefixo de log do ffmpeg ("[dshow @ 0000] ").
fn strip_log_prefix(line: &str) -> &str {
    let line = line.trim_start();
    if line.starts_with('[') {
        if let Some(end) = line.find("] ") {
            return &line[end + 2..];
        }
    }
    line
}

/// Nome entre aspas no começo da linha + o resto depois das
/// aspas. Respeita aspa escapada dentro do nome.
fn quoted_name(line: &str) -> Option<(String, &str)> {
    let quote = line.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let mut name = String::new();
    let mut chars = line[quote.len_utf8()..].char_indices();
    while let Some((i, c)) = chars.next() {
        if c == '\\' {
            if let Some((_, next)) = chars.next() {
                name.push(next);
            }
        } else if c == quote {
            let rest = &line[quote.len_utf8() + i + c.len_utf8()..];
            return Some((name, rest));
        } else {
            name.push(c);
        }
    }
    None
}

/// Parse da saída do `ffmpeg -list_devices true -f dshow`:
/// nomes entre aspas dentro da seção de áudio; seção de vídeo
/// não conta; "Alternative name" é ignorado. Builds novas
/// marcam cada item com "(audio)"/"(video)" depois do nome —
/// isso também decide, mesmo sem cabeçalho de seção. Saída de
/// áudio não vem no dshow — devolve vazio (UI avisa e a lista
/// de saídas vem do registro do Windows).
pub fn parse_dshow_devices(text: &str, input: bool) -> Vec<String> {
    if !input {
        return Vec::new();
    }
    let mut devices: Vec<String> = Vec::new();
    let mut in_audio = false;
    for raw in text.lines() {
        let line = strip_log_prefix(raw).trim();
        let lower = line.to_lowercase();
        if lower.contains("directshow audio devices") {
            in_audio = true;
            continue;
        }
        if lower.contains("directshow video devices") {
            in_audio = false;
            continue;
        }
        if lower.starts_with("alternative name") {
            continue;
        }
        let (name, rest) = match quoted_name(line) {
            Some((name, rest)) => (name, rest.trim().to_lowercase()),
            None => {
                // Linha sem aspas dentro da seção: só aceita se
                // não parecer mensagem de erro/log.
                if !in_audio
                    || line.is_empty()
                    || line.contains(':')
                    || lower.starts_with("error")
                    || lower.starts_with("could")
                    || lower.starts_with("unknown")
                    || lower.starts_with("immediate")
                {
                    continue;
                }
                (line.to_string(), String::new())
            }
        };
        let name = name.trim().to_string();
        // "(video)" depois do nome manda mais que a seção;
        // "(audio)" aceita mesmo fora da seção.
        if rest.starts_with("(video)") {
            continue;
        }
        if !in_audio && !rest.starts_with("(audio)") {
            continue;
        }
        if name.is_empty()
            || name == "(none)"
            || name.starts_with('@')
            || devices.iter().any(|d: &String| d == &name)
        {
            continue;
        }
        devices.push(name);
    }
    devices
}

/// Gravador de microfone via FFmpeg (dshow no Windows,
/// pulse/alsa no Linux). Parar manda "q" pro stdin do FFmpeg,
/// que fecha o arquivo limpo.
pub struct MicRecorder {
    child: Child,
    pub path: PathBuf,
    pub started: Instant,
}
impl MicRecorder {
    /// `device`: nome do microfone escolhido ("" ou None =
    /// padrão do sistema).
    pub fn start(path: PathBuf, device: Option<&str>) -> Result<Self, String> {
        if !tool_available("ffmpeg") {
            return Err("sem FFmpeg não dá pra gravar do microfone".into());
        }
        let device = device.map(str::trim).filter(|d| !d.is_empty());
        let inputs: Vec<Vec<String>> = if cfg!(windows) {
            let name = device.unwrap_or("default");
            vec![vec![
                "-f".into(),
                "dshow".into(),
                "-i".into(),
                format!("audio={name}"),
            ]]
        } else if let Some(name) = device {
            // dispositivo nomeado: tenta pulse e depois alsa com ele
            vec![
                vec!["-f".into(), "pulse".into(), "-i".into(), name.to_string()],
                vec!["-f".into(), "alsa".into(), "-i".into(), name.to_string()],
            ]
        } else {
            vec![
                vec!["-f".into(), "pulse".into(), "-i".into(), "default".into()],
                vec!["-f".into(), "alsa".into(), "-i".into(), "default".into()],
            ]
        };
        let mut last_err = String::new();
        for input in inputs {
            let mut cmd = Command::new(tool_path("ffmpeg"));
            cmd.args(["-y", "-v", "error"]).args(&input)
                .args(["-ac", "1", "-ar", "44100", "-c:a", "pcm_s16le"])
                .arg(&path)
                .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
            hide_console(&mut cmd);
            match cmd.spawn() {
                Ok(mut child) => {
                    std::thread::sleep(Duration::from_millis(350));
                    match child.try_wait() {
                        Ok(Some(_)) => {
                            let mut err = String::new();
                            if let Some(mut e) = child.stderr.take() { let _ = e.read_to_string(&mut err); }
                            last_err = err.lines().last().unwrap_or("microfone indisponível").to_string();
                        }
                        _ => return Ok(Self { child, path, started: Instant::now() }),
                    }
                }
                Err(e) => last_err = e.to_string(),
            }
        }
        Err(format!("não consegui abrir o microfone: {last_err}"))
    }
    pub fn stop(mut self) -> Result<PathBuf, String> {
        if let Some(mut stdin) = self.child.stdin.take() {
            let _ = stdin.write_all(b"q");
        }
        for _ in 0..50 {
            if matches!(self.child.try_wait(), Ok(Some(_))) { break; }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        if self.path.is_file() && std::fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0) > 1024 {
            Ok(self.path)
        } else {
            Err("gravação vazia — microfone não captou nada".into())
        }
    }
}

fn gray(frame: &Frame) -> Vec<f32> {
    frame
        .data
        .chunks_exact(4)
        .map(|p| 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32)
        .collect()
}

fn track_point(clip: &Clip, point_uv: (f32, f32), cancel: &AtomicBool, progress: &AtomicU64) -> Result<Vec<crate::model::Keyframe>, String> {
    let (w, h) = (320u32, 180u32);
    let dur = clip.duration();
    let steps = ((dur * 4.0) as usize).clamp(4, 120);
    let first = extract_frame(clip, 0.0, w, h).ok_or("não consegui ler o primeiro frame")?;
    let g0 = gray(&first);
    let (mut px, mut py) = (point_uv.0 * w as f32, point_uv.1 * h as f32);
    let (start_x, start_y) = (px, py);
    let patch = 16i32;
    let mut keyframes = Vec::new();
    let mut prev = g0;
    for i in 0..=steps {
        if cancel.load(Ordering::Relaxed) {
            return Err("rastreio cancelado".into());
        }
        progress.store((i * 100 / steps.max(1)) as u64, Ordering::Relaxed);
        let t = dur * i as f64 / steps as f64;
        if i > 0 {
            let frame = extract_frame(clip, t.min(dur - 0.05).max(0.0), w, h).ok_or("não consegui ler frame do rastreio")?;
            let g = gray(&frame);
            // procura o patch do frame anterior numa janela ao redor
            let (cx, cy) = (px as i32, py as i32);
            let mut best = (f32::INFINITY, cx, cy);
            for dy in -32..=32i32 {
                for dx in -32..=32i32 {
                    let (nx, ny) = (cx + dx, cy + dy);
                    if nx - patch < 0 || ny - patch < 0 || nx + patch >= w as i32 || ny + patch >= h as i32 {
                        continue;
                    }
                    let mut err = 0f32;
                    let mut n = 0f32;
                    for yy in -patch..=patch {
                        for xx in -patch..=patch {
                            let a = prev[((cy + yy) * w as i32 + (cx + xx)) as usize];
                            let b = g[((ny + yy) * w as i32 + (nx + xx)) as usize];
                            err += (a - b).abs();
                            n += 1.0;
                        }
                    }
                    err /= n;
                    if err < best.0 {
                        best = (err, nx, ny);
                    }
                }
            }
            px = best.1 as f32;
            py = best.2 as f32;
            prev = g;
        }
        keyframes.push(crate::model::Keyframe {
            t,
            scale: clip.transform_scale,
            x: clip.transform_x + (px - start_x) / w as f32,
            y: clip.transform_y + (py - start_y) / h as f32,
            opacity: clip.opacity,
        });
    }
    Ok(keyframes)
}

// ------------------------------------------------------------------ GERAR
fn gen_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("cybergrunge-video-gerados");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn stamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn run_ffmpeg(args: &[String], out: &Path) -> Result<PathBuf, String> {
    let mut cmd = Command::new(tool_path("ffmpeg"));
    cmd.args(["-y", "-v", "error"]).args(args).arg(out);
    hide_console(&mut cmd);
    let res = cmd.output().map_err(|e| format!("ffmpeg não rodou: {e}"))?;
    if res.status.success() && out.is_file() {
        Ok(out.to_path_buf())
    } else {
        Err(format!(
            "não consegui gerar: {}",
            String::from_utf8_lossy(&res.stderr).lines().last().unwrap_or("erro")
        ))
    }
}

fn font_arg() -> String {
    for cand in [
        "C:\\Windows\\Fonts\\arialbd.ttf",
        "C:\\Windows\\Fonts\\arial.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ] {
        if Path::new(cand).exists() {
            return format!("fontfile='{}':", cand.replace('\\', "/").replace(':', "\\:"));
        }
    }
    String::new()
}

fn escape_drawtext(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace(':', "\\:")
        .replace('\'', "\\'")
        .replace('%', "\\%")
        .replace('\n', " ")
}

/// Fundo animado roxo (gradiente que respira + grão), 5s.
pub fn generate_background(w: u32, h: u32) -> Result<PathBuf, String> {
    let out = gen_dir().join(format!("fundo-animado-{}.mp4", stamp()));
    let filter = format!(
        "gradients=s={w}x{h}:c0=0x09090D:c1=0x3B1D5E:c2=0xA855F7:c3=0x12081F:nb_colors=4:speed=0.02:d=5:r=30,noise=alls=14:allf=t,vignette=PI/4,format=yuv420p"
    );
    run_ffmpeg(
        &["-f".into(), "lavfi".into(), "-i".into(), filter, "-c:v".into(), "libx264".into(), "-preset".into(), "veryfast".into(), "-crf".into(), "20".into()],
        &out,
    )
}

/// Texto animado sobre fundo roxo escuro, 4s (entra subindo e some).
pub fn generate_text_clip(text: &str, w: u32, h: u32) -> Result<PathBuf, String> {
    let out = gen_dir().join(format!("texto-animado-{}.mp4", stamp()));
    let fontsize = (h / 9).max(28);
    let filter = format!(
        "color=c=0x09090D:s={w}x{h}:d=4:r=30,drawtext={}text='{}':fontsize={}:fontcolor=white:x=(w-text_w)/2:y=(h-text_h)/2+60*(1-min(t/0.6\\,1)):alpha='if(lt(t\\,0.5)\\,t/0.5\\,if(gt(t\\,3.5)\\,(4-t)/0.5\\,1))',format=yuv420p",
        font_arg(),
        escape_drawtext(text),
        fontsize
    );
    run_ffmpeg(
        &["-f".into(), "lavfi".into(), "-i".into(), filter, "-c:v".into(), "libx264".into(), "-preset".into(), "veryfast".into(), "-crf".into(), "20".into()],
        &out,
    )
}

/// Contagem regressiva 5..1, 1s por número.
pub fn generate_countdown(w: u32, h: u32) -> Result<PathBuf, String> {
    let out = gen_dir().join(format!("contagem-{}.mp4", stamp()));
    let fontsize = (h / 3).max(60);
    let filter = format!(
        "color=c=0x09090D:s={w}x{h}:d=5:r=30,drawtext={}text='%{{eif\\:5-floor(t)\\:d}}':fontsize={}:fontcolor=0xC084FC:x=(w-text_w)/2:y=(h-text_h)/2,format=yuv420p",
        font_arg(),
        fontsize
    );
    run_ffmpeg(
        &["-f".into(), "lavfi".into(), "-i".into(), filter, "-c:v".into(), "libx264".into(), "-preset".into(), "veryfast".into(), "-crf".into(), "20".into()],
        &out,
    )
}

/// Visualizer da música no estilo escolhido, com o áudio junto.
/// Estilos novos são desenhados em Rust (mesmo desenho da prévia)
/// e encodados via pipe; os três clássicos vão de filtro FFmpeg.
pub fn generate_visualizer(
    audio: &Path,
    w: u32,
    h: u32,
    style: AudioVisual,
) -> Result<PathBuf, String> {
    let out = gen_dir().join(format!("visualizer-{}.mp4", stamp()));
    if !style.is_custom() {
        let visual = match style {
            AudioVisual::Wave => {
                format!("showwaves=s={w}x{h}:mode=cline:rate=30:colors=magenta|cyan")
            }
            AudioVisual::Bars => {
                format!("showfreqs=s={w}x{h}:mode=bar:ascale=log:fscale=log:colors=magenta|cyan,fps=30")
            }
            _ => format!(
                "showspectrum=s={w}x{h}:mode=combined:color=intensity:scale=log:stop=12000"
            ),
        };
        return run_ffmpeg(
            &[
                "-i".into(),
                audio.to_string_lossy().into_owned(),
                "-filter_complex".into(),
                format!("[0:a]{visual}[v]"),
                "-map".into(),
                "[v]".into(),
                "-map".into(),
                "0:a".into(),
                "-c:v".into(),
                "libx264".into(),
                "-preset".into(),
                "veryfast".into(),
                "-crf".into(),
                "20".into(),
                "-c:a".into(),
                "aac".into(),
                "-shortest".into(),
            ],
            &out,
        );
    }
    let dur = probe(audio).map(|i| i.duration).unwrap_or(0.0);
    if dur <= 0.1 {
        return Err("não consegui ler a duração da música pro visualizer".into());
    }
    let fps = 30.0f64;
    let frames = (dur * fps).ceil() as u64;
    let mut cmd = Command::new(tool_path("ffmpeg"));
    cmd.args([
        "-y",
        "-v",
        "error",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgba",
        "-s",
        &format!("{w}x{h}"),
        "-r",
        "30",
        "-i",
        "-",
        "-i",
    ])
    .arg(audio)
    .args([
        "-map",
        "0:v",
        "-map",
        "1:a",
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-crf",
        "20",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-shortest",
    ])
    .arg(&out)
    .stdin(Stdio::piped())
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    hide_console(&mut cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("ffmpeg não rodou: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("sem pipe pro ffmpeg")?;
    let mut frame = Frame::new(w, h);
    for i in 0..frames {
        let t = i as f64 / fps;
        let (amp, bands) = visualizer_levels(audio, 0.0, dur, t);
        crate::effects::draw_visualizer(&mut frame, style, t, amp, &bands);
        if stdin.write_all(&frame.data).is_err() {
            break;
        }
    }
    drop(stdin);
    let status = child.wait().map_err(|e| e.to_string())?;
    if status.success() && out.is_file() {
        Ok(out)
    } else {
        Err("não consegui gerar o visualizer".into())
    }
}


/// Níveis do visualizer: amplitude 0..1 + 24 bandas (graves→agudos)
/// do áudio real no instante `offset` (segundos desde `start`).
/// O PCM mono fica em cache por arquivo/trecho, então prévia e
/// exportação só decodificam uma vez. Se o FFmpeg falhar, devolve
/// um pulso determinístico pelo tempo pra não ficar tela morta.
pub fn visualizer_levels(
    path: &Path,
    start: f64,
    len: f64,
    offset: f64,
) -> (f32, [f32; 24]) {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<Vec<f32>>>>> = OnceLock::new();
    let key = format!(
        "{}|{:.2}|{:.2}",
        path.to_string_lossy(),
        start,
        len.min(900.0)
    );
    let pcm = {
        let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        let hit = cache.lock().ok().and_then(|c| c.get(&key).cloned());
        match hit {
            Some(p) => p,
            None => {
                let decoded = decode_pcm_mono(path, start, len.min(900.0))
                    .unwrap_or_default();
                let arc = Arc::new(decoded);
                if let Ok(mut c) = cache.lock() {
                    if c.len() > 8 {
                        c.clear();
                    }
                    c.insert(key, arc.clone());
                }
                arc
            }
        }
    };
    levels_from_pcm(&pcm, 22050.0, offset)
}

fn decode_pcm_mono(path: &Path, start: f64, len: f64) -> Option<Vec<f32>> {
    let mut cmd = Command::new(tool_path("ffmpeg"));
    cmd.args([
        "-v",
        "error",
        "-ss",
        &format!("{start:.3}"),
        "-t",
        &format!("{:.3}", len.max(0.1)),
        "-i",
    ])
    .arg(path)
    .args(["-vn", "-ac", "1", "-ar", "22050", "-f", "s16le", "-"]);
    hide_console(&mut cmd);
    let out = cmd.output().ok()?;
    if !out.status.success() || out.stdout.len() < 2048 {
        return None;
    }
    Some(
        out.stdout
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0)
            .collect(),
    )
}

/// Amplitude + bandas (Goertzel em frequências log 40Hz–9kHz)
/// de uma janela de PCM centrada em `offset`.
pub fn levels_from_pcm(pcm: &[f32], sr: f64, offset: f64) -> (f32, [f32; 24]) {
    let mut bands = [0.0f32; 24];
    if pcm.len() < 2048 {
        // sem áudio legível: pulso determinístico pelo tempo
        let t = offset.max(0.0) as f32;
        let amp = 0.45 + 0.35 * (t * 7.3).sin().abs() * (t * 1.7).sin().abs();
        for (i, b) in bands.iter_mut().enumerate() {
            *b = (amp * (0.55 + 0.45 * (t * (2.0 + i as f32 * 0.9) + i as f32).sin().abs()))
                .clamp(0.0, 1.0);
        }
        return (amp.clamp(0.0, 1.0), bands);
    }
    let center = ((offset.max(0.0) * sr) as usize).min(pcm.len() - 1);
    let win = 2048usize;
    let start = center.saturating_sub(win / 2).min(pcm.len() - win.min(pcm.len()));
    let seg = &pcm[start..(start + win).min(pcm.len())];
    let rms = (seg.iter().map(|x| x * x).sum::<f32>() / seg.len() as f32).sqrt();
    let amp = (rms * 3.2).clamp(0.0, 1.0);
    for (i, b) in bands.iter_mut().enumerate() {
        // 40Hz → 9kHz em escala log
        let freq = 40.0f64 * (9000.0f64 / 40.0).powf(i as f64 / 23.0);
        let w = 2.0 * std::f64::consts::PI * freq / sr;
        let coeff = 2.0 * w.cos();
        let (mut s1, mut s2) = (0.0f64, 0.0f64);
        for (n, &x) in seg.iter().enumerate() {
            // janela de Hann pra não vazar tanto entre bandas
            let hann = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * n as f64 / seg.len() as f64).cos();
            let s0 = x as f64 * hann + coeff * s1 - s2;
            s2 = s1;
            s1 = s0;
        }
        let power = (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0);
        let mag = (power.sqrt() / seg.len() as f64) as f32;
        *b = (mag * 14.0).clamp(0.0, 1.0);
    }
    (amp, bands)
}

/// Detecção de batidas: PCM mono 22050Hz, onset por energia em
/// janelas de ~23ms com limiar adaptativo. Retorna (tempos, bpm).
pub fn detect_beats(path: &Path, start: f64, len: f64) -> Result<(Vec<f64>, f64), String> {
    let mut cmd = Command::new(tool_path("ffmpeg"));
    cmd.args(["-v", "error", "-ss", &format!("{start:.3}"), "-t", &format!("{len:.3}"), "-i"])
        .arg(path)
        .args(["-vn", "-ac", "1", "-ar", "22050", "-f", "s16le", "-"]);
    hide_console(&mut cmd);
    let out = cmd.output().map_err(|e| format!("ffmpeg não rodou: {e}"))?;
    if !out.status.success() || out.stdout.len() < 4096 {
        return Err("não consegui ler o áudio desse clipe pra detectar batidas".into());
    }
    let samples: Vec<f32> = out
        .stdout
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0)
        .collect();
    Ok(beats_from_pcm(&samples, 22050.0))
}


/// Edição Dinâmica: acha pausas/silêncios no áudio do arquivo
/// (trecho [start, start+len] da fonte). Devolve os intervalos
/// de silêncio (segundos relativos ao início do trecho) com pelo
/// menos `min_dur` segundos abaixo de `threshold_db`.
pub fn detect_silences(
    path: &Path,
    start: f64,
    len: f64,
    threshold_db: Option<f32>,
    min_dur: f64,
) -> Result<(Vec<(f64, f64)>, f32), String> {
    let mut cmd = Command::new(tool_path("ffmpeg"));
    cmd.args(["-v", "error", "-ss", &format!("{start:.3}"), "-t", &format!("{len:.3}"), "-i"])
        .arg(path)
        .args(["-vn", "-ac", "1", "-ar", "22050", "-f", "s16le", "-"]);
    hide_console(&mut cmd);
    let out = cmd.output().map_err(|e| format!("ffmpeg não rodou: {e}"))?;
    if !out.status.success() || out.stdout.len() < 4096 {
        return Err("não consegui ler o áudio desse clipe pra achar as pausas".into());
    }
    let samples: Vec<f32> = out
        .stdout
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0)
        .collect();
    let used = threshold_db.unwrap_or_else(|| auto_threshold_db(&samples, 22050.0));
    Ok((silences_from_pcm(&samples, 22050.0, used, min_dur), used))
}

/// Limiar automático: piso de ruído = percentil 10 do RMS
/// (janelas de 10ms), fala = percentil 90; limiar fica 12 dB
/// acima do ruído, sem passar de 12 dB abaixo da fala.
pub fn auto_threshold_db(samples: &[f32], sr: f64) -> f32 {
    let win = ((sr * 0.01) as usize).max(1);
    let mut dbs: Vec<f32> = samples
        .chunks(win)
        .filter(|seg| seg.len() == win)
        .map(|seg| {
            let rms = (seg.iter().map(|x| x * x).sum::<f32>() / win as f32).sqrt();
            20.0 * rms.max(1e-6).log10()
        })
        .collect();
    if dbs.is_empty() {
        return -40.0;
    }
    dbs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let pct = |p: f32| dbs[((dbs.len() - 1) as f32 * p) as usize];
    let noise = pct(0.10);
    let speech = pct(0.90);
    (noise + 12.0).min(speech - 12.0).clamp(-60.0, -20.0)
}

/// Núcleo puro da detecção: janelas de 10ms, RMS em dBFS abaixo
/// do limiar = silêncio; sequências de pelo menos `min_dur`
/// viram pausa. Respiro curto de ruído (<0,15s) no meio de uma
/// pausa não quebra ela em duas.
pub fn silences_from_pcm(
    samples: &[f32],
    sr: f64,
    threshold_db: f32,
    min_dur: f64,
) -> Vec<(f64, f64)> {
    let win = ((sr * 0.01) as usize).max(1);
    let n_win = samples.len() / win;
    if n_win == 0 {
        return Vec::new();
    }
    let threshold = 10f32.powf(threshold_db / 20.0);
    let silent: Vec<bool> = (0..n_win)
        .map(|i| {
            let seg = &samples[i * win..(i + 1) * win];
            let rms = (seg.iter().map(|x| x * x).sum::<f32>() / win as f32).sqrt();
            rms < threshold
        })
        .collect();
    // sequências de silêncio, fundindo respiros curtos
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < n_win {
        if !silent[i] {
            i += 1;
            continue;
        }
        let start = i;
        let mut end = i;
        let mut gap = 0usize;
        while end + 1 < n_win {
            if silent[end + 1] {
                end += 1;
                gap = 0;
            } else {
                gap += 1;
                if gap > 15 {
                    break; // >0,15s de som: a pausa acabou antes
                }
                end += 1;
            }
        }
        // volta o respiro final: a pausa termina no último silêncio
        let mut real_end = end;
        while real_end > start && !silent[real_end] {
            real_end -= 1;
        }
        runs.push((start, real_end));
        i = end + 1;
    }
    runs.into_iter()
        .map(|(a, b)| (a as f64 * 0.01, (b + 1) as f64 * 0.01))
        .filter(|(a, b)| b - a >= min_dur)
        .collect()
}

pub fn beats_from_pcm(samples: &[f32], sr: f64) -> (Vec<f64>, f64) {
    let win = 512usize;
    let hop = 256usize;
    let mut energy: Vec<f32> = Vec::new();
    let mut i = 0;
    while i + win <= samples.len() {
        let e: f32 = samples[i..i + win].iter().map(|s| s * s).sum::<f32>() / win as f32;
        energy.push(e.sqrt());
        i += hop;
    }
    if energy.len() < 20 {
        return (Vec::new(), 0.0);
    }
    // fluxo espectral simplificado: subida de energia
    let mut beats = Vec::new();
    let mut last = -1.0f64;
    for k in 2..energy.len() - 1 {
        let lo = k.saturating_sub(43); // ~0,5s de contexto
        let ctx: Vec<f32> = energy[lo..k].to_vec();
        let mean = ctx.iter().sum::<f32>() / ctx.len().max(1) as f32;
        let rise = energy[k] - energy[k - 1];
        let t = k as f64 * hop as f64 / sr;
        if energy[k] > mean * 1.45 + 0.02
            && rise > 0.01
            && energy[k] >= energy[k + 1]
            && t - last > 0.24
        {
            beats.push(t);
            last = t;
        }
    }
    // BPM pela mediana dos intervalos (dobra/corta pra faixa 70–180)
    let bpm = if beats.len() > 3 {
        let mut iv: Vec<f64> = beats.windows(2).map(|w| w[1] - w[0]).collect();
        iv.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let med = iv[iv.len() / 2];
        let mut b = 60.0 / med.max(0.1);
        while b < 70.0 {
            b *= 2.0;
        }
        while b > 180.0 {
            b /= 2.0;
        }
        b
    } else {
        0.0
    };
    (beats, bpm)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ir_e_voltar_sem_dar_volta_loop_perfeito() {
        // dar voltas: meia volta no meio, volta inteira no fim
        assert!((spin_angle(0.5, 1.0, false, 40.0) - std::f32::consts::PI).abs() < 1e-5);
        // ir e voltar: começa de frente, vai até +40°, volta de
        // frente no meio, vai até -40° e emenda de frente no fim
        let swing = 40.0f32.to_radians();
        assert!(spin_angle(0.0, 1.0, true, 40.0).abs() < 1e-6);
        assert!((spin_angle(0.25, 1.0, true, 40.0) - swing).abs() < 1e-5);
        assert!(spin_angle(0.5, 1.0, true, 40.0).abs() < 1e-5);
        assert!((spin_angle(0.75, 1.0, true, 40.0) + swing).abs() < 1e-5);
        assert!(spin_angle(1.0, 1.0, true, 40.0).abs() < 1e-5);
        // nunca passa do ângulo da ida (sem volta completa),
        // mesmo com várias idas-e-voltas
        for i in 0..=1000 {
            let a = spin_angle(i as f64 / 1000.0, 5.0, true, 40.0);
            assert!(a.abs() <= swing + 1e-5, "ângulo {a} passou da ida");
        }
    }

    #[test]
    fn drop_aceitacao_extensao_e_conteudo() {
        // extensão maiúscula/mista normaliza
        assert_eq!(normalized_ext(Path::new("VIDEO.MP4")), "mp4");
        assert_eq!(normalized_ext(Path::new("música do coração.Mp3")), "mp3");
        assert_eq!(normalized_ext(Path::new("sem-extensao")), "");
        // download temporário do navegador é reconhecido em qualquer caixa
        assert!(is_temp_download(Path::new("video.mp4.crdownload")));
        assert!(is_temp_download(Path::new("video.mp4.CRDOWNLOAD")));
        assert!(is_temp_download(Path::new("audio.mp3.part")));
        assert!(is_temp_download(Path::new("video.webm.download")));
        assert!(!is_temp_download(Path::new("video.mp4")));
        // classificação por conteúdo: áudio entra mesmo com
        // extensão estranha/maiúscula já normalizada ou sem ext
        assert_eq!(classify_media("xyz", "mp3", false, true, 0, 180.0), Some(MediaKind::Audio));
        assert_eq!(classify_media("", "aac", false, true, 0, 180.0), Some(MediaKind::Audio));
        assert_eq!(classify_media("", "h264", true, true, 900, 30.0), Some(MediaKind::Video));
        // vídeo sem duração nos metadados NÃO vira imagem nem some
        assert_eq!(classify_media("webm", "vp9", true, false, 0, 0.0), Some(MediaKind::Video));
        // imagem pelo codec mesmo sem extensão conhecida
        assert_eq!(classify_media("", "png", true, false, 1, 0.0), Some(MediaKind::Image));
        assert_eq!(classify_media("jpg", "mjpeg", true, false, 1, 0.0), Some(MediaKind::Image));
        assert_eq!(classify_media("gif", "gif", true, false, 40, 2.0), Some(MediaKind::Gif));
        assert_eq!(classify_media("txt", "", false, false, 0, 0.0), None);
        // tag DURATION do Matroska
        assert_eq!(parse_duration_tag("00:01:23.500000000"), Some(83.5));
        assert_eq!(parse_duration_tag("02:00"), Some(120.0));
        assert_eq!(parse_duration_tag("lixo"), None);
        // probe recusa download temporário/inexistente com motivo
        let e = probe(Path::new("video.mp4.crdownload")).unwrap_err();
        assert!(e.contains("ainda está baixando"), "{e}");
        let e = probe(Path::new("/nao/existe/musica.mp3")).unwrap_err();
        assert!(e.contains("não foi encontrado"), "{e}");
    }

    #[test]
    fn parse_dshow_lista_microfones() {
        let text = r#"
[dshow @ 0000] DirectShow video devices (some may be both video and audio devices)
[dshow @ 0000]  "Integrated Camera"
[dshow @ 0000]     Alternative name "@device_pnp_\\?\usb#vid"
[dshow @ 0000] DirectShow audio devices
[dshow @ 0000]  "Microfone (USB Audio)"
[dshow @ 0000]     Alternative name "@device_cm_{33D9A762}"
[dshow @ 0000]  "Microfone Realtek"
[dshow @ 0000]     Alternative name "@device_cm_{33D9A762}"
"#;
        assert_eq!(
            parse_dshow_devices(text, true),
            vec!["Microfone (USB Audio)", "Microfone Realtek"]
        );
        // saída não vem no dshow: vazio, sem inventar
        assert!(parse_dshow_devices(text, false).is_empty());
        assert!(parse_dshow_devices("", true).is_empty());
    }

    #[test]
    fn parse_dshow_variacoes() {
        // build nova: sufixo (audio)/(video), CRLF, duplicado
        let text = "[dshow @ 1] DirectShow video devices\r\n\
[dshow @ 1]  \"Webcam\" (video)\r\n\
[dshow @ 1]     Alternative name \"@device_pnp_x\"\r\n\
[dshow @ 1] DirectShow audio devices\r\n\
[dshow @ 1]  \"Microfone (Realtek(R) Audio)\" (audio)\r\n\
[dshow @ 1]     Alternative name \"@device_cm_{1}\"\r\n\
[dshow @ 1]  \"Microfone (Realtek(R) Audio)\" (audio)\r\n\
[dshow @ 1]  \"Headset (USB)\" (audio)\r\n\
dummy: Immediate exit requested\r\n";
        assert_eq!(
            parse_dshow_devices(text, true),
            vec!["Microfone (Realtek(R) Audio)", "Headset (USB)"]
        );
        // áudio antes do vídeo, sem prefixo de log
        let text = "DirectShow audio devices (some may be both video and audio devices)\n\
  \"Mic A\"\n\
     Alternative name \"@device_cm_{2}\"\n\
DirectShow video devices\n\
  \"Camera\"\n";
        assert_eq!(parse_dshow_devices(text, true), vec!["Mic A"]);
        // sem cabeçalho: sufixo (audio) decide, (video) fora
        let text = "[dshow @ 2]  \"Camera\" (video)\n[dshow @ 2]  \"Mic B\" (audio)\n";
        assert_eq!(parse_dshow_devices(text, true), vec!["Mic B"]);
        // nome com aspa escapada e nome sem aspas na seção
        let text = "DirectShow audio devices\n  \"Mic \\\"Pro\\\"\"\n  Microfone simples\n";
        assert_eq!(
            parse_dshow_devices(text, true),
            vec!["Mic \"Pro\"", "Microfone simples"]
        );
        // erro sem seção: nada inventado + motivo curto
        let text = "[dshow @ 3] Could not find video device with name [dummy]\n\
Error opening input file dummy.\n";
        assert!(parse_dshow_devices(text, true).is_empty());
        assert!(dshow_error_reason(text).contains("não listou"));
        // seção vazia: motivo próprio
        assert!(dshow_error_reason("DirectShow audio devices\n")
            .contains("nenhum microfone"));
        // saídas do PowerShell: limpa e deduplica
        assert_eq!(
            parse_output_lines("Alto-falantes (Realtek)\r\n\r\nFone USB\nFone USB\n"),
            vec!["Alto-falantes (Realtek)", "Fone USB"]
        );
        assert!(parse_output_lines("").is_empty());
    }

    #[test]
    fn comando_com_timeout_mata_e_avisa() {
        // comando que dorme além do prazo: erro curto, sem travar
        let mut cmd = if cfg!(windows) {
            let mut c = Command::new("powershell");
            c.args(["-NoProfile", "-Command", "Start-Sleep -Seconds 10"]);
            c
        } else {
            let mut c = Command::new("sleep");
            c.arg("10");
            c
        };
        let t0 = Instant::now();
        let err = run_command_timeout(
            std::mem::replace(&mut cmd, Command::new("true")),
            Duration::from_millis(300),
            "teste",
        )
        .unwrap_err();
        assert!(err.contains("demorou demais"), "{err}");
        assert!(t0.elapsed() < Duration::from_secs(5));
        // comando rápido devolve stdout mesmo saindo com erro
        let mut cmd = if cfg!(windows) {
            let mut c = Command::new("powershell");
            c.args(["-NoProfile", "-Command", "Write-Output oi; exit 1"]);
            c
        } else {
            let mut c = Command::new("sh");
            c.args(["-c", "echo oi; echo erro >&2; exit 1"]);
            c
        };
        let (ok, stdout, _stderr) = run_command_timeout(
            std::mem::replace(&mut cmd, Command::new("true")),
            Duration::from_secs(5),
            "teste",
        )
        .unwrap();
        assert!(!ok);
        assert!(stdout.contains("oi"), "{stdout}");
    }


    #[test]
    fn alpha_vp9_usa_libvpx_e_pad_transparente() {
        assert!(pix_fmt_has_alpha("yuva420p"));
        assert!(pix_fmt_has_alpha("rgba"));
        assert!(!pix_fmt_has_alpha("yuv420p"));
        let mut clip = Clip::new(1, PathBuf::from("cd.webm"), MediaKind::Video, 2.0, 1080, 1080, false);
        clip.has_alpha = true;
        clip.video_codec = "vp9".into();
        clip.fit = FitMode::Fit;
        assert_eq!(alpha_decoder(&clip), Some("libvpx-vp9"));
        assert!(fit_chain(&clip, 1280, 720).contains("black@0"));
        // sem alpha: decoder padrão (hwaccel), pad preto
        clip.has_alpha = false;
        clip.video_codec = "h264".into();
        assert_eq!(alpha_decoder(&clip), None);
        assert!(fit_chain(&clip, 1280, 720).contains(":black,") || fit_chain(&clip, 1280, 720).ends_with(":black"));
    }

    #[test]
    fn silences_detect_long_pauses() {
        let sr = 22050.0;
        let mut samples = Vec::new();
        let tone = |secs: f64, amp: f32, out: &mut Vec<f32>| {
            let n = (secs * sr) as usize;
            for i in 0..n {
                out.push((i as f32 * 0.2).sin() * amp);
            }
        };
        tone(2.0, 0.5, &mut samples); // fala
        tone(4.0, 0.0, &mut samples); // pausa longa
        tone(2.0, 0.5, &mut samples); // fala
        tone(1.0, 0.0, &mut samples); // pausa curta (<3s, fica)
        tone(2.0, 0.5, &mut samples);
        let found = silences_from_pcm(&samples, sr, -40.0, 3.0);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!((found[0].0 - 2.0).abs() < 0.1, "{found:?}");
        assert!((found[0].1 - 6.0).abs() < 0.1, "{found:?}");
        // limiar alto demais: até a fala vira "silêncio"
        let all = silences_from_pcm(&samples, sr, -3.0, 3.0);
        assert_eq!(all.len(), 1);
        assert!(all[0].1 - all[0].0 > 10.0);
    }

    #[test]
    fn beats_detect_clicks() {
        // cliques a cada 0,5s (120 BPM) por 6s
        let sr = 22050.0;
        let mut pcm = vec![0.0f32; (sr * 6.0) as usize];
        for beat in 0..12 {
            let start = (beat as f64 * 0.5 * sr) as usize;
            for i in 0..800 {
                if start + i < pcm.len() {
                    pcm[start + i] = 0.9 * (1.0 - i as f32 / 800.0);
                }
            }
        }
        let (beats, bpm) = beats_from_pcm(&pcm, sr);
        assert!(beats.len() >= 8, "achou {} batidas", beats.len());
        assert!((bpm - 120.0).abs() < 25.0, "bpm {bpm}");
    }

    #[test]
    fn pitch_junto_usa_resample_e_manter_usa_atempo() {
        let manter = speed_chain(2.0, false);
        assert!(manter.iter().all(|f| f.starts_with("atempo")));
        let junto = speed_chain(2.0, true);
        assert!(junto.iter().any(|f| f == "asetrate=96000"), "{junto:?}");
        let junto = speed_chain(0.5, true);
        assert!(junto.iter().any(|f| f == "asetrate=24000"), "{junto:?}");
        assert!(speed_chain(1.0, true).is_empty());
    }

    #[test]
    fn tracking_segue_objeto_se_movendo() {
        if !tool_available("ffmpeg") {
            return;
        }
        let dir = std::env::temp_dir().join("cgv-track-test");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("move.mp4");
        let ok = Command::new(tool_path("ffmpeg"))
            .args(["-y", "-v", "error", "-f", "lavfi", "-i", "color=c=black:s=320x180:d=3:r=30",
                   "-f", "lavfi", "-i", "color=c=white:s=40x40:d=3:r=30",
                   "-filter_complex", "overlay=x='20+40*t':y=70", "-c:v", "libx264"])
            .arg(&path)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            return;
        }
        let clip = Clip::new(1, path, MediaKind::Video, 3.0, 320, 180, false);
        // objeto começa em x=20..60 (centro 40/320=0.125), y=70..110
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);
        let kfs = track_point(&clip, (0.125, 0.5), &cancel, &progress).unwrap();
        let last = kfs.last().unwrap();
        // andou ~120px pra direita = +0.375 em x normalizado
        assert!(last.x > 0.2, "x final {} (esperado seguir pra direita)", last.x);
        assert_eq!(progress.load(Ordering::Relaxed), 100);
    }
}
