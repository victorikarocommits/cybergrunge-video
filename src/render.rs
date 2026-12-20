//! Exportação: decodifica cada clipe (vídeo/imagem/GIF/áudio-visual)
//! com FFmpeg, aplica os efeitos em Rust frame a frame e manda pro
//! encoder. Formatos: MP4, WebM, GIF animado e MP3 (só áudio).

use crate::effects::{process_clip_frame, Frame, FxState};
use crate::media::{atempo_chain, decode_command, hide_console, tool_path, DecodeSpec};
use crate::model::{MediaKind, Project};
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
    pub hd: bool,
    pub fps: u32,
    pub crf: u32,
}

pub enum ExportMsg {
    Progress { done: u64, total: u64 },
    Done(Result<PathBuf, String>),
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
fn audio_filter(project: &Project, first_input: usize) -> String {
    let mut filters: Vec<String> = Vec::new();
    let mut labels = String::new();
    for (i, clip) in project.clips.iter().enumerate() {
        let input = first_input + i;
        if clip.has_audio && clip.kind != MediaKind::Image && clip.kind != MediaKind::Gif {
            let mut chain = vec![
                format!("atrim=start={:.3}:end={:.3}", clip.in_sec, clip.out_sec),
                "asetpts=PTS-STARTPTS".to_string(),
            ];
            if clip.reverse {
                chain.push("areverse".to_string());
            }
            chain.extend(atempo_chain(clip.speed));
            chain.push(format!("volume={:.2}", clip.volume));
            chain.push("aresample=48000".to_string());
            filters.push(format!("[{input}:a]{}[a{i}]", chain.join(",")));
        } else {
            filters.push(format!(
                "anullsrc=cl=stereo:r=48000,atrim=0:{:.3}[a{i}]",
                clip.duration()
            ));
        }
        labels.push_str(&format!("[a{i}]"));
    }
    filters.push(format!("{labels}concat=n={}:v=0:a=1[aout]", project.clips.len()));
    filters.join(";")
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
    let (w, h) = project.format.export_size(opts.hd && opts.format != ExportFormat::Gif);
    let fps = if opts.format == ExportFormat::Gif { 24 } else { opts.fps.max(1) };
    let total_frames: u64 = project
        .clips
        .iter()
        .map(|c| (c.duration() * fps as f64).round() as u64)
        .sum();

    // ---- encoder
    let mut cmd = Command::new(tool_path("ffmpeg"));
    cmd.args([
        "-y", "-v", "error",
        "-f", "rawvideo", "-pix_fmt", "rgba",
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
                cmd.arg("-i").arg(&clip.path);
            }
            cmd.args(["-filter_complex", &audio_filter(project, 1)])
                .args(["-map", "0:v", "-map", "[aout]"]);
            if opts.format == ExportFormat::Mp4 {
                cmd.args([
                    "-c:v", "libx264", "-preset", "fast",
                    "-crf", &opts.crf.to_string(),
                    "-pix_fmt", "yuv420p",
                    "-c:a", "aac", "-b:a", "160k",
                    "-movflags", "+faststart",
                ]);
            } else {
                cmd.args([
                    "-c:v", "libvpx-vp9", "-b:v", "0",
                    "-crf", &(opts.crf + 8).to_string(),
                    "-cpu-used", "4", "-row-mt", "1",
                    "-pix_fmt", "yuv420p",
                    "-c:a", "libopus", "-b:a", "128k",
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

    // ---- frames clipe a clipe
    let frame_bytes = (w * h * 4) as usize;
    let mut done: u64 = 0;
    let mut timeline_start = 0.0f64;
    let mut failure: Option<String> = None;

    'clips: for clip in &project.clips {
        let expected = ((clip.duration() * fps as f64).round() as u64).max(1);
        let spec = DecodeSpec {
            clip,
            source_start: clip.in_sec,
            source_len: Some(clip.out_sec - clip.in_sec),
            w,
            h,
            fps_src: fps as f64 / clip.speed.max(0.05),
            frames: None,
            reverse: clip.reverse && clip.kind != MediaKind::Image,
        };
        let mut decoder = match decode_command(&spec).spawn() {
            Ok(d) => d,
            Err(e) => {
                failure = Some(format!("não decodifiquei {}: {e}", clip.name));
                break;
            }
        };
        let mut dec_out = decoder.stdout.take().unwrap();
        let mut last: Option<Vec<u8>> = None;
        let mut state = FxState::default();
        for k in 0..expected {
            if cancel.load(Ordering::Relaxed) {
                let _ = decoder.kill();
                failure = Some("exportação cancelada".into());
                break 'clips;
            }
            let mut buf = vec![0u8; frame_bytes];
            match dec_out.read_exact(&mut buf) {
                Ok(()) => last = Some(buf.clone()),
                Err(_) => match &last {
                    Some(prev) => buf = prev.clone(),
                    None => {
                        failure = Some(format!(
                            "não consegui ler frames de {} (arquivo existe?)",
                            clip.name
                        ));
                        break 'clips;
                    }
                },
            }
            let local_t = k as f64 / fps as f64;
            let mut frame = Frame { w, h, data: buf };
            process_clip_frame(&mut frame, clip, local_t, timeline_start + local_t, &mut state);
            if enc_stdin.write_all(&frame.data).is_err() {
                failure = Some("encoder fechou no meio da exportação".into());
                let _ = decoder.kill();
                break 'clips;
            }
            done += 1;
            if done % 5 == 0 || done == total_frames {
                let _ = tx.send(ExportMsg::Progress { done, total: total_frames });
            }
        }
        let _ = decoder.kill();
        let _ = decoder.wait();
        timeline_start += clip.duration();
    }

    drop(enc_stdin);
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

fn export_mp3(project: &Project, opts: &ExportOpts, tx: &Sender<ExportMsg>) -> Result<PathBuf, String> {
    let mut cmd = Command::new(tool_path("ffmpeg"));
    cmd.args(["-y", "-v", "error"]);
    for clip in &project.clips {
        cmd.arg("-i").arg(&clip.path);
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
