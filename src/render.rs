//! Exportação: decodifica cada clipe (vídeo/imagem/GIF/áudio-visual)
//! com FFmpeg, aplica os efeitos em Rust frame a frame e manda pro
//! encoder. Formatos: MP4, WebM, GIF animado e MP3 (só áudio).

use crate::effects::{
    blend_frames, compose_join_transition, process_clip_frame_bg, Frame, FxState,
};
use crate::media::{decode_command, decode_command_fmt, hide_console, speed_chain, tool_path, DecodeSpec};
use crate::model::{Clip, MediaKind, Project, Transition};
use rayon::prelude::*;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExportFormat {
    Mp4,
    WebM,
    Gif,
    Mp3,
}

impl ExportFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::Mp4 => "MP4",
            Self::WebM => "WebM",
            Self::Gif => "GIF animado",
            Self::Mp3 => "MP3 (só áudio)",
        }
    }
    pub fn ext(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::WebM => "webm",
            Self::Gif => "gif",
            Self::Mp3 => "mp3",
        }
    }
}

#[derive(Clone)]
pub struct ExportOpts {
    pub output: PathBuf,
    pub format: ExportFormat,
    /// Índice em RESOLUTION_NAMES (0=4K ... 7=32bits).
    pub resolution: usize,
    pub fps: u32,
    pub crf: u32,
    /// Índice interno da qualidade. Na janela só aparecem
    /// Cinema(4), Alta(0), Média(1), Baixa(2) e Super Low
    /// Res(8); 3/5/6/7 são legados/presets internos (CLI
    /// antiga e Fast Export WhatsApp).
    pub quality: usize,
}

/// Tamanho do vídeo no modo 2007: cabe numa caixa 426×320
/// mantendo a proporção do formato (16:9 vira 426×240, 9:16
/// vira 180×320, quadrado 320×320...), dimensões pares.
pub fn potato_size(w: u32, h: u32) -> (u32, u32) {
    fit_size(w, h, 426, 320)
}

/// Resoluções da janela de exportação, da maior pra menor.
/// 32bits é estética: lado menor com 32px, proporção mantida.
pub const RESOLUTION_NAMES: [&str; 8] =
    ["4K", "1080p", "720p", "480p", "360p", "240p", "144p", "32bits"];
/// Lado menor alvo de cada resolução.
pub const RESOLUTION_SHORT_SIDE: [u32; 8] = [2160, 1080, 720, 480, 360, 240, 144, 32];

/// Escala (w,h) pra o lado menor virar o alvo da resolução,
/// mantendo a proporção e dimensões pares (mínimo 2).
pub fn resolution_size(w: u32, h: u32, resolution: usize) -> (u32, u32) {
    let target = RESOLUTION_SHORT_SIDE[resolution.min(7)] as f64;
    let scale = target / w.min(h).max(1) as f64;
    let even = |v: f64| (((v.round() as u32) / 2) * 2).max(2);
    (even(w as f64 * scale), even(h as f64 * scale))
}

/// Tamanho final da exportação: resolução (ou personalizado,
/// que manda) já com a caixa da qualidade aplicada.
pub fn export_dimensions(project: &Project, resolution: usize, quality: usize) -> (u32, u32) {
    let (w, h) = project.canvas_resolution_size(resolution);
    quality_size(w, h, quality)
}

/// Cabe numa caixa mantendo a proporção, dimensões pares, sem crescer.
pub fn fit_size(w: u32, h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let scale = (max_w as f64 / w.max(1) as f64)
        .min(max_h as f64 / h.max(1) as f64)
        .min(1.0);
    let even = |v: f64| ((v.round() as u32) / 2 * 2).max(2);
    (even(w as f64 * scale), even(h as f64 * scale))
}

/// Perfil de cada qualidade de exportação (índices 0..=8).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QualityProfile {
    pub fit_box: Option<(u32, u32)>,
    pub fps_cap: Option<u32>,
    pub crf: u32,
    pub webm_crf: u32,
    pub bitrate_kbps: Option<u32>,
    pub audio_kbps: u32,
    pub preset: &'static str,
}

pub fn quality_profile(quality: usize) -> QualityProfile {
    match quality {
        // 2007: degradado de propósito, áudio cheio
        3 => QualityProfile { fit_box: Some((426, 320)), fps_cap: Some(15), crf: 42, webm_crf: 48, bitrate_kbps: Some(80), audio_kbps: 160, preset: "veryfast" },
        // Cinema: máxima, HD forçado, CRF baixíssimo, áudio 256k
        4 => QualityProfile { fit_box: None, fps_cap: None, crf: 14, webm_crf: 18, bitrate_kbps: Some(40000), audio_kbps: 256, preset: "medium" },
        // YouTube: HD, bitrate recomendado da plataforma, áudio 192k
        5 => QualityProfile { fit_box: None, fps_cap: None, crf: 18, webm_crf: 24, bitrate_kbps: Some(12000), audio_kbps: 192, preset: "medium" },
        // Reels/TikTok: até 1080x1920, 30 fps, nítida e leve
        6 => QualityProfile { fit_box: Some((1080, 1920)), fps_cap: Some(30), crf: 20, webm_crf: 28, bitrate_kbps: Some(6000), audio_kbps: 160, preset: "veryfast" },
        // WhatsApp: arquivo pequeno pra mandar no zap
        7 => QualityProfile { fit_box: Some((854, 854)), fps_cap: Some(30), crf: 28, webm_crf: 36, bitrate_kbps: Some(1000), audio_kbps: 96, preset: "veryfast" },
        // Super Low Res: degradação extrema (CRF/bitrate/fps),
        // áudio em qualidade cheia; o tamanho quem manda é a
        // resolução escolhida (144p/32bits combinam com ela)
        8 => QualityProfile { fit_box: None, fps_cap: Some(12), crf: 46, webm_crf: 52, bitrate_kbps: Some(40), audio_kbps: 160, preset: "veryfast" },
        // alta / normal / leve (crf vem do chamador p/ 0..=2)
        q => QualityProfile { fit_box: None, fps_cap: None, crf: [18, 21, 26][q.min(2)], webm_crf: [26, 29, 34][q.min(2)], bitrate_kbps: None, audio_kbps: 160, preset: "veryfast" },
    }
}

/// Tamanho final já com a caixa da qualidade aplicada.
pub fn quality_size(w: u32, h: u32, quality: usize) -> (u32, u32) {
    match quality_profile(quality).fit_box {
        Some((mw, mh)) => fit_size(w, h, mw, mh),
        None => (w, h),
    }
}

pub enum ExportMsg {
    Progress { done: u64, total: u64 },
    Done(Result<PathBuf, String>),
}

/// Encoder H.264 de GPU disponível neste FFmpeg, se houver.
fn gpu_encoder() -> Option<&'static str> {
    use std::sync::OnceLock;
    static ENC: OnceLock<Option<&'static str>> = OnceLock::new();
    *ENC.get_or_init(|| {
        let out = Command::new(tool_path("ffmpeg"))
            .args(["-hide_banner", "-encoders"])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        for enc in ["h264_nvenc", "h264_amf", "h264_qsv"] {
            if !text.contains(enc) {
                continue;
            }
            // testa de verdade: encoder listado sem GPU/driver falha
            let test = Command::new(tool_path("ffmpeg"))
                .args([
                    "-v", "error", "-f", "lavfi", "-i", "color=black:s=256x256:r=1",
                    "-frames:v", "1", "-c:v", enc, "-f", "null", "-",
                ])
                .output();
            if test.map(|o| o.status.success()).unwrap_or(false) {
                return Some(enc);
            }
        }
        None
    })
}

pub fn spawn_export(
    project: Project,
    opts: ExportOpts,
    tx: Sender<ExportMsg>,
    cancel: Arc<AtomicBool>,
) {
    std::thread::spawn(move || {
        let result = export(&project, &opts, &tx, &cancel);
        let _ = tx.send(ExportMsg::Done(result));
    });
}

/// Filtro de áudio: corta, inverte se pedir, ajusta velocidade/volume
/// e concatena os clipes. Retorna (filter_complex, label de saída).
fn audio_chain(clip: &crate::model::Clip) -> Vec<String> {
    // esticado além da fonte: corta o trecho [in, fim da fonte),
    // repete com aloop e apara no tamanho total do clipe
    let seg_end = if clip.loop_active() {
        clip.source_duration
    } else {
        clip.out_sec
    };
    let mut chain = vec![
        format!("atrim=start={:.3}:end={:.3}", clip.in_sec, seg_end),
        "asetpts=PTS-STARTPTS".to_string(),
    ];
    if clip.reverse {
        chain.push("areverse".to_string());
    }
    if clip.loop_active() {
        chain.push("aloop=loop=-1:size=2147483647".to_string());
        chain.push(format!(
            "atrim=start={:.3}:end={:.3}",
            clip.loop_phase,
            clip.loop_phase + (clip.out_sec - clip.in_sec)
        ));
        chain.push("asetpts=PTS-STARTPTS".to_string());
    }
    // curva de velocidade: áudio acompanha pela velocidade efetiva média do trecho
    chain.extend(speed_chain(clip.effective_speed(), clip.pitch_follow));
    // ajuste de áudio: EQ 3 bandas, compressor, tirar ruído, normalizar
    if clip.eq[0].abs() > 0.1 {
        chain.push(format!("bass=g={:.1}", clip.eq[0]));
    }
    if clip.eq[1].abs() > 0.1 {
        chain.push(format!("equalizer=f=1000:width_type=o:width=2:g={:.1}", clip.eq[1]));
    }
    if clip.eq[2].abs() > 0.1 {
        chain.push(format!("treble=g={:.1}", clip.eq[2]));
    }
    if clip.denoise {
        chain.push("afftdn=nf=-25".to_string());
    }
    if clip.compressor {
        chain.push("acompressor=threshold=-18dB:ratio=4:attack=5:release=100".to_string());
    }
    if clip.normalize {
        chain.push("dynaudnorm=f=150:g=15".to_string());
    }
    chain.push(format!("volume={:.2}", if clip.muted { 0.0 } else { clip.volume }));
    chain.push("aresample=48000".to_string());
    chain
}

/// Input de áudio do encoder por clipe (índice casa com o
/// audio_filter). Clipe de texto não tem arquivo: entra um
/// silêncio lavfi curto de placeholder, senão o FFmpeg falha
/// abrindo path vazio mesmo sem usar o input.
fn add_clip_input(cmd: &mut Command, clip: &Clip) {
    if clip.kind == MediaKind::Text {
        cmd.args(["-f", "lavfi", "-t", "1", "-i", "anullsrc=cl=stereo:r=48000"]);
    } else {
        cmd.arg("-i").arg(&clip.path);
    }
}

fn audio_filter(project: &Project, first_input: usize) -> String {
    let mut filters: Vec<String> = Vec::new();
    // base V1: concat seco, mas onde há overlap (crossfade
    // estilo FL) os dois áudios se misturam com acrossfade do
    // tamanho exato da região sobreposta
    let base: Vec<usize> = project
        .clips
        .iter()
        .enumerate()
        .filter(|(_, c)| c.track == 0)
        .map(|(i, _)| i)
        .collect();
    for &i in &base {
        let clip = &project.clips[i];
        let input = first_input + i;
        if clip.has_audio && clip.kind != MediaKind::Image && clip.kind != MediaKind::Gif {
            filters.push(format!("[{input}:a]{}[a{i}]", audio_chain(clip).join(",")));
        } else {
            filters.push(format!(
                "anullsrc=cl=stereo:r=48000,atrim=0:{:.3}[a{i}]",
                clip.duration()
            ));
        }
    }
    if base.is_empty() {
        filters.push("anullsrc=cl=stereo:r=48000,atrim=0:1[abase]".to_string());
    } else {
        let mut cur = format!("a{}", base[0]);
        for (pos, &i) in base.iter().enumerate().skip(1) {
            let ov = project.overlap_of(i);
            let out = if pos == base.len() - 1 {
                "abase".to_string()
            } else {
                format!("ab{pos}")
            };
            if ov > 0.01 {
                filters.push(format!(
                    "[{cur}][a{i}]acrossfade=d={ov:.3}:c1=tri:c2=tri[{out}]"
                ));
            } else {
                filters.push(format!("[{cur}][a{i}]concat=n=2:v=0:a=1[{out}]"));
            }
            cur = out;
        }
        if base.len() == 1 {
            filters.push(format!("[{cur}]anull[abase]"));
        }
    }
    // trilhas extras (V2/V3 com áudio, A2 e A3): mixadas no tempo
    // certo; clipes da mesma trilha sobrepostos ganham fade
    // cruzado na região do overlap (um sai, o outro entra)
    let mut mix_labels = String::from("[abase]");
    let mut mix_count = 1usize;
    for (i, clip) in project.clips.iter().enumerate() {
        if clip.track == 0 || !clip.has_audio || clip.kind == MediaKind::Image || clip.kind == MediaKind::Gif {
            continue;
        }
        let input = first_input + i;
        let delay_ms = (clip.start_time * 1000.0).round() as i64;
        let mut chain = audio_chain(clip);
        let (fade_in, fade_out) = same_track_overlap_fades(project, i);
        if fade_in > 0.01 {
            chain.push(format!("afade=t=in:st=0:d={fade_in:.3}"));
        }
        if fade_out > 0.01 {
            let st = (clip.duration() - fade_out).max(0.0);
            chain.push(format!("afade=t=out:st={st:.3}:d={fade_out:.3}"));
        }
        filters.push(format!(
            "[{input}:a]{},adelay={delay_ms}|{delay_ms}[ax{i}]",
            chain.join(",")
        ));
        mix_labels.push_str(&format!("[ax{i}]"));
        mix_count += 1;
    }
    if mix_count > 1 {
        filters.push(format!(
            "{mix_labels}amix=inputs={mix_count}:duration=first:dropout_transition=0[aout]"
        ));
    } else {
        filters.push("[abase]anull[aout]".to_string());
    }
    filters.join(";")
}

/// Fades cruzados de um clipe de trilha sobreposta: quanto do
/// começo dele está sobre o clipe anterior da mesma trilha
/// (fade in) e quanto do fim está sob o próximo (fade out).
pub fn same_track_overlap_fades(project: &Project, idx: usize) -> (f64, f64) {
    let clip = &project.clips[idx];
    if clip.track == 0 {
        return (0.0, 0.0);
    }
    let start = clip.start_time;
    let end = start + clip.duration();
    let mut fade_in = 0.0f64;
    let mut fade_out = 0.0f64;
    for (j, other) in project.clips.iter().enumerate() {
        if j == idx || other.track != clip.track {
            continue;
        }
        let o_start = other.start_time;
        let o_end = o_start + other.duration();
        if o_start < start && o_end > start {
            fade_in = fade_in.max((o_end.min(end) - start).max(0.0));
        }
        if o_start > start && o_start < end {
            fade_out = fade_out.max((end - o_start).max(0.0));
        }
    }
    (fade_in.min(clip.duration()), fade_out.min(clip.duration()))
}


/// Clipe sem nenhum processamento de pixel: o decoder pode
/// entregar yuv420p direto pro encoder (caminho rapido, sem
/// RGBA, sem efeito, sem copia extra) — igual CapCut em
/// trecho limpo.
fn clip_fast_path(project: &Project, idx: usize, start: f64, dur: f64) -> bool {
    let c = &project.clips[idx];
    if c.kind != MediaKind::Video
        || crate::media::clip_has_alpha(c)
        || c.effects.iter().any(|e| e.enabled && e.intensity > 0.5)
        || c.adjustments_active()
        || !c.text.trim().is_empty()
        || (c.transform_scale - 1.0).abs() > 0.001
        || c.transform_x.abs() > 0.001
        || c.transform_y.abs() > 0.001
        || c.crop.iter().any(|v| *v > 0.001)
        || !c.keyframes.is_empty()
        || c.mask_shape != 0
        || c.opacity < 0.999
        || c.fade_in > 0.01
        || c.fade_out > 0.01
        || c.transition != Transition::None
        || c.join_transition != Transition::None
        || format!("{:?}", c.chroma_bg_mode) != "Transparent"
    {
        return false;
    }
    // overlay ativo em qualquer ponto do trecho exige compor
    let end = start + dur;
    !project.clips.iter().enumerate().any(|(j, o)| {
        j != idx && crate::model::is_overlay_video_track(o.track)
            && o.start_time < end && o.start_time + o.duration() > start
    })
}

/// RGBA -> yuv420p (BT.601 limited, igual a conversao padrao
/// do FFmpeg), linhas em paralelo. Saida: Y + U + V.
fn rgba_to_yuv420(frame: &Frame, out: &mut Vec<u8>) {
    let (w, h) = (frame.w as usize, frame.h as usize);
    out.clear();
    out.resize(w * h * 3 / 2, 0);
    let (y_plane, uv) = out.split_at_mut(w * h);
    let (u_plane, v_plane) = uv.split_at_mut(w * h / 4);
    let src = &frame.data;
    y_plane.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let base = y * w * 4;
        for x in 0..w {
            let i = base + x * 4;
            let (r, g, b) = (src[i] as i32, src[i + 1] as i32, src[i + 2] as i32);
            row[x] = (((66 * r + 129 * g + 25 * b + 128) >> 8) + 16).clamp(0, 255) as u8;
        }
    });
    let cw = w / 2;
    u_plane.par_chunks_mut(cw).zip(v_plane.par_chunks_mut(cw)).enumerate().for_each(|(cy, (urow, vrow))| {
        for cx in 0..cw {
            let (mut r, mut g, mut b) = (0i32, 0i32, 0i32);
            for dy in 0..2 {
                for dx in 0..2 {
                    let i = ((cy * 2 + dy) * w + cx * 2 + dx) * 4;
                    r += src[i] as i32;
                    g += src[i + 1] as i32;
                    b += src[i + 2] as i32;
                }
            }
            let (r, g, b) = (r / 4, g / 4, b / 4);
            urow[cx] = (((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128).clamp(0, 255) as u8;
            vrow[cx] = (((112 * r - 94 * g - 18 * b + 128) >> 8) + 128).clamp(0, 255) as u8;
        }
    });
}

pub fn export(
    project: &Project,
    opts: &ExportOpts,
    tx: &Sender<ExportMsg>,
    cancel: &AtomicBool,
) -> Result<PathBuf, String> {
    if project.clips.is_empty() {
        return Err("timeline vazia — adiciona uma mídia primeiro".into());
    }
    if opts.format == ExportFormat::Mp3 {
        return export_mp3(project, opts, tx);
    }
    // qualidade só mexe em MP4/WebM; GIF e MP3 saem como sempre
    let profiled = matches!(opts.format, ExportFormat::Mp4 | ExportFormat::WebM);
    let profile = quality_profile(opts.quality);
    // personalizado sai exato; qualidade com caixa (2007/WhatsApp/
    // 144p...) continua limitando por cima no quality_size abaixo
    let (w, h) = project.canvas_resolution_size(opts.resolution);
    let (w, h) = if profiled { quality_size(w, h, opts.quality) } else { (w, h) };
    let fps = if opts.format == ExportFormat::Gif {
        24
    } else if profiled {
        match profile.fps_cap {
            Some(cap) => opts.fps.clamp(1, cap),
            None => opts.fps.max(1),
        }
    } else {
        opts.fps.max(1)
    };
    let audio_k = format!("{}k", profile.audio_kbps);
    let total_frames: u64 = (project.total_duration() * fps as f64).round() as u64;

    // ---- encoder
    let mut cmd = Command::new(tool_path("ffmpeg"));
    let pipe_fmt = if opts.format == ExportFormat::Gif { "rgba" } else { "yuv420p" };
    cmd.args([
        "-y", "-v", "error",
        "-f", "rawvideo", "-pix_fmt", pipe_fmt,
        "-s", &format!("{w}x{h}"),
        "-r", &fps.to_string(),
        "-i", "pipe:0",
    ]);
    match opts.format {
        ExportFormat::Gif => {
            cmd.args([
                "-filter_complex",
                "[0:v]split[a][b];[a]palettegen=max_colors=256[p];[b][p]paletteuse=dither=bayer:bayer_scale=3[v]",
                "-map", "[v]", "-loop", "0",
            ]);
        }
        ExportFormat::Mp4 | ExportFormat::WebM => {
            for clip in &project.clips {
                add_clip_input(&mut cmd, clip);
            }
            cmd.args(["-filter_complex", &audio_filter(project, 1)])
                .args(["-map", "0:v", "-map", "[aout]"]);
            if opts.format == ExportFormat::Mp4 {
                // degradadas (2007/Super Low) forçam x264 pra
                // degradar exato; o resto usa GPU quando tiver
                // (NVENC/AMF/QSV preset rapido, igual CapCut),
                // senao x264 preset rapido por qualidade
                let degraded = matches!(opts.quality, 3 | 8);
                let gpu = if degraded { None } else { gpu_encoder() };
                match gpu {
                    Some(enc) => {
                        cmd.args(["-c:v", enc]);
                        if enc == "h264_nvenc" {
                            let preset = if opts.quality == 4 { "p3" } else { "p2" };
                            cmd.args(["-preset", preset, "-cq", &profile.crf.to_string()]);
                        } else if enc == "h264_amf" {
                            cmd.args(["-quality", "speed", "-qp_i", &profile.crf.to_string(), "-qp_p", &profile.crf.to_string()]);
                        } else {
                            cmd.args(["-preset", "veryfast", "-global_quality", &profile.crf.to_string()]);
                        }
                        if let Some(k) = profile.bitrate_kbps {
                            cmd.args(["-b:v", &format!("{k}k"), "-maxrate", &format!("{k}k"), "-bufsize", &format!("{}k", k * 2)]);
                        }
                    }
                    None => {
                        let preset = match opts.quality {
                            4 => "faster",
                            0 => "veryfast",
                            3 | 8 => profile.preset,
                            _ => "superfast",
                        };
                        cmd.args(["-c:v", "libx264", "-preset", preset, "-crf", &profile.crf.to_string()]);
                        if let Some(k) = profile.bitrate_kbps {
                            cmd.args(["-b:v", &format!("{k}k"), "-maxrate", &format!("{k}k"), "-bufsize", &format!("{}k", k * 2)]);
                        }
                    }
                }
                cmd.args([
                    "-pix_fmt", "yuv420p",
                    "-c:a", "aac", "-b:a", &audio_k,
                    "-movflags", "+faststart",
                ]);
            } else {
                // WebM: teto de bitrate do perfil (0 = só CRF),
                // Opus no bitrate de áudio do perfil
                let bv = profile
                    .bitrate_kbps
                    .map(|k| format!("{k}k"))
                    .unwrap_or_else(|| "0".into());
                cmd.args([
                    "-c:v", "libvpx-vp9", "-b:v", &bv,
                    "-crf", &profile.webm_crf.to_string(),
                    "-cpu-used", "4", "-row-mt", "1",
                    "-pix_fmt", "yuv420p",
                    "-c:a", "libopus", "-b:a", &audio_k,
                ]);
            }
        }
        ExportFormat::Mp3 => unreachable!(),
    }
    cmd.arg(&opts.output)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    hide_console(&mut cmd);
    let mut encoder = cmd.spawn().map_err(|e| format!("ffmpeg não rodou: {e}"))?;
    let mut enc_stdin = encoder.stdin.take().ok_or("sem stdin do encoder")?;
    let mut enc_stderr = encoder.stderr.take();
    let stderr_thread = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(mut e) = enc_stderr.take() {
            let _ = e.read_to_string(&mut s);
        }
        s
    });

    // abre o decoder de um ciclo do clipe: com loop, cada ciclo é
    // só o trecho [in, fim da fonte) e o decoder reabre no in
    fn spawn_cycle(
        clip: &crate::model::Clip,
        w: u32,
        h: u32,
        fps: u32,
        first: bool,
        pix_fmt: &str,
    ) -> std::io::Result<std::process::Child> {
        let seg = clip
            .loop_segment_len()
            .filter(|_| clip.loop_active() || clip.kind == MediaKind::Gif);
        // primeiro ciclo pode começar no meio do trecho (fase do
        // corte); os seguintes repetem o trecho inteiro do in
        let (source_start, source_len) = match seg {
            Some(seg) if first && clip.loop_phase > 0.001 => {
                (clip.source_time_at(0.0), seg - clip.loop_phase.rem_euclid(seg))
            }
            Some(seg) => (clip.in_sec, seg),
            None => (clip.in_sec, clip.out_sec - clip.in_sec),
        };
        let spec = DecodeSpec {
            clip,
            source_start,
            source_len: Some(source_len),
            w,
            h,
            fps_src: fps as f64 / clip.speed.max(0.05),
            frames: None,
            reverse: clip.reverse && !matches!(clip.kind, MediaKind::Image | MediaKind::Text),
        };
        decode_command_fmt(&spec, pix_fmt).spawn()
    }

    let mut overlays = OverlayStreams::new(w, h, fps);
    let mut chroma_bgs = ChromaBgStreams::new(w, h, fps);
    // ---- pipeline: decode adiantado (thread) -> processo ->
    // escrita pro encoder (thread), tudo sobreposto com
    // canais limitados (backpressure) e buffers reciclados.
    // Antes era decode do lote, processo, escrita, em serie:
    // decoder e encoder ficavam parados metade do tempo.
    let frame_bytes = (w * h * 4) as usize;
    let yuv_bytes = (w * h * 3 / 2) as usize;
    let mut done: u64 = 0;
    let mut timeline_start = 0.0f64;
    let mut failure: Option<String> = None;

    let (write_tx, write_rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(6);
    let (recycle_tx, recycle_rx) = std::sync::mpsc::channel::<Vec<u8>>();
    let writer_failed = Arc::new(AtomicBool::new(false));
    let writer = {
        let failed = writer_failed.clone();
        std::thread::spawn(move || {
            let mut stdin = enc_stdin;
            while let Ok(buf) = write_rx.recv() {
                if stdin.write_all(&buf).is_err() {
                    failed.store(true, Ordering::Relaxed);
                    break;
                }
                let _ = recycle_tx.send(buf);
            }
            drop(stdin);
        })
    };
    let mut pool: Vec<Vec<u8>> = Vec::new();

    let base_indices: Vec<usize> = project
        .clips
        .iter()
        .enumerate()
        .filter(|(_, c)| c.track == 0)
        .map(|(i, _)| i)
        .collect();
    'clips: for (base_pos, &clip_idx) in base_indices.iter().enumerate() {
        let clip = &project.clips[clip_idx];
        let mut join_stream: Option<JoinStream> = None;
        if clip.join_transition != Transition::None && base_pos > 0 {
            let prev = &project.clips[base_indices[base_pos - 1]];
            join_stream = JoinStream::open(
                prev.clone(),
                clip.join_transition_dur.clamp(0.05, 60.0),
                w,
                h,
                fps,
            );
        }
        let next_overlap = base_indices
            .get(base_pos + 1)
            .map(|&n| project.overlap_of(n))
            .unwrap_or(0.0);
        let render_dur = (clip.duration() - next_overlap).max(0.0);
        let expected = ((render_dur * fps as f64).round() as u64).max(1);
        // caminho rapido: sem processamento e saida yuv, o
        // decoder entrega yuv420p direto pro encoder
        let fast = pipe_fmt == "yuv420p"
            && clip_fast_path(project, clip_idx, timeline_start, render_dur);
        let in_bytes = if fast { yuv_bytes } else { frame_bytes };
        let in_fmt = if fast { "yuv420p" } else { "rgba" };

        // thread de decode adiantado deste clipe
        let (frame_tx, frame_rx) =
            std::sync::mpsc::sync_channel::<Result<Vec<u8>, String>>(16);
        let (back_tx, back_rx) = std::sync::mpsc::channel::<Vec<u8>>();
        let decoder_thread = {
            let clip = clip.clone();
            std::thread::spawn(move || {
                let mut decoder = match spawn_cycle(&clip, w, h, fps, true, in_fmt) {
                    Ok(d) => d,
                    Err(e) => {
                        let _ = frame_tx.send(Err(format!(
                            "não decodifiquei {}: {e}",
                            clip.name
                        )));
                        return;
                    }
                };
                let mut dec_out = decoder.stdout.take().unwrap();
                let mut last: Option<Vec<u8>> = None;
                let mut sent: u64 = 0;
                while sent < expected {
                    let mut buf = back_rx
                        .try_recv()
                        .unwrap_or_else(|_| vec![0u8; in_bytes]);
                    buf.resize(in_bytes, 0);
                    let mut restarts = 0;
                    loop {
                        match dec_out.read_exact(&mut buf) {
                            Ok(()) => break,
                            Err(_) => {
                                let repeats =
                                    clip.loop_active() || clip.kind == MediaKind::Gif;
                                if repeats && last.is_some() && restarts < 3 {
                                    restarts += 1;
                                    let _ = decoder.kill();
                                    let _ = decoder.wait();
                                    match spawn_cycle(&clip, w, h, fps, false, in_fmt) {
                                        Ok(mut d) => {
                                            dec_out = d.stdout.take().unwrap();
                                            decoder = d;
                                            continue;
                                        }
                                        Err(_) => {}
                                    }
                                }
                                match &last {
                                    Some(prev) => buf.copy_from_slice(prev),
                                    None => {
                                        let _ = frame_tx.send(Err(format!(
                                            "não consegui ler frames de {} (arquivo existe?)",
                                            clip.name
                                        )));
                                        let _ = decoder.kill();
                                        return;
                                    }
                                }
                                break;
                            }
                        }
                    }
                    // guarda copia so se pode precisar repetir
                    // (loop/gif); no caminho comum, zero copia
                    if clip.loop_active() || clip.kind == MediaKind::Gif {
                        match &mut last {
                            Some(l) => l.copy_from_slice(&buf),
                            None => last = Some(buf.clone()),
                        }
                    }
                    if frame_tx.send(Ok(buf)).is_err() {
                        let _ = decoder.kill();
                        return;
                    }
                    sent += 1;
                }
                let _ = decoder.kill();
                let _ = decoder.wait();
            })
        };

        let mut state = FxState::default();
        let stateful = clip.effects.iter().any(|e| e.enabled && e.kind.is_stateful());
        let batch_size = if stateful || fast { 1 } else { 4 };
        let mut k: u64 = 0;
        while k < expected {
            if cancel.load(Ordering::Relaxed) {
                failure = Some("exportação cancelada".into());
                break;
            }
            if writer_failed.load(Ordering::Relaxed) {
                failure = Some("encoder fechou no meio da exportação".into());
                break;
            }
            // devolve buffers reciclados pro decoder reusar
            while let Ok(b) = recycle_rx.try_recv() {
                pool.push(b);
            }
            while let Some(b) = pool.pop() {
                if back_tx.send(b).is_err() {
                    break;
                }
            }
            let n = batch_size.min((expected - k) as usize);
            let mut frames: Vec<Frame> = Vec::with_capacity(n);
            for _ in 0..n {
                match frame_rx.recv() {
                    Ok(Ok(buf)) => frames.push(Frame { w, h, data: buf }),
                    Ok(Err(e)) => {
                        failure = Some(e);
                        break;
                    }
                    Err(_) => {
                        failure = Some(format!(
                            "não consegui ler frames de {} (arquivo existe?)",
                            clip.name
                        ));
                        break;
                    }
                }
            }
            if failure.is_some() {
                break;
            }
            if fast {
                // yuv direto pro encoder, sem tocar no frame
                for frame in frames {
                    if write_tx.send(frame.data).is_err() {
                        failure = Some("encoder fechou no meio da exportação".into());
                        break;
                    }
                    done += 1;
                }
                if failure.is_some() {
                    break;
                }
                k += n as u64;
                let _ = tx.send(ExportMsg::Progress { done, total: total_frames });
                continue;
            }
            let bg_frames: Vec<Option<Frame>> = (0..frames.len())
                .map(|j| chroma_bgs.frame_for(clip, (k + j as u64) as f64 / fps as f64))
                .collect();
            if stateful {
                let local_t = k as f64 / fps as f64;
                process_clip_frame_bg(
                    &mut frames[0],
                    clip,
                    local_t,
                    timeline_start + local_t,
                    &mut state,
                    bg_frames[0].as_ref(),
                );
            } else {
                frames
                    .par_iter_mut()
                    .zip(bg_frames.par_iter())
                    .enumerate()
                    .for_each(|(j, (frame, bg))| {
                        let local_t = (k + j as u64) as f64 / fps as f64;
                        let mut st = FxState::default();
                        process_clip_frame_bg(
                            frame,
                            clip,
                            local_t,
                            timeline_start + local_t,
                            &mut st,
                            bg.as_ref(),
                        );
                    });
            }
            for (j, frame) in frames.iter_mut().enumerate() {
                let local_t = (k + j as u64) as f64 / fps as f64;
                if let Some(progress) =
                    project.join_transition_progress(clip_idx, local_t)
                {
                    if let Some(stream) = &mut join_stream {
                        if let Some(prev_frame) =
                            stream.frame_at(local_t, timeline_start)
                        {
                            compose_join_transition(
                                frame,
                                &prev_frame,
                                clip.join_transition,
                                progress,
                            );
                        }
                    }
                }
                overlays.composite(project, frame, timeline_start + local_t);
            }
            for frame in frames {
                let buf = if pipe_fmt == "yuv420p" {
                    let mut out = pool.pop().unwrap_or_default();
                    rgba_to_yuv420(&frame, &mut out);
                    let _ = back_tx.send(frame.data);
                    out
                } else {
                    frame.data
                };
                if write_tx.send(buf).is_err() {
                    failure = Some("encoder fechou no meio da exportação".into());
                    break;
                }
                done += 1;
            }
            if failure.is_some() {
                break;
            }
            k += n as u64;
            let _ = tx.send(ExportMsg::Progress { done, total: total_frames });
        }
        drop(frame_rx);
        drop(back_tx);
        let _ = decoder_thread.join();
        if failure.is_some() {
            break 'clips;
        }
        timeline_start = project
            .clips
            .iter()
            .enumerate()
            .filter(|(_, c)| c.track == 0)
            .nth(base_pos + 1)
            .map(|(n, _)| project.clip_start(n))
            .unwrap_or(timeline_start + render_dur);
    }

    // sobreposição além do fim da base: frames pretos com a camada
    if failure.is_none() {
        let base_frames = (project.base_duration() * fps as f64).round() as u64;
        let mut k = base_frames;
        while k < total_frames {
            let t = k as f64 / fps as f64;
            let mut frame = Frame { w, h, data: vec![0u8; frame_bytes] };
            for i in (3..frame_bytes).step_by(4) {
                frame.data[i] = 255;
            }
            overlays.composite(project, &mut frame, t);
            let buf = if pipe_fmt == "yuv420p" {
                let mut out = Vec::new();
                rgba_to_yuv420(&frame, &mut out);
                out
            } else {
                frame.data
            };
            if write_tx.send(buf).is_err() {
                break;
            }
            done += 1;
            k += 1;
        }
    }
    drop(write_tx);
    let _ = writer.join();
    let status = encoder.wait().map_err(|e| e.to_string())?;
    let stderr = stderr_thread.join().unwrap_or_default();

    if let Some(msg) = failure {
        let _ = std::fs::remove_file(&opts.output);
        return Err(msg);
    }
    if !status.success() {
        let _ = std::fs::remove_file(&opts.output);
        let tail: String = stderr.lines().rev().take(4).collect::<Vec<_>>().join(" | ");
        return Err(format!("FFmpeg falhou na exportação: {tail}"));
    }
    Ok(opts.output.clone())
}

/// Streams da mídia de fundo do Chroma Key na exportação: um
/// decoder por clipe com fundo, avanço sequencial e loop quando
/// o fundo é mais curto que o clipe (reabre no começo). Sem
/// isso seria um FFmpeg novo por frame.
struct ChromaBgStream {
    child: std::process::Child,
    stdout: std::process::ChildStdout,
    /// tempo local do clipe do próximo frame a ler
    next_local: f64,
    last: Option<Frame>,
    signature: String,
}

struct ChromaBgStreams {
    streams: std::collections::HashMap<u64, ChromaBgStream>,
    w: u32,
    h: u32,
    fps: u32,
}

impl ChromaBgStreams {
    fn new(w: u32, h: u32, fps: u32) -> Self {
        Self { streams: std::collections::HashMap::new(), w, h, fps }
    }

    fn open(&self, bg: &Clip, local: f64) -> Option<ChromaBgStream> {
        let spec = DecodeSpec {
            clip: bg,
            source_start: bg.source_time_at(local),
            source_len: None,
            w: self.w,
            h: self.h,
            fps_src: self.fps as f64,
            frames: None,
            reverse: false,
        };
        let mut child = decode_command(&spec).spawn().ok()?;
        let stdout = child.stdout.take()?;
        Some(ChromaBgStream {
            child,
            stdout,
            next_local: local,
            last: None,
            signature: format!(
                "{}|{:?}|{:.3}",
                bg.path.display(),
                bg.kind,
                bg.source_duration
            ),
        })
    }

    /// Frame do fundo no tempo local do clipe (None = sem mídia
    /// de fundo ou arquivo ilegível; fica transparente).
    fn frame_for(&mut self, clip: &Clip, local: f64) -> Option<Frame> {
        let bg = clip.chroma_bg_clip()?;
        let signature = format!(
            "{}|{:?}|{:.3}",
            bg.path.display(),
            bg.kind,
            bg.source_duration
        );
        let stale = match self.streams.get(&clip.id) {
            Some(st) => st.signature != signature || local < st.next_local - 1.0,
            None => true,
        };
        if stale {
            if let Some(mut old) = self.streams.remove(&clip.id) {
                let _ = old.child.kill();
                let _ = old.child.wait();
            }
            let stream = self.open(&bg, local)?;
            self.streams.insert(clip.id, stream);
        }
        let frame_bytes = (self.w * self.h * 4) as usize;
        let stream = self.streams.get_mut(&clip.id)?;
        let mut restarts = 0;
        while stream.next_local <= local + 0.001 {
            let mut buf = vec![0u8; frame_bytes];
            match stream.stdout.read_exact(&mut buf) {
                Ok(()) => {
                    stream.last = Some(Frame { w: self.w, h: self.h, data: buf });
                    stream.next_local += 1.0 / self.fps as f64;
                }
                Err(_) => {
                    // fundo acabou antes do clipe: loop (reabre no
                    // começo); imagem/GIF já vêm em loop do decoder
                    let repeats =
                        matches!(bg.kind, MediaKind::Video | MediaKind::Gif);
                    if !repeats || restarts >= 3 {
                        break;
                    }
                    restarts += 1;
                    let _ = stream.child.kill();
                    let _ = stream.child.wait();
                    let spec = DecodeSpec {
                        clip: &bg,
                        source_start: 0.0,
                        source_len: None,
                        w: self.w,
                        h: self.h,
                        fps_src: self.fps as f64,
                        frames: None,
                        reverse: false,
                    };
                    match decode_command(&spec).spawn() {
                        Ok(mut child) => match child.stdout.take() {
                            Some(stdout) => {
                                stream.stdout = stdout;
                                stream.child = child;
                            }
                            None => break,
                        },
                        Err(_) => break,
                    }
                }
            }
        }
        stream.last.clone()
    }
}

impl Drop for ChromaBgStreams {
    fn drop(&mut self) {
        for (_, mut s) in self.streams.drain() {
            let _ = s.child.kill();
            let _ = s.child.wait();
        }
    }
}

/// Stream do fim do clipe anterior pra transição de junção:
/// decodifica sequencialmente o trecho final dele (a janela da
/// transição) e processa igual ao clipe original.
struct JoinStream {
    child: std::process::Child,
    stdout: std::process::ChildStdout,
    prev: Clip,
    state: FxState,
    /// tempo local do clipe anterior do próximo frame a ler
    next_local: f64,
    dur: f64,
    w: u32,
    h: u32,
    fps: u32,
    last: Option<Frame>,
    bgs: ChromaBgStreams,
}

impl JoinStream {
    fn open(prev: Clip, dur: f64, w: u32, h: u32, fps: u32) -> Option<Self> {
        let start_local = (prev.duration() - dur).max(0.0);
        let spec = DecodeSpec {
            clip: &prev,
            source_start: prev.source_time_at(start_local),
            source_len: Some(dur * prev.speed.max(0.05) + 0.5),
            w,
            h,
            fps_src: fps as f64 / prev.speed.max(0.05),
            frames: None,
            reverse: false,
        };
        let mut child = decode_command(&spec).spawn().ok()?;
        let stdout = child.stdout.take()?;
        Some(Self {
            child,
            stdout,
            prev,
            state: FxState::default(),
            next_local: start_local,
            dur,
            w,
            h,
            fps,
            last: None,
            bgs: ChromaBgStreams::new(w, h, fps),
        })
    }

    /// Frame processado do clipe anterior correspondente ao
    /// tempo local do clipe que entra (0 = começo da transição).
    fn frame_at(&mut self, local_t: f64, timeline_start: f64) -> Option<Frame> {
        let target = (self.prev.duration() - self.dur + local_t).max(0.0);
        let frame_bytes = (self.w * self.h * 4) as usize;
        while self.next_local <= target + 0.001 {
            let mut buf = vec![0u8; frame_bytes];
            match self.stdout.read_exact(&mut buf) {
                Ok(()) => {
                    self.last = Some(Frame { w: self.w, h: self.h, data: buf });
                    self.next_local += 1.0 / self.fps as f64;
                }
                // fim do trecho (loop/reverso na borda): segura o
                // último frame até a transição acabar
                Err(_) => break,
            }
        }
        let mut frame = self.last.clone()?;
        let prev_local = target.min(self.prev.duration());
        let bg = self.bgs.frame_for(&self.prev.clone(), prev_local);
        process_clip_frame_bg(
            &mut frame,
            &self.prev,
            prev_local,
            timeline_start - self.dur + local_t,
            &mut self.state,
            bg.as_ref(),
        );
        Some(frame)
    }
}

impl Drop for JoinStream {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Stream de decodificação de uma camada V2/V3 durante a exportação.
/// Antes era um FFmpeg novo por frame (6s levava minutos); agora o
/// decoder abre uma vez e entrega os frames em sequência.
struct OverlayStream {
    child: std::process::Child,
    stdout: std::process::ChildStdout,
    state: FxState,
    next_local: f64,
    last: Option<Frame>,
}

struct OverlayStreams {
    streams: std::collections::HashMap<u64, OverlayStream>,
    bgs: ChromaBgStreams,
    w: u32,
    h: u32,
    fps: u32,
}

impl OverlayStreams {
    fn new(w: u32, h: u32, fps: u32) -> Self {
        Self {
            streams: std::collections::HashMap::new(),
            bgs: ChromaBgStreams::new(w, h, fps),
            w,
            h,
            fps,
        }
    }

    fn composite(&mut self, project: &Project, frame: &mut Frame, t: f64) {
        for idx in project.overlays_at(t) {
            let clip = &project.clips[idx];
            let local = t - clip.start_time;
            if !self.streams.contains_key(&clip.id) {
                let seg = clip
                    .loop_segment_len()
                    .filter(|_| clip.loop_active() || clip.kind == MediaKind::Gif);
                let (source_start, source_len) = match seg {
                    Some(seg) if clip.loop_phase > 0.001 => {
                        (clip.source_time_at(0.0), seg - clip.loop_phase.rem_euclid(seg))
                    }
                    Some(seg) => (clip.in_sec, seg),
                    None => (clip.in_sec, clip.out_sec - clip.in_sec),
                };
                let spec = DecodeSpec {
                    clip,
                    source_start,
                    source_len: Some(source_len),
                    w: self.w,
                    h: self.h,
                    fps_src: self.fps as f64 / clip.speed.max(0.05),
                    frames: None,
                    reverse: clip.reverse && !matches!(clip.kind, MediaKind::Image | MediaKind::Text),
                };
                if let Ok(mut child) = decode_command(&spec).spawn() {
                    if let Some(stdout) = child.stdout.take() {
                        self.streams.insert(
                            clip.id,
                            OverlayStream {
                                child,
                                stdout,
                                state: FxState::default(),
                                next_local: 0.0,
                                last: None,
                            },
                        );
                    }
                }
            }
            let Some(stream) = self.streams.get_mut(&clip.id) else { continue };
            // avança o stream até o tempo pedido (sem abrir FFmpeg novo)
            let frame_bytes = (self.w * self.h * 4) as usize;
            let mut restarts = 0;
            while stream.next_local <= local + 0.001 {
                let mut buf = vec![0u8; frame_bytes];
                match stream.stdout.read_exact(&mut buf) {
                    Ok(()) => {
                        stream.last = Some(Frame { w: self.w, h: self.h, data: buf });
                        stream.next_local += 1.0 / self.fps as f64;
                    }
                    Err(_) => {
                        // fim do trecho com loop: reabre no in e repete
                        let repeats = clip.loop_active() || clip.kind == MediaKind::Gif;
                        if !repeats
                            || stream.last.is_none()
                            || restarts >= 3
                            || stream.next_local >= clip.duration() - 0.001
                        {
                            break;
                        }
                        restarts += 1;
                        let _ = stream.child.kill();
                        let _ = stream.child.wait();
                        let seg = clip.loop_segment_len().unwrap_or(clip.out_sec - clip.in_sec);
                        let spec = DecodeSpec {
                            clip,
                            source_start: clip.in_sec,
                            source_len: Some(seg),
                            w: self.w,
                            h: self.h,
                            fps_src: self.fps as f64 / clip.speed.max(0.05),
                            frames: None,
                            reverse: clip.reverse && !matches!(clip.kind, MediaKind::Image | MediaKind::Text),
                        };
                        match decode_command(&spec).spawn() {
                            Ok(mut child) => {
                                if let Some(stdout) = child.stdout.take() {
                                    stream.stdout = stdout;
                                    stream.child = child;
                                } else {
                                    break;
                                }
                            }
                            Err(_) => break,
                        }
                    }
                }
            }
            if let Some(last) = &stream.last {
                let mut over = last.clone();
                let bg = self.bgs.frame_for(clip, local);
                process_clip_frame_bg(&mut over, clip, local, t, &mut stream.state, bg.as_ref());
                blend_frames(frame, &over, clip.blend, clip.opacity, (t * 24.0) as i64);
            }
        }
    }
}

impl Drop for OverlayStreams {
    fn drop(&mut self) {
        for (_, mut s) in self.streams.drain() {
            let _ = s.child.kill();
            let _ = s.child.wait();
        }
    }
}

fn export_mp3(project: &Project, opts: &ExportOpts, tx: &Sender<ExportMsg>) -> Result<PathBuf, String> {
    let mut cmd = Command::new(tool_path("ffmpeg"));
    cmd.args(["-y", "-v", "error"]);
    for clip in &project.clips {
        add_clip_input(&mut cmd, clip);
    }
    cmd.args(["-filter_complex", &audio_filter(project, 0)])
        .args(["-map", "[aout]", "-c:a", "libmp3lame", "-b:a", "192k"])
        .arg(&opts.output)
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    hide_console(&mut cmd);
    let out = cmd.output().map_err(|e| format!("ffmpeg não rodou: {e}"))?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&opts.output);
        return Err(format!(
            "FFmpeg falhou no MP3: {}",
            String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("")
        ));
    }
    let _ = tx.send(ExportMsg::Progress { done: 1, total: 1 });
    Ok(opts.output.clone())
}

#[cfg(test)]
mod tests {
    use super::{audio_filter, rgba_to_yuv420, Frame, export_dimensions, potato_size, quality_profile, quality_size, resolution_size, same_track_overlap_fades};
    use crate::model::{Clip, MediaKind, Project};
    use std::path::PathBuf;

#[test]
    fn rgba_para_yuv420_cores_conhecidas() {
        // vermelho puro BT.601 limited: Y=82 U=90 V=240
        let mut f = Frame::new(4, 4);
        for px in f.data.chunks_exact_mut(4) { px.copy_from_slice(&[255, 0, 0, 255]); }
        let mut out = Vec::new();
        rgba_to_yuv420(&f, &mut out);
        assert_eq!(out.len(), 4 * 4 * 3 / 2);
        assert!((out[0] as i32 - 82).abs() <= 1, "Y={}", out[0]);
        assert!((out[16] as i32 - 90).abs() <= 1, "U={}", out[16]);
        assert!((out[20] as i32 - 240).abs() <= 1, "V={}", out[20]);
        // preto: Y=16, U=V=128
        let f = Frame::new(4, 4);
        rgba_to_yuv420(&f, &mut out);
        assert_eq!((out[0], out[16], out[20]), (16, 128, 128));
    }

    #[test]
    fn tamanho_2007_mantem_proporcao_e_cabe_na_caixa() {
        assert_eq!(potato_size(1920, 1080), (426, 240)); // 16:9
        assert_eq!(potato_size(1280, 720), (426, 240));
        assert_eq!(potato_size(1080, 1920), (180, 320)); // 9:16
        assert_eq!(potato_size(1080, 1080), (320, 320)); // quadrado
        assert_eq!(potato_size(1080, 1350), (256, 320)); // 4:5
        // já pequeno não cresce, e dimensão sai par
        assert_eq!(potato_size(320, 240), (320, 240));
        let (w, h) = potato_size(641, 479);
        assert!(w % 2 == 0 && h % 2 == 0 && w <= 426 && h <= 320);
    }

    #[test]
    fn perfis_das_qualidades_novas() {
        // Cinema: CRF baixo, áudio 256k, sem forçar tamanho
        // (quem manda é a resolução escolhida)
        let c = quality_profile(4);
        assert!(c.crf == 14 && c.audio_kbps == 256 && c.fit_box.is_none());
        // YouTube (legado CLI): teto de bitrate da plataforma
        let y = quality_profile(5);
        assert!(y.bitrate_kbps == Some(12000) && y.audio_kbps == 192);
        // Reels/TikTok: vertical cabe em 1080x1920, 30 fps
        assert_eq!(quality_size(1080, 1920, 6), (1080, 1920));
        assert_eq!(quality_profile(6).fps_cap, Some(30));
        // WhatsApp: pequeno nos dois sentidos
        assert_eq!(quality_size(1920, 1080, 7), (854, 480));
        assert_eq!(quality_size(1080, 1920, 7), (480, 854));
        assert_eq!(quality_profile(7).bitrate_kbps, Some(1000));
        // Super Low Res: degrada sem mexer no tamanho, áudio cheio
        assert_eq!(quality_size(1920, 1080, 8), (1920, 1080));
        assert_eq!(quality_profile(8).audio_kbps, 160);
        assert_eq!(quality_profile(8).bitrate_kbps, Some(40));
        assert_eq!(quality_profile(8).fps_cap, Some(12));
        // antigas intactas
        assert_eq!(quality_size(1920, 1080, 3), (426, 240));
        assert_eq!(quality_size(1920, 1080, 1), (1920, 1080));
    }

    #[test]
    fn resolucoes_escalam_pelo_lado_menor_em_qualquer_formato() {
        // 16:9
        assert_eq!(resolution_size(1920, 1080, 0), (3840, 2160)); // 4K
        assert_eq!(resolution_size(1920, 1080, 1), (1920, 1080));
        assert_eq!(resolution_size(1920, 1080, 2), (1280, 720));
        assert_eq!(resolution_size(1920, 1080, 6), (256, 144)); // 144p
        assert_eq!(resolution_size(1920, 1080, 7), (56, 32)); // 32bits
        // 9:16: 1080p = 1080x1920, 32bits = 32 de largura
        assert_eq!(resolution_size(1080, 1920, 0), (2160, 3840));
        assert_eq!(resolution_size(1080, 1920, 1), (1080, 1920));
        assert_eq!(resolution_size(1080, 1920, 7), (32, 56));
        // quadrado e 4:5
        assert_eq!(resolution_size(1080, 1080, 3), (480, 480));
        assert_eq!(resolution_size(1080, 1350, 1), (1080, 1350));
        assert_eq!(resolution_size(1080, 1350, 7), (32, 40));
        // índice inválido cai no 32bits, não quebra
        assert_eq!(resolution_size(1920, 1080, 99), (56, 32));
        // personalizado manda sobre a resolução
        let mut p = Project::default();
        p.format = crate::model::CanvasFormat::Custom;
        p.custom_width = 1000;
        p.custom_height = 500;
        assert_eq!(export_dimensions(&p, 0, 1), (1000, 500));
        assert_eq!(export_dimensions(&p, 7, 1), (1000, 500));
    }

    #[test]
    fn overlap_audio_com_acrossfade_e_fades() {
        let mk = |id: u64| {
            Clip::new(
                id,
                PathBuf::from(format!("a{id}.mp4")),
                MediaKind::Video,
                10.0,
                1920,
                1080,
                true,
            )
        };
        let mut p = Project::default();
        p.clips = vec![mk(1), mk(2)];
        // sem overlap: concat seco, sem acrossfade
        let f = audio_filter(&p, 1);
        assert!(f.contains("concat=n=2"), "{f}");
        assert!(!f.contains("acrossfade"), "{f}");
        // com overlap de 2s: acrossfade de 2s entre os dois
        p.set_overlap_prev(1, 2.0);
        let f = audio_filter(&p, 1);
        assert!(f.contains("acrossfade=d=2.000:c1=tri:c2=tri"), "{f}");

        // mesma trilha sobreposta: fade out de quem sai, in de quem entra
        let mut a = mk(3);
        a.track = 3;
        a.start_time = 0.0;
        let mut b = mk(4);
        b.track = 3;
        b.start_time = 8.0;
        p.clips = vec![a, b];
        assert_eq!(same_track_overlap_fades(&p, 0), (0.0, 2.0));
        assert_eq!(same_track_overlap_fades(&p, 1), (2.0, 0.0));
        let f = audio_filter(&p, 1);
        assert!(f.contains("afade=t=out:st=8.000:d=2.000"), "{f}");
        assert!(f.contains("afade=t=in:st=0:d=2.000"), "{f}");
    }
}
