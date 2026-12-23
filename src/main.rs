//! cybergrunge video — editor de vídeo simplificado estilo CapCut/Clipchamp,
//! cheio de efeito de distorção. Rust + egui, FFmpeg por baixo.

// Sem janela de terminal no Windows (release): o app é só a janela
// dele, igual ao cybergrunge.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod appdata;
mod elevation;
mod effects;
mod export_done_sound;
mod icon_top;
mod icons;
mod font;
mod media;
mod model;
mod notify;
mod render;
mod update;

use effects::Frame;
use icons::{draw_lucide, LIcon};
use media::{AudioPreview, Cd3dOpts, Cover3dOpts, CoverMsg, DiscOpts, Preview, PreviewCmd, SetupMsg};
use model::{
    fmt_time, presets, AudioVisual, BlendMode, CanvasFormat, Clip, EffectInstance, EffectKind,
    BratMode, ChromaBgMode, FitMode, MediaKind, Project, TextAnim, TextPos, TextPreset, Transition, UserPreset, AUDIO_EXTS, IMAGE_EXTS, VIDEO_EXTS,
};
use render::{ExportFormat, ExportMsg, ExportOpts};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

// Paleta do manual de identidade (Purple Cybergrunge): 80%
// minimalismo, 20% cybergrunge — preto violeta de base, roxo
// elétrico só em seleção/ação principal/indicador ativo.
/// Cor de destaque (configurações): padrão roxo elétrico #A855F7.
static ACCENT_RGB: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0xA855F7);
/// Cada atualização tem número e nome (estilo Hydra Launcher):
/// "Eyesync: 0.36.0". Atualizar nome e lista a cada versão nova.
const RELEASE_NAME: &str = "Cozygrade";
/// Notas da versão por categoria, estilo Counter-Strike:
/// "[ CATEGORIA ]" + itens no passado. Atualizar a cada versão.
const RELEASE_NOTES: &[(&str, &[&str])] = &[
    (
        "GERAR",
        &["Disco na capa com brilho realista e capa 3D"],
    ),
    (
        "TIMELINE",
        &["Adicionadas trilhas até V5 e A5"],
    ),
];
/// Notas da atualização GRANDE da linha atual (Cozygrade 0.40),
/// guardadas separadas das notas do fix (RELEASE_NOTES): nas
/// Configurações > Geral dá pra rever o que a linha trouxe mesmo
/// depois de vários fixes. Trocar junto do RELEASE_NAME.
const LINE_RELEASE_NOTES: &[(&str, &[&str])] = &[
    (
        "EFEITOS",
        &["Copy Color Grading: escolhe qualquer imagem de referência (print de filme, foto, capa) e o vídeo ganha aquela paleta de cores"],
    ),
    (
        "TIMELINE",
        &[
            "Edição Dinâmica: analisa o áudio e corta pausas/silêncios de mais de 3 segundos, vídeo e áudio juntos",
            "Painel esquerdo sem o botão EFEITOS: efeitos moram no painel direito",
        ],
    ),
    (
        "TEMAS",
        &["5 temas Cozygrade: lareira, pinheiro suave, creme de Natal, dourado família e noite aconchegante"],
    ),
];

/// Preferências da interface que sobrevivem entre aberturas:
/// tema, cor de destaque, zoom e painel direito recolhido,
/// em .cgv-prefs.json na pasta de dados (ao lado do exe se
/// gravável, senão %LOCALAPPDATA%\cybergrunge-video).
#[derive(serde::Serialize, serde::Deserialize)]
struct Prefs {
    #[serde(default)]
    theme: u8,
    #[serde(default = "default_accent_rgb")]
    accent_rgb: u32,
    #[serde(default = "default_ui_zoom")]
    zoom: f32,
    /// Painel direito (inspector/efeitos/áudio) recolhido.
    /// Ausente em prefs antigas = expandido, como sempre foi.
    #[serde(default)]
    right_collapsed: bool,
    /// Painel esquerdo (mídia/presets/gerar/etc.) recolhido.
    /// Ausente em prefs antigas = expandido, como sempre foi.
    #[serde(default)]
    left_collapsed: bool,
    /// Modo de arrastar clipe: false = Encaixar (encosta no
    /// vizinho, sem sobrepor), true = Overlapar (sobrepõe com
    /// crossfade em X). Ausente em prefs antigas = Encaixar.
    #[serde(default)]
    overlap_mode: bool,
    /// Som ao terminar de exportar. Ausente em prefs antigas =
    /// ligado, que é o padrão pedido.
    #[serde(default = "default_export_sound")]
    export_sound: bool,
    /// Animações da interface: interruptor mestre. Ausente em
    /// prefs antigas = ligado.
    #[serde(default = "default_animations")]
    animations: bool,
    /// Toggles por tipo (Configurações > Animações): abrir janela,
    /// clique, barra lateral e transições de painel/abas.
    /// Ausentes em prefs antigas = ligados.
    #[serde(default = "default_animations")]
    anim_window: bool,
    #[serde(default = "default_animations")]
    anim_click: bool,
    #[serde(default = "default_animations")]
    anim_sidebar: bool,
    #[serde(default = "default_animations")]
    anim_tabs: bool,
    /// Qualidade de exportação: 0 alta, 1 normal, 2 leve,
    /// 3 = 2007, 4 cinema, 5 YouTube, 6 Reels/TikTok,
    /// 7 WhatsApp, 8 = 144p. Ausente em prefs antigas = normal.
    #[serde(default = "default_export_quality")]
    export_quality: usize,
    /// Resolução de exportação: índice em
    /// render::RESOLUTION_NAMES. Ausente em prefs antigas =
    /// 1080p (o HD de antes).
    #[serde(default = "default_export_resolution")]
    export_resolution: usize,
    /// Abrir direto no autosave recuperado ao iniciar, sem a
    /// janela Restaurar/Descartar. Padrão LIGADO (Cozygrade
    /// 0.40): prefs novas/sem o campo abrem direto no autosave;
    /// quem desligou nas Configurações continua desligado
    /// (o false fica gravado no arquivo).
    #[serde(default = "default_autosave_auto_open")]
    autosave_auto_open: bool,
    /// Notificações nativas do Windows (toast estilo Hydra):
    /// atualização disponível/instalada e exportação.
    /// Ausente em prefs antigas = ligado.
    #[serde(default = "default_notifications")]
    notifications: bool,
    /// Microfone escolhido pra gravar ("" = padrão do sistema).
    #[serde(default)]
    mic_device: String,
    /// Saída de áudio escolhida ("" = padrão do sistema).
    #[serde(default)]
    audio_output: String,
    /// Grade de BPM estilo playlist do FL Studio.
    #[serde(default = "default_grid_bpm")]
    grid_bpm: f64,
    #[serde(default)]
    grid_on: bool,
    /// Subdivisão: 0 compasso, 1 beat, 2 meio beat, 3 quarto.
    #[serde(default = "default_grid_div")]
    grid_div: u8,
    /// Atalhos trocados pelo usuário (Configurações > Atalhos).
    /// Ausente em prefs antigas = padrão FL Studio.
    #[serde(default)]
    keybinds: Vec<(String, KeyBind)>,
}

/// Mídias dentro de uma pasta solta na janela (recursivo até a
/// profundidade dada, ordenado pelo nome pra ordem previsível).
/// Só extensão conhecida entra da pasta — arquivo solto direto
/// continua valendo por conteúdo, qualquer extensão.
fn collect_media_files(dir: &Path, depth: u8) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    let mut entries: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            if depth > 0 {
                out.extend(collect_media_files(&path, depth - 1));
            }
        } else {
            let ext = media::normalized_ext(&path);
            if ext == "gif"
                || VIDEO_EXTS.contains(&ext.as_str())
                || IMAGE_EXTS.contains(&ext.as_str())
                || AUDIO_EXTS.contains(&ext.as_str())
            {
                out.push(path);
            }
        }
    }
    out
}

/// Nome seguro pra arquivo que chegou sem caminho (bytes do
/// arrastar do navegador): só o nome, sem pasta nem caractere
/// que o Windows recusa.
fn sanitize_import_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("arquivo");
    let clean: String = base
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') || (c as u32) < 32 {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim().trim_end_matches('.').to_string();
    if clean.is_empty() {
        "arquivo".into()
    } else {
        clean
    }
}

fn default_grid_bpm() -> f64 { 120.0 }
fn default_grid_div() -> u8 { 1 }
/// Passo da grade em segundos: beat = 60/BPM.
fn grid_step(bpm: f64, div: u8) -> f64 {
    let beat = 60.0 / bpm.clamp(20.0, 400.0);
    beat * [4.0, 1.0, 0.5, 0.25][(div.min(3)) as usize]
}
/// Tempo grudado no ponto mais perto da grade de BPM.
fn snap_to_grid(t: f64, bpm: f64, div: u8) -> f64 {
    let step = grid_step(bpm, div);
    (t / step).round() * step
}
static GRID_BPM_BITS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(120.0f64.to_bits());
static GRID_ON: AtomicBool = AtomicBool::new(false);
static GRID_DIV: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(1);
/// Espelho do `right_collapsed` do App, no mesmo padrão do tema e
/// do destaque: é daqui que o `save_prefs` lê, então qualquer
/// caminho que já salva prefs preserva o estado do painel.
static RIGHT_COLLAPSED: AtomicBool = AtomicBool::new(false);
/// Espelho do `left_collapsed`, mesmo padrão do direito.
static LEFT_COLLAPSED: AtomicBool = AtomicBool::new(false);
/// Largura do rail de ícones: SEMPRE visível, recolhido ou não.
const RAIL_WIDTH: f32 = 84.0;
/// Faixa do painel esquerdo recolhido: larga o bastante pro botão
/// de reabrir caber inteiro (antes 36 com margem 10 cortava o botão).
const LEFT_COLLAPSED_WIDTH: f32 = 52.0;
/// Mínimos bem menores que os antigos (180/260): o Victor quer
/// encolher os painéis de verdade; o conteúdo rola (ScrollArea
/// nos dois eixos) em vez de encavalar.
const LEFT_PANEL_MIN: f32 = 110.0;
const RIGHT_PANEL_MIN: f32 = 150.0;
fn left_panel_target_width(collapsed: bool, panel_w: f32) -> f32 {
    if collapsed { LEFT_COLLAPSED_WIDTH } else { panel_w.clamp(LEFT_PANEL_MIN, 520.0) }
}
fn right_panel_target_width(collapsed: bool, panel_w: f32) -> f32 {
    if collapsed { 36.0 } else { panel_w.clamp(RIGHT_PANEL_MIN, 600.0) }
}
/// Espelho do modo Overlapar das prefs.
static OVERLAP_MODE: AtomicBool = AtomicBool::new(false);
/// Overlap permitido pelo modo: Encaixar nunca aumenta o
/// overlap que já existia; Overlapar aceita o pedido inteiro.
fn overlap_allowed(overlap_mode: bool, orig: f64, wanted: f64) -> f64 {
    if overlap_mode { wanted } else { wanted.min(orig) }
}
/// Espelho do `export_sound` das prefs, mesmo padrão acima.
static EXPORT_SOUND: AtomicBool = AtomicBool::new(true);
fn default_export_sound() -> bool { true }
/// Espelho do `autosave_auto_open` das prefs, mesmo padrão acima.
static AUTOSAVE_AUTO_OPEN: AtomicBool = AtomicBool::new(true);
fn default_autosave_auto_open() -> bool { true }
/// Espelho do `notifications` das prefs, mesmo padrão acima.
static NOTIFICATIONS: AtomicBool = AtomicBool::new(true);
fn default_notifications() -> bool { true }
fn notifications_on() -> bool { NOTIFICATIONS.load(Ordering::Relaxed) }
/// De quanto em quanto tempo o app aberto confere se tem
/// versão nova (além da checagem ao abrir e da manual).
const UPDATE_CHECK_INTERVAL: Duration = Duration::from_secs(30 * 60);
fn update_check_due(elapsed: Duration) -> bool {
    elapsed >= UPDATE_CHECK_INTERVAL
}
/// Toast do Windows se o toggle estiver ligado (no-op fora dele).
fn toast(title: &str, body: &str) {
    if notifications_on() {
        notify::toast(title, body);
    }
}
/// Espelhos do microfone/saída escolhidos nas prefs.
static MIC_DEVICE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
fn mic_device() -> String {
    MIC_DEVICE.lock().map(|g| g.clone()).unwrap_or_default()
}
fn set_mic_device(name: &str) {
    if let Ok(mut g) = MIC_DEVICE.lock() {
        *g = name.to_string();
    }
    save_prefs(ui_zoom());
}
fn set_audio_output_pref(name: &str) {
    media::set_audio_output(name);
    save_prefs(ui_zoom());
}
/// O que fazer ao abrir com um autosave recuperado na mão.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AutosaveOpen {
    /// Sem autosave (ou projeto já tem clipes): não faz nada.
    Nothing,
    /// Toggle desligado: janela Restaurar/Descartar, como hoje.
    Ask,
    /// Toggle ligado: abre direto no autosave, sem perguntar.
    OpenDirect,
}
fn autosave_open_decision(auto_open: bool, has_offer: bool) -> AutosaveOpen {
    if !has_offer {
        AutosaveOpen::Nothing
    } else if auto_open {
        AutosaveOpen::OpenDirect
    } else {
        AutosaveOpen::Ask
    }
}
/// Espelho da qualidade de exportação das prefs, mesmo padrão.
static EXPORT_QUALITY: AtomicUsize = AtomicUsize::new(1);
fn default_export_quality() -> usize { 1 }
const EXPORT_QUALITY_MAX: usize = 8;
/// As 5 qualidades da janela (nome, índice interno, descrição).
/// Índices internos antigos continuam valendo nas prefs/CLI:
/// Cinema=4, Alta=0, Média=1 (normal), Baixa=2 (leve),
/// Super Low Res=8 (extrema, áudio cheio).
const EXPORT_QUALITY_OPTIONS: [(&str, usize, &str); 5] = [
    ("Cinema", 4, "qualidade máxima, áudio 256k (arquivo grande)"),
    ("Alta", 0, "CRF 18, áudio em qualidade cheia"),
    ("Média", 1, "equilíbrio tamanho/qualidade, áudio cheio"),
    ("Baixa", 2, "arquivo leve, áudio em qualidade cheia"),
    ("Super Low Res", 8, "degradação extrema, 12 fps — áudio em qualidade cheia"),
];
/// Qualidade salva em prefs de antes do redesenho cai na mais
/// perto das 5 novas: 2007->Super Low Res, YouTube/Reels->Alta,
/// WhatsApp->Baixa. Inválida vira Média.
fn migrate_export_quality(q: usize) -> usize {
    match q {
        0 | 1 | 2 | 4 | 8 => q,
        3 => 8,
        5 | 6 => 0,
        7 => 2,
        _ => 1,
    }
}
fn export_quality_desc(quality: usize) -> &'static str {
    EXPORT_QUALITY_OPTIONS
        .iter()
        .find(|(_, i, _)| *i == migrate_export_quality(quality))
        .map(|(_, _, d)| *d)
        .unwrap_or("")
}
fn export_crf(quality: usize) -> u32 {
    [18, 21, 26, 42, 14, 18, 20, 28, 46][quality.min(EXPORT_QUALITY_MAX)]
}
/// Troca a qualidade e persiste na hora (janela de exportação
/// e Configurações passam por aqui).
fn set_export_quality(quality: usize) {
    EXPORT_QUALITY.store(migrate_export_quality(quality), Ordering::Relaxed);
    save_prefs(ui_zoom());
}
/// Espelho da resolução de exportação das prefs, mesmo padrão.
static EXPORT_RESOLUTION: AtomicUsize = AtomicUsize::new(1);
fn default_export_resolution() -> usize { 1 }
fn set_export_resolution(resolution: usize) {
    EXPORT_RESOLUTION.store(resolution.min(7), Ordering::Relaxed);
    save_prefs(ui_zoom());
}
/// Fast Export: preset pronto de um clique — (rótulo, formato
/// forçado, resolução, qualidade interna, fps, sufixo do arquivo).
fn fast_export_preset(kind: &str) -> Option<(&'static str, Option<CanvasFormat>, usize, usize, u32, &'static str)> {
    match kind {
        // arquivo pequeno pra mandar no zap (perfil interno 7:
        // teto de 1 Mbps, áudio 96k), formato do projeto
        "whatsapp" => Some(("WhatsApp", None, 3, 7, 30, "whatsapp")),
        "x" => Some(("X", None, 2, 1, 30, "x")),
        "stories" => Some(("Stories", Some(CanvasFormat::Vertical), 1, 0, 30, "stories")),
        "tiktok" => Some(("TikTok", Some(CanvasFormat::Vertical), 1, 1, 30, "tiktok")),
        _ => None,
    }
}
static ANIMATIONS: AtomicBool = AtomicBool::new(true);
static ANIM_WINDOW: AtomicBool = AtomicBool::new(true);
static ANIM_CLICK: AtomicBool = AtomicBool::new(true);
static ANIM_SIDEBAR: AtomicBool = AtomicBool::new(true);
static ANIM_TABS: AtomicBool = AtomicBool::new(true);
fn default_animations() -> bool { true }
fn animations_on() -> bool { ANIMATIONS.load(Ordering::Relaxed) }
/// Um tipo de animação só roda com o mestre E o toggle dele ligados.
fn anim_effective(master: bool, specific: bool) -> bool { master && specific }
fn anim_window_on() -> bool {
    anim_effective(animations_on(), ANIM_WINDOW.load(Ordering::Relaxed))
}
fn anim_click_on() -> bool {
    anim_effective(animations_on(), ANIM_CLICK.load(Ordering::Relaxed))
}
fn anim_sidebar_on() -> bool {
    anim_effective(animations_on(), ANIM_SIDEBAR.load(Ordering::Relaxed))
}
fn anim_tabs_on() -> bool {
    anim_effective(animations_on(), ANIM_TABS.load(Ordering::Relaxed))
}
/// Suavização (ease-out cúbico) das animações de painel.
fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}
/// Ease-in-out cúbico: começa e termina macio (deslize de
/// painel, sem o tranco do começo nem a parada seca do fim).
fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}
/// Ease-out com leve overshoot (janela abrindo assenta com um
/// respiro, sem passar do ponto de forma caricata).
fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c = 1.2f32;
    1.0 + (c + 1.0) * (t - 1.0).powi(3) + c * (t - 1.0).powi(2)
}
/// Mistura duas cores (hover animado dos botões).
fn lerp_color(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    egui::Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}
/// Progresso animado de hover (0..1) com id estável; animações
/// desligadas = salto direto, como sempre foi.
fn hover_anim(ui: &egui::Ui, id: egui::Id, hovered: bool) -> f32 {
    if !animations_on() {
        return if hovered { 1.0 } else { 0.0 };
    }
    ease_out(ui.ctx().animate_bool_with_time(id, hovered, 0.16))
}
/// Largura deslizando entre `from` e `to` pelo progresso 0..1.
fn slide_width(from: f32, to: f32, progress: f32) -> f32 {
    from + (to - from) * ease_in_out(progress)
}
fn default_accent_rgb() -> u32 { 0xA855F7 }
fn default_ui_zoom() -> f32 { 1.0 }
impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: 0,
            accent_rgb: default_accent_rgb(),
            zoom: default_ui_zoom(),
            right_collapsed: false,
            left_collapsed: false,
            overlap_mode: false,
            export_sound: true,
            animations: true,
            anim_window: true,
            anim_click: true,
            anim_sidebar: true,
            anim_tabs: true,
            export_quality: 1,
            export_resolution: 1,
            autosave_auto_open: true,
            notifications: true,
            mic_device: String::new(),
            audio_output: String::new(),
            grid_bpm: default_grid_bpm(),
            grid_on: false,
            grid_div: default_grid_div(),
            keybinds: Vec::new(),
        }
    }
}
/// Lê as prefs e aplica tema/destaque nos atômicos; devolve o zoom.
/// Arquivo ausente ou corrompido = padrão, sem quebrar a abertura.
/// Espelho do zoom da interface: é a fonte única do valor atual.
/// Ler `ctx.zoom_factor()` pra decidir o próximo zoom era a causa
/// da instabilidade — ele só atualiza no fim do pass, então slider
/// e Ctrl+scroll liam o valor atrasado e brigavam com o aplicado.
static UI_ZOOM_BITS: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(1.0f32.to_bits());
fn clamp_ui_zoom(z: f32) -> f32 {
    if z.is_finite() { z.clamp(0.6, 1.8) } else { 1.0 }
}
fn ui_zoom() -> f32 {
    clamp_ui_zoom(f32::from_bits(UI_ZOOM_BITS.load(Ordering::Relaxed)))
}
/// Zoom depois de um delta multiplicativo (Ctrl+scroll/pinch do egui).
fn zoom_after(current: f32, delta_factor: f32) -> f32 {
    clamp_ui_zoom(current * delta_factor)
}

/// Navegação da timeline estilo FL Studio (playlist): o que a
/// roda do mouse faz conforme os modificadores segurados.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TlWheel {
    /// Roda sozinha: rola as trilhas (vertical).
    ScrollVertical,
    /// Shift+roda: rola o tempo (horizontal).
    ScrollHorizontal,
    /// Alt+roda ou Ctrl+roda: zoom no tempo, centrado no cursor.
    ZoomHorizontal,
    /// Ctrl+Alt+roda ou Ctrl+Shift+roda: zoom vertical (altura
    /// das trilhas), centrado no cursor.
    ZoomVertical,
}
fn tl_wheel_action(ctrl: bool, alt: bool, shift: bool) -> TlWheel {
    if ctrl && (alt || shift) {
        TlWheel::ZoomVertical
    } else if ctrl || alt {
        TlWheel::ZoomHorizontal
    } else if shift {
        TlWheel::ScrollHorizontal
    } else {
        TlWheel::ScrollVertical
    }
}
/// Zoom mínimo bem baixo: ajustar/Shift+4 enquadra a timeline
/// inteira mesmo em projeto de horas (0,05 px/s = 1h em 180px).
const TL_ZOOM_MIN: f32 = 0.05;
const TL_ZOOM_MAX: f32 = 240.0;
/// Zoom da timeline centrado no cursor: o tempo embaixo do mouse
/// fica no mesmo lugar da tela. `cursor_rel_x` é o x do mouse
/// relativo à esquerda da área visível da timeline; `pad` é a
/// coluna dos cabeçalhos de trilha. Devolve (zoom, offset_x).
fn tl_zoom_at_cursor(
    zoom: f32,
    factor: f32,
    offset_x: f32,
    cursor_rel_x: f32,
    pad: f32,
) -> (f32, f32) {
    let new_zoom = (zoom * factor).clamp(TL_ZOOM_MIN, TL_ZOOM_MAX);
    let t = (offset_x + cursor_rel_x - pad) / zoom.max(0.001);
    let new_offset = (pad + t * new_zoom - cursor_rel_x).max(0.0);
    (new_zoom, new_offset)
}
/// Offset depois de arrastar com o botão do meio (pan/mão):
/// arrastar pra esquerda anda o tempo pra direita, igual FL.
fn tl_pan_offset(start_offset: egui::Vec2, start_pos: egui::Pos2, pos: egui::Pos2) -> egui::Vec2 {
    (start_offset - (pos - start_pos)).max(egui::Vec2::ZERO)
}
/// Prende o offset da timeline no conteúdo (sem rolar pro vazio).
fn tl_clamp_offset(
    offset: egui::Vec2,
    content: egui::Vec2,
    viewport: egui::Vec2,
) -> egui::Vec2 {
    egui::vec2(
        offset.x.clamp(0.0, (content.x - viewport.x).max(0.0)),
        offset.y.clamp(0.0, (content.y - viewport.y).max(0.0)),
    )
}
/// Zoom por seleção (arrastar na régua / Ctrl+botão direito):
/// o trecho [t1, t2] passa a encher a área útil da timeline.
fn tl_zoom_selection(viewport_w: f32, pad: f32, t1: f64, t2: f64) -> (f32, f32) {
    let span = (t2 - t1).abs().max(0.01);
    let zoom = (((viewport_w - pad).max(40.0) as f64) / span) as f32;
    let zoom = zoom.clamp(TL_ZOOM_MIN, TL_ZOOM_MAX);
    (zoom, (t1.min(t2) as f32 * zoom).max(0.0))
}
/// Zoom que enquadra a timeline inteira na área útil
/// (ajustar / Shift+4), sem piso que corte projeto longo.
fn tl_fit_zoom(viewport_w: f32, pad: f32, total: f64) -> f32 {
    (((viewport_w - pad - 20.0).max(80.0)) / total.max(1.0) as f32)
        .clamp(TL_ZOOM_MIN, TL_ZOOM_MAX)
}
/// Escala a altura de todas as trilhas (zoom vertical FL),
/// cada uma presa em 16..=160. Devolve as alturas e a razão da
/// altura total (pra manter o ponto sob o cursor no lugar).
fn tl_scale_track_heights(heights: [f32; 10], factor: f32) -> ([f32; 10], f32) {
    let old_total: f32 = heights.iter().sum();
    let mut out = heights;
    for h in &mut out {
        *h = (*h * factor).clamp(16.0, 160.0);
    }
    let new_total: f32 = out.iter().sum();
    (out, if old_total > 0.0 { new_total / old_total } else { 1.0 })
}

/// Atalho remapeável (Configurações > Atalhos): modificadores +
/// nome da tecla (egui::Key::name). Persistido nas prefs.
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct KeyBind {
    #[serde(default)]
    ctrl: bool,
    #[serde(default)]
    shift: bool,
    #[serde(default)]
    alt: bool,
    key: String,
}
impl KeyBind {
    fn new(ctrl: bool, shift: bool, alt: bool, key: &str) -> Self {
        Self { ctrl, shift, alt, key: key.to_string() }
    }
    fn label(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        if self.ctrl { parts.push("Ctrl"); }
        if self.shift { parts.push("Shift"); }
        if self.alt { parts.push("Alt"); }
        let key = match self.key.as_str() {
            "Space" => "Espaço",
            "Escape" => "Esc",
            "PageUp" => "PgUp",
            "PageDown" => "PgDn",
            other => other,
        };
        parts.push(key);
        parts.join("+")
    }
    fn egui_key(&self) -> Option<egui::Key> {
        egui::Key::from_name(&self.key)
    }
}
/// Comandos remapeáveis e o padrão FL Studio de cada um:
/// (id, rótulo, ctrl, shift, alt, tecla).
const KEY_COMMANDS: &[(&str, &str, bool, bool, bool, &str)] = &[
    ("tool_draw", "Ferramenta Desenhar (Draw)", false, false, false, "P"),
    ("tool_paint", "Ferramenta Pintar (Paint)", false, false, false, "B"),
    ("tool_slice", "Ferramenta Cortar (Slice)", false, false, false, "C"),
    ("tool_delete", "Ferramenta Apagar (Delete)", false, false, false, "D"),
    ("tool_select", "Ferramenta Selecionar (Select)", false, false, false, "E"),
    ("tool_slip", "Ferramenta Slip", false, false, false, "S"),
    ("tool_mute", "Ferramenta Mutar (Mute)", false, false, false, "T"),
    ("tool_playback", "Ferramenta Playback", false, false, false, "Y"),
    ("tool_zoom", "Ferramenta Zoom", false, false, false, "Z"),
    ("play_stop", "Play / Stop", false, false, false, "Space"),
    ("play_pause", "Play / Pause", true, false, false, "Space"),
    ("home", "Ir pro início", false, false, false, "Home"),
    ("rewind", "Ré (J)", false, false, false, "J"),
    ("pause", "Pausa (K)", false, false, false, "K"),
    ("forward", "Play rápido (L)", false, false, false, "L"),
    ("undo", "Desfazer", true, false, false, "Z"),
    ("delete_clip", "Apagar clipe selecionado", false, false, false, "Delete"),
    ("duplicate_right", "Duplicar pra direita", true, false, false, "B"),
    ("duplicate", "Duplicar clipe", true, false, false, "D"),
    ("duplicate_linked", "Duplicar vinculado", true, true, false, "D"),
    ("select_all", "Selecionar tudo", true, false, false, "A"),
    ("group", "Agrupar selecionados", true, false, false, "G"),
    ("ungroup", "Desagrupar", true, true, false, "G"),
    ("paste", "Colar imagem/caminho", true, false, false, "V"),
    ("transform", "Transformar mídia", true, false, false, "T"),
    ("cut_playhead", "Cortar no playhead", false, true, false, "C"),
    ("cut_mouse", "Cortar no cursor do mouse", false, false, false, "Insert"),
    ("mute_selection", "Mutar seleção", false, false, true, "M"),
    ("snap_toggle", "Liga/desliga ímã (snap)", false, false, false, "Backspace"),
    ("left_panel", "Recolher/expandir barra esquerda", true, true, false, "B"),
    ("zoom_in", "Zoom da timeline +", false, false, false, "PageUp"),
    ("zoom_out", "Zoom da timeline −", false, false, false, "PageDown"),
    ("zoom_level1", "Zoom nível 1", false, true, false, "1"),
    ("zoom_level2", "Zoom nível 2", false, true, false, "2"),
    ("zoom_level3", "Zoom nível 3", false, true, false, "3"),
    ("zoom_fit", "Mostrar tudo (zoom total)", false, true, false, "4"),
    ("zoom_selection", "Zoom na seleção", false, true, false, "5"),
    ("center_playhead", "Centralizar no playhead", false, true, false, "0"),
    ("compare_hold", "Antes/depois (segurar)", false, false, false, "H"),
];
fn default_keybind(id: &str) -> Option<KeyBind> {
    KEY_COMMANDS
        .iter()
        .find(|(cid, ..)| *cid == id)
        .map(|(_, _, ctrl, shift, alt, key)| KeyBind::new(*ctrl, *shift, *alt, key))
}
/// Atalhos atuais (padrão FL + o que o usuário trocou), espelho
/// global no mesmo padrão do microfone: save_prefs lê daqui.
static KEYBINDS: std::sync::Mutex<Vec<(String, KeyBind)>> =
    std::sync::Mutex::new(Vec::new());
fn keybinds_snapshot() -> Vec<(String, KeyBind)> {
    KEYBINDS.lock().map(|g| g.clone()).unwrap_or_default()
}
fn set_keybinds(binds: Vec<(String, KeyBind)>) {
    if let Ok(mut g) = KEYBINDS.lock() {
        *g = binds;
    }
}
fn keybind_for(id: &str) -> Option<KeyBind> {
    keybinds_snapshot()
        .into_iter()
        .find(|(cid, _)| cid == id)
        .map(|(_, b)| b)
        .or_else(|| default_keybind(id))
}
/// Outro comando já usa esse atalho? Devolve o rótulo dele.
fn keybind_conflict(binds: &[(String, KeyBind)], id: &str, bind: &KeyBind) -> Option<&'static str> {
    for (cid, label, ..) in KEY_COMMANDS {
        if *cid == id {
            continue;
        }
        let current = binds
            .iter()
            .find(|(bid, _)| bid == cid)
            .map(|(_, b)| b.clone())
            .or_else(|| default_keybind(cid));
        if current.as_ref() == Some(bind) {
            return Some(label);
        }
    }
    None
}
fn load_prefs() -> f32 {
    let prefs: Prefs = appdata::read_data_file(".cgv-prefs.json")
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    THEME.store(prefs.theme.min((THEME_NAMES.len() - 1) as u8), Ordering::Relaxed);
    ACCENT_RGB.store(prefs.accent_rgb & 0xFF_FFFF, Ordering::Relaxed);
    RIGHT_COLLAPSED.store(prefs.right_collapsed, Ordering::Relaxed);
    // Resgate 0.39.02: ignora left_collapsed salvo — quem ficou preso
    // recolhido (botões "sumidos") abre expandido de novo.
    LEFT_COLLAPSED.store(false, Ordering::Relaxed);
    OVERLAP_MODE.store(prefs.overlap_mode, Ordering::Relaxed);
    EXPORT_SOUND.store(prefs.export_sound, Ordering::Relaxed);
    ANIMATIONS.store(prefs.animations, Ordering::Relaxed);
    ANIM_WINDOW.store(prefs.anim_window, Ordering::Relaxed);
    ANIM_CLICK.store(prefs.anim_click, Ordering::Relaxed);
    ANIM_SIDEBAR.store(prefs.anim_sidebar, Ordering::Relaxed);
    ANIM_TABS.store(prefs.anim_tabs, Ordering::Relaxed);
    EXPORT_QUALITY.store(migrate_export_quality(prefs.export_quality), Ordering::Relaxed);
    EXPORT_RESOLUTION.store(prefs.export_resolution.min(7), Ordering::Relaxed);
    AUTOSAVE_AUTO_OPEN.store(prefs.autosave_auto_open, Ordering::Relaxed);
    NOTIFICATIONS.store(prefs.notifications, Ordering::Relaxed);
    if let Ok(mut g) = MIC_DEVICE.lock() {
        *g = prefs.mic_device.clone();
    }
    media::set_audio_output(&prefs.audio_output);
    GRID_BPM_BITS.store(prefs.grid_bpm.clamp(20.0, 400.0).to_bits(), Ordering::Relaxed);
    GRID_ON.store(prefs.grid_on, Ordering::Relaxed);
    GRID_DIV.store(prefs.grid_div.min(3), Ordering::Relaxed);
    set_keybinds(prefs.keybinds.clone());
    let zoom = clamp_ui_zoom(prefs.zoom);
    UI_ZOOM_BITS.store(zoom.to_bits(), Ordering::Relaxed);
    // Atualização grande (linha nova, ex. Violetcut -> Interlude)
    // força o tema que combina com o nome da atualização.
    if apply_line_theme_if_new() {
        save_prefs(zoom);
    }
    zoom
}
fn save_prefs(zoom: f32) {
    let prefs = Prefs {
        theme: theme(),
        accent_rgb: ACCENT_RGB.load(Ordering::Relaxed),
        zoom: zoom.clamp(0.6, 1.8),
        right_collapsed: RIGHT_COLLAPSED.load(Ordering::Relaxed),
        left_collapsed: LEFT_COLLAPSED.load(Ordering::Relaxed),
        overlap_mode: OVERLAP_MODE.load(Ordering::Relaxed),
        export_sound: EXPORT_SOUND.load(Ordering::Relaxed),
        animations: ANIMATIONS.load(Ordering::Relaxed),
        anim_window: ANIM_WINDOW.load(Ordering::Relaxed),
        anim_click: ANIM_CLICK.load(Ordering::Relaxed),
        anim_sidebar: ANIM_SIDEBAR.load(Ordering::Relaxed),
        anim_tabs: ANIM_TABS.load(Ordering::Relaxed),
        export_quality: EXPORT_QUALITY.load(Ordering::Relaxed).min(EXPORT_QUALITY_MAX),
        export_resolution: EXPORT_RESOLUTION.load(Ordering::Relaxed).min(7),
        autosave_auto_open: AUTOSAVE_AUTO_OPEN.load(Ordering::Relaxed),
        notifications: NOTIFICATIONS.load(Ordering::Relaxed),
        mic_device: mic_device(),
        audio_output: media::audio_output(),
        grid_bpm: f64::from_bits(GRID_BPM_BITS.load(Ordering::Relaxed)),
        grid_on: GRID_ON.load(Ordering::Relaxed),
        grid_div: GRID_DIV.load(Ordering::Relaxed),
        keybinds: keybinds_snapshot(),
    };
    if let Ok(text) = serde_json::to_string_pretty(&prefs) {
        let _ = appdata::write_data_file(".cgv-prefs.json", &text);
    }
}
/// Zoom da interface + persistência (todo caminho de zoom passa aqui).
fn set_ui_zoom(ctx: &egui::Context, z: f32) {
    let z = clamp_ui_zoom(z);
    UI_ZOOM_BITS.store(z.to_bits(), Ordering::Relaxed);
    ctx.set_zoom_factor(z);
    save_prefs(z);
}

fn accent() -> egui::Color32 {
    let v = ACCENT_RGB.load(Ordering::Relaxed);
    egui::Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
/// Cor legível sobre o accent (que o usuário pode trocar):
/// branco em accent escuro, quase-preto em accent claro.
fn on_accent() -> egui::Color32 {
    on_accent_for(accent())
}
fn on_accent_for(c: egui::Color32) -> egui::Color32 {
    let lum = 0.2126 * c.r() as f32 + 0.7152 * c.g() as f32 + 0.0722 * c.b() as f32;
    if lum > 150.0 {
        egui::Color32::from_rgb(0x14, 0x10, 0x1C)
    } else {
        egui::Color32::WHITE
    }
}
// Temas (Configurações > Temas): 0 roxo escuro, 1 claro, 2 preto puro,
// 3 verde terminal, 4 azul noite, 5 roxo profundo, 6 roxo claro,
// 7 Afterimage, 8 Dissolve, 9 Ghostframe, 10 Interlude,
// 11 Static Bloom — os cinco novos, cada um com identidade
// própria (nada de repetir a paleta roxa). Índices antigos não
// mudam pra preferência
// salva continuar valendo.
const THEME_NAMES: [&str; 22] = [
    // renomeados na 0.39.01 referenciando a era de cada um
    // (Eyesync 0.36, Violetcut 0.37, Interlude 0.38); índices
    // iguais aos de sempre, então tema salvo nas prefs não muda
    "Violetcut Roxo",
    "Eyesync Claro",
    "Eyesync Preto",
    "Eyesync Terminal",
    "Eyesync Noite",
    "Violetcut Profundo",
    "Violetcut Claro",
    "Interlude Afterimage",
    "Interlude Dissolve",
    "Interlude Ghostframe",
    "Interlude Vinho",
    "Interlude Static Bloom",
    "Keylight",
    "Studio Blue",
    "Backstage",
    "Neon Set",
    "Softbox",
    // Cozygrade (0.40): quente/aconchegante, clima Natal/família
    "Cozygrade",
    "Cozygrade Pinheiro",
    "Cozygrade Creme",
    "Cozygrade Dourado",
    "Cozygrade Noite",
];
/// Accent que combina com cada tema (aplicado ao escolher o tema
/// em Configurações > Temas).
const THEME_ACCENTS: [u32; 22] = [
    0xA855F7, 0x7C3AED, 0xA855F7, 0x22C55E, 0x0284C7, 0xC084FC, 0x9333EA,
    0xEA580C, // Afterimage: laranja queimado
    0x0F766E, // Dissolve: teal/água
    0x5B7A99, // Ghostframe: cinza-azulado fantasma
    0xC9A227, // Interlude: dourado sobre vinho
    0x84CC16, // Static Bloom: verde-ácido
    0x15803D, // Keylight: verde chroma
    0x2563EB, // Studio Blue: azul de estúdio
    0xB45309, // Backstage: âmbar bastidor
    0xBE185D, // Neon Set: rosa neon
    0x0F766E, // Softbox: teal suave sobre claro
    0xB45309, // Cozygrade: âmbar de lareira
    0x2F7D4F, // Cozygrade Pinheiro: verde pinheiro suave
    0xB91C1C, // Cozygrade Creme: vermelho Natal sobre creme
    0xA16207, // Cozygrade Dourado: dourado família
    0x9A3412, // Cozygrade Noite: brasa sobre noite quente
];
static THEME: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
fn theme() -> u8 { THEME.load(Ordering::Relaxed) }
fn theme_index_for_name(name: &str) -> Option<u8> {
    let name = name.trim();
    // exato primeiro (Keylight), depois prefixo da era
    // ("Interlude" acha "Interlude Afterimage" se um dia voltar)
    THEME_NAMES
        .iter()
        .position(|n| n.eq_ignore_ascii_case(name))
        .or_else(|| {
            // entre os da era, o nome mais curto é o tema
            // principal dela (Interlude Vinho, não Afterimage)
            THEME_NAMES
                .iter()
                .enumerate()
                .filter(|(_, n)| {
                    n.len() > name.len()
                        && n[..name.len()].eq_ignore_ascii_case(name)
                        && n[name.len()..].starts_with(' ')
                })
                .min_by_key(|(_, n)| n.len())
                .map(|(i, _)| i)
        })
        .map(|i| i as u8)
}
/// Tema a forçar ao abrir numa linha nova de atualização: a linha
/// mudou (nome guardado difere do atual, ou — legado sem nome
/// guardado — o meio da versão subiu) e existe tema com o nome da
/// linha. Correção na mesma linha (0.38.01) não força nada, e
/// primeira instalação também não.
fn forced_theme_for_line(
    seen_line: Option<&str>,
    seen_version: Option<update::Version>,
    current_name: &str,
    current_version: update::Version,
) -> Option<u8> {
    let new_line = match seen_line.map(str::trim).filter(|l| !l.is_empty()) {
        Some(line) => !line.eq_ignore_ascii_case(current_name),
        None => seen_version.is_some_and(|v| {
            (v.0, v.1) != (current_version.0, current_version.1) && current_version > v
        }),
    };
    if new_line {
        theme_index_for_name(current_name)
    } else {
        None
    }
}
/// Lê a última linha vista (.cgv-last-line; legado: .cgv-last-version),
/// força o tema da linha nova se for o caso e guarda a linha atual.
/// Devolve true se o tema mudou (quem chama salva as prefs).
fn apply_line_theme_if_new() -> bool {
    let seen_line = appdata::read_data_file(".cgv-last-line");
    let seen_version = appdata::read_data_file(".cgv-last-version")
        .and_then(|t| update::parse_remote_version(&t));
    let forced = forced_theme_for_line(
        seen_line.as_deref(),
        seen_version,
        RELEASE_NAME,
        update::APP_VERSION,
    );
    let _ = appdata::write_data_file(".cgv-last-line", RELEASE_NAME);
    match forced {
        Some(idx) => {
            THEME.store(idx, Ordering::Relaxed);
            ACCENT_RGB.store(THEME_ACCENTS[idx as usize], Ordering::Relaxed);
            true
        }
        None => false,
    }
}
/// Tamanho de janela que sempre cabe na tela, com margem: nunca
/// passa da área útil, mesmo em tela pequena ou com zoom alto.
fn fit_window_size(screen: egui::Vec2, desired: egui::Vec2) -> egui::Vec2 {
    let avail = egui::vec2(
        (screen.x - 48.0).max(160.0),
        (screen.y - 48.0).max(160.0),
    );
    egui::vec2(desired.x.min(avail.x), desired.y.min(avail.y))
}
/// Temas de fundo claro (base Visuals::light): claro e roxo claro.
fn theme_is_light() -> bool { matches!(theme(), 1 | 6 | 9 | 16 | 19) }
fn rgb(v: u32) -> egui::Color32 {
    egui::Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
// (bg, panel, panel2, border, text, muted, accent_light, lavender)
fn palette() -> [u32; 8] {
    palette_for(theme())
}
fn palette_for(theme_idx: u8) -> [u32; 8] {
    match theme_idx {
        1 => [0xF4F2F8, 0xFFFFFF, 0xE9E4F2, 0xD8D0E6, 0x1B1626, 0x6B6478, 0x7C3AED, 0x4C1D95],
        2 => [0x000000, 0x0A0A0A, 0x161616, 0x262626, 0xF5F5F5, 0x9A9A9A, 0xC084FC, 0xE9D5FF],
        3 => [0x041007, 0x081A0E, 0x0E2A16, 0x1B4426, 0xD8FFE2, 0x7FB98E, 0x4AFF8C, 0xB6FFCB],
        4 => [0x050A14, 0x0A1424, 0x12203A, 0x1E3355, 0xE6F0FF, 0x8AA3C4, 0x22D3EE, 0xBDEFFF],
        // roxo profundo: violeta escuro e saturado, texto quase branco
        5 => [0x0D0218, 0x1B0B2E, 0x2A1450, 0x45237A, 0xF5EEFF, 0xC4AEE0, 0xD8B4FE, 0xEDE9FE],
        // roxo claro: fundo lavanda, texto roxo bem escuro (contraste alto)
        6 => [0xEFE7FB, 0xF8F4FF, 0xE4D7F7, 0xC9B3E8, 0x2A1245, 0x5F4A7A, 0x7C3AED, 0x5B21B6],
        // Afterimage: âmbar/laranja queimado sobre marrom escuro
        7 => [0x1A0E06, 0x2A180C, 0x3D2412, 0x5C3A1E, 0xFFE8D1, 0xD9A679, 0xFF8C42, 0xFFD9A0],
        // Dissolve: teal/água sobre azul-petróleo
        8 => [0x03181C, 0x06262E, 0x0B3842, 0x14505E, 0xE0FFFB, 0x8FD0D8, 0x2DD4BF, 0xA5F3FC],
        // Ghostframe: cinza-azulado pálido, quase monocromático
        9 => [0xE8ECEF, 0xF4F6F8, 0xDCE3E9, 0xB9C6D2, 0x232E38, 0x5A6B7A, 0x5B7A99, 0x33475E],
        // Interlude: vinho/bordô com dourado (tema da 0.38)
        10 => [0x1C0510, 0x2E0A1B, 0x421228, 0x631D3D, 0xFFF1E6, 0xD9A7B8, 0xE8B84B, 0xF5D78E],
        // Static Bloom: verde-ácido sobre oliva escuro
        11 => [0x111604, 0x1C2408, 0x2A360E, 0x42541A, 0xF4FFD6, 0xB5CC7A, 0xB6F09C, 0xE2FFB0],
        // Keylight: verde chroma sobre preto de estúdio
        12 => [0x02120A, 0x062117, 0x0B3323, 0x14532D, 0xE6FFF2, 0x8FD8B0, 0x00E676, 0xB9F6CA],
        // Studio Blue: azul profundo de set
        13 => [0x040B1E, 0x0A1A3A, 0x12295C, 0x1E40AF, 0xEAF2FF, 0x93B4E8, 0x60A5FA, 0xBFDBFE],
        // Backstage: marrom/âmbar de bastidor
        14 => [0x171006, 0x2A1D0D, 0x3E2C14, 0x5C421E, 0xFFF3E0, 0xD9B98A, 0xF59E0B, 0xFDE68A],
        // Neon Set: rosa/magenta neon sobre roxo-preto
        15 => [0x14031F, 0x24073A, 0x370C57, 0x581C87, 0xFFF0F9, 0xE8A9D0, 0xF472B6, 0xFBCFE8],
        // Softbox: claro difuso, texto escuro
        16 => [0xEEF2F0, 0xFFFFFF, 0xDDE8E4, 0xB9CCC5, 0x12211D, 0x4A625A, 0x0F766E, 0x134E4A],
        // Cozygrade: lareira — marrom quente, âmbar e creme
        17 => [0x1D1007, 0x2C1A0E, 0x3E2616, 0x5C3A22, 0xFFF3E2, 0xD8B28C, 0xF5A524, 0xFFE3B3],
        // Cozygrade Pinheiro: verde pinheiro suave, luz quente
        18 => [0x0C1A12, 0x142A1C, 0x1D3A28, 0x2E5740, 0xF2F7E8, 0xA9C6A4, 0xE8B84B, 0xF5D78E],
        // Cozygrade Creme: creme claro, vermelho Natal e pinheiro
        19 => [0xFAF3E7, 0xFFFDF8, 0xF3E6D2, 0xE0CDB2, 0x3A2418, 0x7A5C48, 0xB91C1C, 0x7A1F1F],
        // Cozygrade Dourado: dourado família sobre marrom dourado
        20 => [0x1A1406, 0x2A200C, 0x3B2E14, 0x5A471E, 0xFFF8E1, 0xDCC58A, 0xF2C94C, 0xFFE9A8],
        // Cozygrade Noite: noite quente de vinho e brasa
        21 => [0x180B10, 0x28131B, 0x3A1D28, 0x57303F, 0xFFF0E8, 0xD8AFA4, 0xFF8A5C, 0xFFD9C4],
        _ => [0x09090D, 0x15141B, 0x24212D, 0x2E2A38, 0xF2F0F5, 0xA7A1B2, 0xC084FC, 0xE9D5FF],
    }
}
fn bg() -> egui::Color32 { rgb(palette()[0]) }
fn panel() -> egui::Color32 { rgb(palette()[1]) }
fn panel2() -> egui::Color32 { rgb(palette()[2]) }
fn border() -> egui::Color32 { rgb(palette()[3]) }
fn text() -> egui::Color32 { rgb(palette()[4]) }
fn muted() -> egui::Color32 { rgb(palette()[5]) }
/// Rolagem aninhada: mouse sobre a lista interna rola SÓ ela.
/// O egui só consome o delta se a lista ainda pode rolar; no
/// limite (ou se o conteúdo cabe), o resto vazava pro painel pai
/// e a barra lateral toda rolava junto. Zerar aqui, logo depois
/// da lista interna e antes do pai processar a roda, prende a
/// rolagem onde o mouse está.
fn capture_nested_scroll(ui: &egui::Ui, rect: egui::Rect) {
    // inclui a barrinha de rolagem à direita da lista
    let rect = rect.expand2(egui::vec2(14.0, 0.0));
    if ui.rect_contains_pointer(rect) {
        ui.ctx().input_mut(|input| {
            input.smooth_scroll_delta = egui::Vec2::ZERO;
        });
    }
}
fn accent_light() -> egui::Color32 { rgb(palette()[6]) }
fn lavender() -> egui::Color32 { rgb(palette()[7]) }


/// Ícones do Victor (SVGs em user/files): moldura quadrada de
/// contorno fino + glifo dentro. Os originais tinham tamanhos
/// diferentes (transporte 168x168, janela 458x331); aqui tudo é
/// desenhado normalizado na mesma caixa, então o tamanho visual
/// é idêntico em todos.
#[derive(Clone, Copy, PartialEq)]
enum Icon {
    Play,
    Pause,
    BackStart,
    ToEnd,
    Minimize,
    Maximize,
    Restore,
    Close,
}

/// Desenha o glifo dentro de `rect` (caixa quadrada), na cor dada.
/// Coordenadas normalizadas 0..1 a partir dos SVGs do Victor.
fn draw_icon(painter: &egui::Painter, rect: egui::Rect, icon: Icon, color: egui::Color32) {
    let p = |x: f32, y: f32| {
        egui::pos2(
            rect.left() + x * rect.width(),
            rect.top() + y * rect.height(),
        )
    };
    let tri = |pts: [(f32, f32); 3], filled: bool| {
        let v: Vec<egui::Pos2> = pts.iter().map(|&(x, y)| p(x, y)).collect();
        if filled {
            painter.add(egui::Shape::convex_polygon(
                v,
                color,
                egui::Stroke::NONE,
            ));
        } else {
            painter.add(egui::Shape::closed_line(
                v,
                egui::Stroke::new(1.4_f32, color),
            ));
        }
    };
    match icon {
        Icon::Play => tri([(0.32, 0.24), (0.32, 0.76), (0.76, 0.50)], true),
        Icon::Pause => {
            for x in [0.26, 0.58] {
                painter.rect_filled(
                    egui::Rect::from_min_max(p(x, 0.24), p(x + 0.16, 0.76)),
                    0.0,
                    color,
                );
            }
        }
        // triângulo cheio + triângulo vazado (como no SVG dele)
        Icon::BackStart => {
            tri([(0.82, 0.24), (0.82, 0.76), (0.50, 0.50)], true);
            tri([(0.48, 0.24), (0.48, 0.76), (0.16, 0.50)], false);
        }
        Icon::ToEnd => {
            tri([(0.18, 0.24), (0.18, 0.76), (0.50, 0.50)], true);
            tri([(0.52, 0.24), (0.52, 0.76), (0.84, 0.50)], false);
        }
        // Group_6minimaze.svg do Victor: moldura larga de contorno
        // (458x331) + barra horizontal centralizada dentro
        Icon::Minimize => {
            painter.rect_stroke(
                egui::Rect::from_min_max(p(0.02, 0.14), p(0.98, 0.86)),
                0.0,
                egui::Stroke::new(1.2_f32, color),
                egui::StrokeKind::Inside,
            );
            painter.rect_filled(
                egui::Rect::from_min_max(p(0.22, 0.455), p(0.78, 0.545)),
                0.0,
                color,
            );
        }
        Icon::Maximize => {
            painter.rect_filled(
                egui::Rect::from_min_max(p(0.24, 0.24), p(0.76, 0.76)),
                0.0,
                color,
            );
        }
        Icon::Restore => {
            painter.rect_filled(
                egui::Rect::from_min_max(p(0.20, 0.36), p(0.64, 0.80)),
                0.0,
                color,
            );
            painter.rect_stroke(
                egui::Rect::from_min_max(p(0.36, 0.20), p(0.80, 0.64)),
                0.0,
                egui::Stroke::new(1.4_f32, color),
                egui::StrokeKind::Inside,
            );
        }
        Icon::Close => {
            let stroke = egui::Stroke::new(1.6_f32, color);
            painter.line_segment([p(0.26, 0.26), p(0.74, 0.74)], stroke);
            painter.line_segment([p(0.74, 0.26), p(0.26, 0.74)], stroke);
        }
    }
}

/// Botão quadrado com moldura + glifo (transporte), tamanho único.
fn icon_button(
    ui: &mut egui::Ui,
    size: f32,
    icon: Icon,
    tooltip: &str,
    active: bool,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
    let painter = ui.painter();
    let (frame_color, glyph_color) = if active {
        painter.rect_filled(rect, 0.0, accent());
        (on_accent(), on_accent())
    } else if resp.hovered() {
        painter.rect_filled(rect, 0.0, panel2());
        (accent_light(), accent_light())
    } else {
        (muted(), text())
    };
    painter.rect_stroke(
        rect.shrink(0.75),
        0.0,
        egui::Stroke::new(1.2_f32, frame_color),
        egui::StrokeKind::Inside,
    );
    draw_icon(painter, rect, icon, glyph_color);
    resp.on_hover_text(tooltip)
}

/// Botão de janela (barra Illustrator): glifo do mesmo tamanho
/// visual dos outros, sem moldura; fechar tem hover vermelho.
fn window_icon_button(ui: &mut egui::Ui, icon: Icon, tooltip: &str) -> egui::Response {
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(42.0, 30.0), egui::Sense::click());
    let painter = ui.painter();
    let glyph = egui::Rect::from_center_size(rect.center(), egui::vec2(18.0, 18.0));
    if resp.hovered() {
        if icon == Icon::Close {
            painter.rect_filled(rect, 0.0, egui::Color32::from_rgb(0xC4, 0x2B, 0x1C));
            draw_icon(painter, glyph, icon, egui::Color32::WHITE);
        } else {
            painter.rect_filled(rect, 0.0, panel2());
            draw_icon(painter, glyph, icon, accent_light());
        }
    } else {
        draw_icon(painter, glyph, icon, text());
    }
    resp.on_hover_text(tooltip)
}


/// Botão com ícone Lucide + texto curto (toolbar da timeline,
/// ferramentas, seletor Encaixar/Overlapar). Ativo = accent,
/// igual aos botões de texto de antes; tooltip fica com quem chama.
fn lucide_button(
    ui: &mut egui::Ui,
    icon: LIcon,
    label: &str,
    active: bool,
    enabled: bool,
) -> egui::Response {
    let font = egui::FontId::proportional(13.0);
    let text_w = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), text())
        .size()
        .x;
    let size = egui::vec2(10.0 + 16.0 + 6.0 + text_w + 10.0, 28.0);
    let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    // hover entra/sai suave (toggle mestre respeitado)
    let hov = hover_anim(
        ui,
        ui.id().with(("lucide-hover", label)),
        enabled && resp.hovered(),
    );
    let (fill, fg) = if !enabled {
        (panel2(), muted())
    } else if active {
        (accent(), on_accent())
    } else {
        (
            lerp_color(panel2(), border(), hov * 0.55),
            lerp_color(text(), accent_light(), hov),
        )
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, fill);
    painter.rect_stroke(
        rect.shrink(0.5),
        0.0,
        egui::Stroke::new(1.0_f32, if active && enabled { accent() } else { border() }),
        egui::StrokeKind::Inside,
    );
    let icon_size = if resp.is_pointer_button_down_on() { 14.5 } else { 16.0 };
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 18.0, rect.center().y),
        egui::vec2(icon_size, icon_size),
    );
    draw_lucide(painter, icon_rect, icon, fg);
    painter.text(
        egui::pos2(rect.left() + 32.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        font,
        fg,
    );
    resp
}

/// Botão SÓ ícone (toolbar da timeline: texto vira muita
/// informação) — nome e atalho vão no tooltip de quem chama.
fn lucide_icon_button(
    ui: &mut egui::Ui,
    icon: LIcon,
    active: bool,
    enabled: bool,
    id_label: &str,
) -> egui::Response {
    let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(34.0, 28.0), sense);
    let hov = hover_anim(
        ui,
        ui.id().with(("lucide-icon-hover", id_label)),
        enabled && resp.hovered(),
    );
    let (fill, fg) = if !enabled {
        (panel2(), muted())
    } else if active {
        (accent(), on_accent())
    } else {
        (
            lerp_color(panel2(), border(), hov * 0.55),
            lerp_color(text(), accent_light(), hov),
        )
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, fill);
    painter.rect_stroke(
        rect.shrink(0.5),
        0.0,
        egui::Stroke::new(1.0_f32, if active && enabled { accent() } else { border() }),
        egui::StrokeKind::Inside,
    );
    let icon_size = if resp.is_pointer_button_down_on() { 15.5 } else { 17.0 };
    draw_lucide(
        painter,
        egui::Rect::from_center_size(rect.center(), egui::vec2(icon_size, icon_size)),
        icon,
        fg,
    );
    resp
}

/// Só o ícone (16px, cor do tema) pra acompanhar checkbox/combo.
fn lucide_label(ui: &mut egui::Ui, icon: LIcon) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
    draw_lucide(ui.painter(), rect, icon, muted());
}

#[derive(Clone, Copy, PartialEq)]
enum DragKind {
    Playhead,
    // índice, x de origem, overlap original (arrastar sobre o
    // anterior cria crossfade estilo FL)
    Move(usize, f32, f64),
    // índice, x de origem, in/out originais, overlap original
    // (TrimR: overlap do próximo clipe da V1)
    TrimL(usize, f32, f64, f64, f64),
    TrimR(usize, f32, f64, f64, f64),
    // Ctrl+arrastar: retângulo de seleção a partir deste ponto
    RubberBand(egui::Pos2),
    // arrastar borda inferior da faixa: (faixa, y origem, altura origem)
    TrackResize(usize, f32, f32),
    // lâmina (S) arrastando: já cortou algum clipe neste arrasto?
    Blade(bool),
    // slip: desliza conteúdo (in/out juntos), clipe parado
    Slip(usize, f32, f64, f64),
    // desenhar: pintando cópias do selecionado
    Paint,
    // chop: fatiando nas batidas
    Chop,
}

/// Nome da trilha pelo número guardado no clipe.
/// Frame da mídia de fundo do Chroma Key na prévia: vem do
/// stream (cache dos overlays, chave = id do fundo); sem cache
/// ainda (pausado/seek), extrai um frame só e guarda.
fn chroma_bg_frame(
    cache: &mut HashMap<u64, (i64, Frame)>,
    clip: &Clip,
    local: f64,
    w: u32,
    h: u32,
) -> Option<Frame> {
    let bg = clip.chroma_bg_clip()?;
    if let Some((_, f)) = cache.get(&bg.id) {
        if f.w == w && f.h == h {
            return Some(f.clone());
        }
    }
    let f = media::extract_frame(&bg, local, w, h)?;
    cache.insert(bg.id, ((local * 30.0) as i64, f.clone()));
    Some(f)
}

fn track_name(track: u8) -> &'static str {
    match track {
        0 => "V1",
        1 => "V2",
        2 => "V3",
        3 => "A2",
        4 => "A3",
        5 => "V4",
        6 => "V5",
        7 => "A4",
        8 => "A5",
        _ => "V1",
    }
}

/// Clipe sob o mouse pra lâmina (S): qualquer trilha; na faixa A1
/// (forma de onda da base) vale o clipe da V1 naquele tempo.
fn blade_hit(
    project: &Project,
    clip_rects: &[egui::Rect],
    a1_lane: egui::Rect,
    pos: egui::Pos2,
    t: f64,
) -> Option<usize> {
    // de trás pra frente: o desenhado por cima ganha
    for (i, r) in clip_rects.iter().enumerate().rev() {
        if r.contains(pos) {
            return Some(i);
        }
    }
    if a1_lane.contains(pos) {
        if let Some((idx, start, _)) = project.clip_at(t) {
            if t >= start && t < start + project.clips[idx].duration() {
                return Some(idx);
            }
        }
    }
    None
}

/// Ímã da lâmina: perto (~9px) de playhead, batidas detectadas,
/// bordas dos clipes ou zero, o ponto de corte gruda neles.
/// Devolve (tempo grudado, grudou?).
fn snap_blade_time(
    project: &Project,
    playhead: f64,
    beat_markers: &[f64],
    t: f64,
    zoom: f32,
) -> (f64, bool) {
    snap_blade_time_on(project, playhead, beat_markers, t, zoom, true, None)
}
fn snap_blade_time_on(
    project: &Project,
    playhead: f64,
    beat_markers: &[f64],
    t: f64,
    zoom: f32,
    snap_on: bool,
    grid: Option<(f64, u8)>,
) -> (f64, bool) {
    if !snap_on {
        return (t, false);
    }
    let tol = 9.0 / zoom.max(1.0) as f64;
    let mut best: Option<(f64, f64)> = None; // (distância, alvo)
    let mut consider = |target: f64| {
        let d = (t - target).abs();
        if d <= tol && best.map_or(true, |(bd, _)| d < bd) {
            best = Some((d, target));
        }
    };
    consider(0.0);
    consider(playhead);
    if let Some((bpm, div)) = grid {
        // faquinha grudada ao tempo: grade de BPM/compassos
        consider(snap_to_grid(t, bpm, div));
    }
    for &b in beat_markers {
        consider(b);
    }
    for (i, c) in project.clips.iter().enumerate() {
        let st = project.clip_start(i);
        consider(st);
        consider(st + c.duration());
    }
    match best {
        Some((_, target)) => (target, true),
        None => (t, false),
    }
}

/// Ícone da lâmina seguindo o mouse (estilo slice do FL Studio):
/// lâmina diagonal azul com cabo, ponta no ponto de corte.
fn draw_blade(painter: &egui::Painter, pos: egui::Pos2) {
    let blue = egui::Color32::from_rgb(0x38, 0xBD, 0xF8);
    let dark = egui::Color32::from_rgb(0x0C, 0x4A, 0x6E);
    // lâmina: triângulo curvo aproximado, ponta embaixo-esquerda
    let blade = vec![
        pos + egui::vec2(-2.0, 10.0),
        pos + egui::vec2(3.0, -4.0),
        pos + egui::vec2(9.0, -12.0),
        pos + egui::vec2(13.0, -13.0),
        pos + egui::vec2(7.0, -2.0),
        pos + egui::vec2(2.0, 8.0),
    ];
    painter.add(egui::Shape::convex_polygon(
        blade,
        blue,
        egui::Stroke::new(1.2_f32, egui::Color32::WHITE),
    ));
    // cabo
    painter.line_segment(
        [pos + egui::vec2(10.0, -11.0), pos + egui::vec2(17.0, -18.0)],
        egui::Stroke::new(4.5_f32, dark),
    );
    painter.line_segment(
        [pos + egui::vec2(10.0, -11.0), pos + egui::vec2(17.0, -18.0)],
        egui::Stroke::new(2.0_f32, blue),
    );
}

/// Identidade do trecho tocando no preview de áudio. In/out
/// entram porque pedaços do mesmo arquivo (Edição Dinâmica)
/// são trechos diferentes mesmo se o id colidir.
type AudioSegmentKey = (u64, u64, u64, u64, u64, u64);

fn audio_segment_key(clip: &Clip, play_rate: f64) -> AudioSegmentKey {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut h = DefaultHasher::new();
    clip.path.hash(&mut h);
    (
        clip.id,
        clip.in_sec.to_bits(),
        clip.out_sec.to_bits(),
        (clip.speed * play_rate.max(0.05)).to_bits(),
        clip.volume.to_bits() as u64,
        h.finish(),
    )
}

struct App {
    project: Project,
    selected: Option<usize>,
    playhead: f64,
    playing: bool,
    last_tick: Instant,
    preview: Preview,
    preview_clip: Option<usize>,
    raw_frame: Option<(u64, f64, f64, Frame)>, // clip_id, timeline_t, local_t
    texture: Option<egui::TextureHandle>,
    icon_tex: Option<egui::TextureHandle>,
    /// Miniatura da referência do Copy Color Grading (chave =
    /// nome+tamanho do thumb; troca quando a referência muda).
    palette_tex: Option<(String, egui::TextureHandle)>,
    last_sig: String,
    audio: AudioPreview,
    audio_on: bool,
    audio_clip: Option<usize>,
    /// Segmento (pedaço) que o ffplay da base está tocando:
    /// id + in/out + velocidade/volume + taxa. Trocar de pedaço
    /// na emenda do corte religa o áudio no trecho certo, sem
    /// depender do índice da prévia de vídeo.
    audio_segment: Option<AudioSegmentKey>,
    audio_started_at: Instant,
    /// ffplay das trilhas extras (A2/A3/V2/V3 com áudio), por id do clipe.
    extra_audio: HashMap<u64, AudioPreview>,
    extra_audio_segments: HashMap<u64, (AudioSegmentKey, Instant)>,
    thumbs: HashMap<u64, egui::TextureHandle>,
    thumb_tx: Sender<(u64, Frame)>,
    thumb_rx: Receiver<(u64, Frame)>,
    status: String,
    ffmpeg_ok: bool,
    ffplay_ok: bool,
    setup_rx: Option<Receiver<SetupMsg>>,
    setup_status: String,
    export_open: bool,
    export_resolution: usize, // índice em render::RESOLUTION_NAMES
    export_fps60: bool,
    export_quality: usize, // índice interno, ver EXPORT_QUALITY_OPTIONS
    exporting: bool,
    export_progress: (u64, u64),
    export_rx: Option<Receiver<ExportMsg>>,
    export_cancel: Arc<AtomicBool>,
    last_export: Option<PathBuf>,
    fx_state: effects::FxState,
    fx_state_before: effects::FxState,
    fx_last_t: f64,
    /// Tempo acumulado dos loops da timeline: os efeitos recebem
    /// timeline_t + isto, então fase (Gross Beat) e histórico
    /// atravessam a emenda do loop sem salto nem reset.
    fx_time_offset: f64,
    /// Geração do stream de prévia base / das camadas: frame de
    /// geração antiga (fila de antes do seek/loop) é descartado.
    preview_gen: u64,
    overlay_gens: std::collections::HashMap<u64, u64>,
    effect_row_rects: Vec<egui::Rect>,
    effect_drag: Option<usize>,
    export_format: ExportFormat,
    demo_effects: Vec<EffectInstance>,
    demo_t: f64,
    demo_playing: bool,
    undo: Vec<Project>,
    next_id: u64,
    zoom: f32,
    drag: Option<DragKind>,
    pending_seek: Option<f64>,
    last_seek_at: Instant,
    initial_files: Vec<PathBuf>,
    transform_mode: bool,
    transform_backup: Option<(f32, f32, f32)>,
    // (é alça?, ponteiro inicial, escala inicial, x inicial, y inicial, centro)
    transform_drag: Option<(bool, egui::Pos2, f32, f32, f32, egui::Pos2)>,
    update_rx: Option<Receiver<Result<update::Version, String>>>,
    update_available: Option<update::Version>,
    /// Última versão já avisada no toast (não repetir o aviso).
    update_notified: Option<update::Version>,
    update_dialog: bool,
    show_release_notes: bool,
    /// true = janela de novidades mostra a atualização grande da
    /// linha (LINE_RELEASE_NOTES); false = só esta versão.
    release_notes_line: bool,
    update_manual: bool,
    /// Última checagem de atualização (abertura/manual/periódica).
    update_last_check: Instant,
    /// Checagem em andamento é a periódica: só toast, sem abrir
    /// o diálogo de novo pra mesma versão.
    update_periodic: bool,
    // UI estilo NOISE (referência do Victor)
    left_mode: u8,   // 0 mídia, 1 presets, 2 ferramentas, 3 gerar, 4 transições, 5 texto, 6 edição dinâmica
    right_tab: u8,   // 0 inspector, 1 efeitos, 2 áudio
    /// Painel direito recolhido numa faixa fina (só o botão de
    /// mostrar): sem clipe selecionado ele só ocupa lugar, e
    /// recolhido a prévia ganha a largura. Persistido nas prefs.
    right_collapsed: bool,
    /// Painel esquerdo recolhido numa faixa fina, igual ao
    /// direito. Persistido nas prefs; Ctrl+Shift+B alterna (Ctrl+B é duplicar, FL).
    left_collapsed: bool,
    /// Seleção válida no frame anterior, pra recolher/expandir o
    /// painel direito automaticamente só na transição.
    prev_has_selection: Option<bool>,
    settings_open: bool,
    show_start: bool,
    export_started: Option<Instant>,
    // gerador de capa 3D (frente/verso girando)
    cover_open: bool,
    cover_front: Option<PathBuf>,
    cover_back: Option<PathBuf>,
    cover_spine: Option<PathBuf>,
    cover_duration: f64,
    cover_spins: f64,
    cover_ping_pong: bool,
    cover_swing_deg: f32,
    cover_frac: f32,
    cover_rx: Option<Receiver<CoverMsg>>,
    cover_progress: (u64, u64),
    // gerador de CD 3D (jewel case girando inclinado)
    cd_open: bool,
    cd_front: Option<PathBuf>,
    cd_back: Option<PathBuf>,
    cd_spine: Option<PathBuf>,
    cd_duration: f64,
    cd_spins: f64,
    cd_ping_pong: bool,
    cd_swing_deg: f32,
    cd_frac: f32,
    cd_tilt_v: f32,
    cd_tilt_h: f32,
    cd_transparent: bool,
    cd_rx: Option<Receiver<CoverMsg>>,
    cd_progress: (u64, u64),
    // gerador Disco na capa (capa + disco saindo pela direita)
    disc_open: bool,
    disc_cover: Option<PathBuf>,
    disc_duration: f64,
    disc_spins: f64,
    disc_frac: f32,
    disc_kind: effects::DiscKind,
    disc_label_cover: bool,
    disc_label_color: [u8; 3],
    disc_chroma: bool,
    disc_rx: Option<Receiver<CoverMsg>>,
    disc_progress: (u64, u64),
    effect_search: String,
    loop_playback: bool,
    tool: u8, // 0 selecionar(E) 1 cortar(C) 2 crop 3 texto 4 mover 5 congelar 6 mute(T) 7 slip(S) 8 desenhar(P) 9 apagar(D) 10 zoom(Z) 11 chop 12 pintar(B) 13 playback(Y)
    track_rx: Option<Receiver<media::TrackMsg>>,
    freeze_secs: f64,
    overlay_cache: std::collections::HashMap<u64, (i64, Frame)>,
    overlay_previews: std::collections::HashMap<u64, media::Preview>,
    snap_guide: Option<f32>,
    /// Preview de mesclagem no hover: (clipe, modo) sem aplicar.
    blend_preview: Option<(usize, BlendMode)>,
    /// Preview de mesclagem de efeito no hover: (clipe, efeito, modo).
    fx_blend_preview: Option<(usize, usize, BlendMode)>,
    extra_selected: Vec<usize>,
    // GERAR / beat sync / presets do usuário / autosave / fila
    gen_text: String,
    /// Campo de texto do gerador Brat (GERAR).
    gen_brat_text: String,
    gen_brat_mode: BratMode,
    gen_brat_curve: Vec<[f32; 2]>,
    /// Janela do Brat (igual à da Capa 3D): aberta ou não, e se
    /// está editando um clipe Brat já criado (índice) ou gerando.
    brat_open: bool,
    brat_edit: Option<usize>,
    gen_brat_duration: f64,
    gen_brat_dur_auto: bool,
    gen_visual: AudioVisual,
    gen_rx: Option<Receiver<Result<PathBuf, String>>>,
    /// Tipo do GERAR em andamento (3 = texto animado vai pra V2/V3).;
    gen_kind: u8,
    beat_markers: Vec<f64>,
    beat_bpm: f64,
    beat_rx: Option<Receiver<Result<(Vec<f64>, f64, f64), String>>>,
    /// Ferramenta ativa da área Edição Rapida (0 = Edição
    /// Dinâmica; a lista cresce igual à do GERAR).
    rapid_tool: u8,
    /// Edição Dinâmica: limiar de silêncio (dB), pausa mínima (s)
    /// e folga mantida nas pontas de cada corte (s).
    dyn_threshold_db: f32,
    dyn_auto_threshold: bool,
    dyn_auto_value: Option<f32>,
    dyn_min_silence: f64,
    dyn_padding: f64,
    /// Resultado da análise: (id do clipe, pausas em tempo local
    /// do clipe) aguardando aplicar.
    dyn_analysis: Option<(u64, Vec<(f64, f64)>)>,
    dyn_rx: Option<Receiver<Result<(u64, Vec<(f64, f64)>, f32), String>>>,
    play_rate: f64,
    user_presets: Vec<UserPreset>,
    preset_name: String,
    autosave_last: Instant,
    autosave_offer: Option<Project>,
    export_queue: Vec<(Project, ExportOpts)>,
    versions_open: bool,
    /// Clipe fixado do menu de contexto (não some ao mover o mouse).
    context_clip: Option<usize>,
    /// Menu de contexto aberto pelo marcador de transição na
    /// junção: mostra duração/tirar transição no topo do menu.
    context_join: bool,
    /// Ponto do botão direito na timeline: (tempo, trilha) —
    /// menu em espaço vazio adiciona mídia ali.
    context_pos: Option<(f64, u8)>,
    /// Preview de gerador de texto no hover: só visual na
    /// prévia, NÃO cria clipe nenhum.
    text_preset_preview: Option<TextPreset>,
    /// Última criação de clipe de texto (preset, playhead,
    /// quando): trava clique repetido/duplo de gerar infinitos.
    last_text_create: Option<(TextPreset, f64, Instant)>,
    /// Toggle "fundo transparente" do painel TEXTO: decide se o
    /// próximo gerador nasce transparente ou com fundo escuro.
    /// Com um clipe de texto selecionado, o mesmo toggle edita ele.
    text_transparent_next: bool,
    /// Alturas das faixas V3/V2/V1/A1/A2/A3 (arrastáveis na borda).
    track_heights: [f32; 10],
    /// Preset na batida: clipe da música escolhido e alvo do pulso.
    beat_music_clip: Option<usize>,
    beat_pulse_target: Option<usize>,
    /// Cache do frame do clipe anterior na transição de junção
    /// da prévia: (id do anterior, tempo quantizado, frame).
    join_cache: Option<(u64, i64, Frame)>,
    /// Categoria aberta nas Configurações (lista da esquerda).
    settings_cat: usize,
    settings_search: String,
    /// Estado ao abrir as Configurações, pro Cancelar reverter.
    settings_backup: Option<SettingsBackup>,
    /// Duração padrão ao aplicar transição pelo painel TRANSIÇÕES.
    join_dur: f64,
    /// Transição armada pelo clique no painel: o próximo clique
    /// na timeline aplica ela no início/junção mais próxima.
    armed_transition: Option<Transition>,
    /// Feedback de clique: (posição, quando) do último clique.
    click_anim: Option<(egui::Pos2, Instant)>,
    /// Larguras expandidas lembradas dos painéis laterais (a que o
    /// usuário deixou arrastando), pra deslizar de/para elas.
    left_panel_w: f32,
    right_panel_w: f32,
    /// Deslize do painel direito: (largura de partida, quando).
    right_slide: Option<(f32, Instant)>,
    /// Deslize do painel esquerdo, igual ao direito.
    left_slide: Option<(f32, Instant)>,
    left_current_w: f32,
    /// Largura atual desenhada do painel direito (partida do deslize).
    right_current_w: f32,
    /// Troca de painel esquerdo/aba direita: modo anterior e quando
    /// trocou, pra fade/deslize do conteúdo.
    left_prev_mode: u8,
    left_switch_at: Option<Instant>,
    right_prev_tab: u8,
    right_switch_at: Option<Instant>,
    /// Ímã (snap) da timeline ligado/desligado (toolbar FL).
    snap_on: bool,
    /// Grade de BPM estilo FL (compassos/batidas na timeline).
    grid_bpm: f64,
    grid_on: bool,
    grid_div: u8,
    /// false = Encaixar, true = Overlapar (crossfade ao arrastar).
    overlap_mode: bool,
    /// Gravador de microfone ativo + playhead de onde gravou.
    mic_rec: Option<media::MicRecorder>,
    mic_at: f64,
    /// Cache da lista de microfones/saídas + varredura em
    /// segundo plano. Listar chama FFmpeg/PowerShell/pactl e
    /// pode demorar segundos: NUNCA na thread da UI (era isso
    /// que congelava o botão direito e a aba Áudio). Menu/aba
    /// abrem na hora com o cache (ou "carregando...") e a
    /// lista atualiza quando a thread responde.
    device_inputs: Vec<String>,
    device_outputs: Vec<String>,
    device_input_error: Option<String>,
    device_output_error: Option<String>,
    device_fetched_at: Option<Instant>,
    device_loading: bool,
    device_rx: Option<Receiver<media::AudioDeviceScan>>,
    /// Modo marcar objeto pro tracking: próximo clique na prévia
    /// define o ponto do objeto no clipe selecionado.
    track_pick: bool,
    track_cancel: Arc<AtomicBool>,
    track_progress: Arc<std::sync::atomic::AtomicU64>,
    track_clip: Option<usize>,
    /// Conta-gotas do chroma key: próximo clique na prévia pega a cor.
    chroma_pick: bool,
    /// Última cópia pintada (tempo, trilha) p/ não duplicar no arrasto.
    last_paint: Option<(f64, u8)>,
    /// Aviso visível de arquivo que não entrou (arrastar/soltar,
    /// importação): motivo por arquivo, com botão pra fechar.
    /// Nada solto na janela some em silêncio.
    drop_alert: Option<String>,
    /// App rodando como administrador no Windows: o Windows bloqueia
    /// arrastar arquivo do Explorer/navegador (cursor de bloqueio,
    /// nenhum evento chega). Banner explica e oferece reiniciar
    /// sem administrador. Detectado no token do processo.
    elevated: bool,
    admin_banner_hidden: bool,
    /// Geometria da timeline no último frame desenhado, pra
    /// arquivo solto EM CIMA dela cair na trilha/tempo do mouse.
    timeline_geom: Option<TimelineGeom>,
    /// Navegação FL da timeline: offset de rolagem próprio
    /// (x = tempo, y = trilhas), área visível do último frame,
    /// pan com botão do meio / Shift+direito, zoom por seleção
    /// e o modo da roda travado durante o deslize (momentum).
    tl_offset: egui::Vec2,
    tl_viewport: Option<egui::Rect>,
    tl_pan: Option<(egui::Pos2, egui::Vec2)>,
    tl_zoom_sel: Option<(egui::Pos2, egui::Pos2)>,
    tl_wheel_latch: Option<TlWheel>,
    /// Zoom/offset antes do zoom total (Ctrl+clique direito em
    /// área vazia alterna total <-> onde estava, igual FL).
    tl_zoom_back: Option<(f32, egui::Vec2)>,
    /// Onde o play começou (Espaço = play/stop volta pra cá).
    play_start: f64,
    /// Atalho sendo trocado nas Configurações > Atalhos.
    rebind_target: Option<String>,
    /// Abertura do app (fade-in da interface).
    opened_at: Instant,
    rebind_msg: Option<String>,
}

/// Onde a timeline estava no último frame: área visível, origem
/// do conteúdo (com scroll), zoom e faixas (y, altura, trilha).
#[derive(Clone)]
struct TimelineGeom {
    visible: egui::Rect,
    origin: egui::Pos2,
    pad: f32,
    zoom: f32,
    lanes: Vec<(f32, f32, u8)>,
}

impl TimelineGeom {
    /// (tempo, trilha) do ponto, se ele está sobre a timeline.
    fn at(&self, pos: egui::Pos2) -> Option<(f64, u8)> {
        if !self.visible.contains(pos) {
            return None;
        }
        let rel_y = pos.y - self.origin.y;
        let track = self
            .lanes
            .iter()
            .find(|(y, h, _)| rel_y >= *y && rel_y < y + h + 1.0)
            .map(|(_, _, t)| *t)?;
        let t = ((pos.x - self.origin.x - self.pad) / self.zoom) as f64;
        Some((t.max(0.0), track))
    }
}

/// Foto das configurações ao abrir a janela (Cancelar reverte).
#[derive(Clone)]
struct SettingsBackup {
    theme: u8,
    accent_rgb: u32,
    zoom: f32,
    audio_on: bool,
    loop_playback: bool,
    export_resolution: usize,
    export_fps60: bool,
    export_quality: usize,
    export_sound: bool,
    animations: bool,
    anim_window: bool,
    anim_click: bool,
    anim_sidebar: bool,
    anim_tabs: bool,
    autosave_auto_open: bool,
    notifications: bool,
    mic_device: String,
    audio_output: String,
    keybinds: Vec<(String, KeyBind)>,
}

impl App {
    fn new(initial_files: Vec<PathBuf>) -> Self {
        let (thumb_tx, thumb_rx) = std::sync::mpsc::channel();
        // Atualização automática (igual ao cybergrunge): troca um
        // atualizador pendente e checa a versão no GitHub em thread,
        // sem travar a abertura.
        update::swap_pending_updater();
        let (update_tx, update_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = update_tx.send(update::check_update());
        });
        let mut app = Self {
            project: Project::default(),
            selected: None,
            playhead: 0.0,
            playing: false,
            last_tick: Instant::now(),
            preview: media::spawn_preview(),
            preview_clip: None,
            raw_frame: None,
            texture: None,
            icon_tex: None,
            palette_tex: None,
            last_sig: String::new(),
            audio: AudioPreview::new(),
            audio_on: true,
            audio_clip: None,
            audio_segment: None,
            audio_started_at: Instant::now(),
            extra_audio: HashMap::new(),
            extra_audio_segments: HashMap::new(),
            thumbs: HashMap::new(),
            thumb_tx,
            thumb_rx,
            status: "arrasta vídeo, imagem, GIF ou música pra janela — ou clica em + Mídia".into(),
            ffmpeg_ok: media::tool_available("ffmpeg") && media::tool_available("ffprobe"),
            ffplay_ok: media::tool_available("ffplay"),
            setup_rx: None,
            setup_status: String::new(),
            export_open: false,
            export_resolution: EXPORT_RESOLUTION.load(Ordering::Relaxed).min(7),
            export_fps60: false,
            export_quality: migrate_export_quality(EXPORT_QUALITY.load(Ordering::Relaxed)),
            exporting: false,
            export_progress: (0, 0),
            export_rx: None,
            export_cancel: Arc::new(AtomicBool::new(false)),
            last_export: None,
            fx_state: effects::FxState::default(),
            fx_state_before: effects::FxState::default(),
            fx_last_t: -1.0,
            fx_time_offset: 0.0,
            preview_gen: 0,
            overlay_gens: std::collections::HashMap::new(),
            effect_row_rects: Vec::new(),
            effect_drag: None,
            export_format: ExportFormat::Mp4,
            demo_effects: Vec::new(),
            demo_t: 0.0,
            demo_playing: true,
            undo: Vec::new(),
            next_id: 1,
            zoom: 60.0,
            drag: None,
            pending_seek: None,
            last_seek_at: Instant::now() - Duration::from_secs(1),
            initial_files,
            transform_mode: false,
            transform_backup: None,
            transform_drag: None,
            update_rx: Some(update_rx),
            update_available: None,
            update_notified: None,
            update_dialog: false,
            show_release_notes: {
                let seen = appdata::read_data_file(".cgv-last-version");
                match seen {
                    Some(v) => {
                        let mudou = v.trim() != update::fmt_version(update::APP_VERSION);
                        if mudou {
                            // abriu na versão nova: atualização pronta
                            let (title, body) = notify::update_installed_text(
                                &update::fmt_version(update::APP_VERSION),
                            );
                            toast(&title, &body);
                        }
                        mudou
                    }
                    None => {
                        // primeira abertura: guarda a versão sem mostrar nada
                        let _ = appdata::write_data_file(
                            ".cgv-last-version",
                            &update::fmt_version(update::APP_VERSION),
                        );
                        false
                    }
                }
            },
            update_manual: false,
            update_last_check: Instant::now(),
            update_periodic: false,
            release_notes_line: false,
            left_mode: 0,
            right_tab: 0,
            // load_prefs roda antes do App::new e deixa o valor aqui
            right_collapsed: RIGHT_COLLAPSED.load(Ordering::Relaxed),
            left_collapsed: LEFT_COLLAPSED.load(Ordering::Relaxed),
            prev_has_selection: None,
            settings_open: false,
            show_start: true,
            export_started: None,
            cover_open: false,
            cover_front: None,
            cover_back: None,
            cover_spine: None,
            cover_duration: 10.0,
            cover_spins: 5.0,
            cover_ping_pong: false,
            cover_swing_deg: 40.0,
            cover_frac: 0.72,
            cover_rx: None,
            cover_progress: (0, 0),
            cd_open: false,
            cd_front: None,
            cd_back: None,
            cd_spine: None,
            cd_duration: 10.0,
            cd_spins: 5.0,
            cd_ping_pong: false,
            cd_swing_deg: 40.0,
            cd_frac: 0.72,
            cd_tilt_v: 18.0,
            cd_tilt_h: 8.0,
            cd_transparent: true,
            cd_rx: None,
            cd_progress: (0, 0),
            disc_open: false,
            disc_cover: None,
            disc_duration: 10.0,
            disc_spins: 5.0,
            disc_frac: 0.60,
            disc_kind: effects::DiscKind::Vinyl,
            disc_label_cover: true,
            disc_label_color: [120, 40, 180],
            disc_chroma: false,
            disc_rx: None,
            disc_progress: (0, 0),
            effect_search: String::new(),
            loop_playback: false,
            tool: 0,
            track_rx: None,
            freeze_secs: 3.0,
            overlay_cache: std::collections::HashMap::new(),
            overlay_previews: std::collections::HashMap::new(),
            snap_guide: None,
            blend_preview: None,
            fx_blend_preview: None,
            extra_selected: Vec::new(),
            gen_text: String::new(),
            gen_brat_text: String::new(),
            gen_brat_mode: BratMode::WordByWord,
            gen_brat_curve: Vec::new(),
            brat_open: false,
            brat_edit: None,
            gen_brat_duration: 4.0,
            gen_brat_dur_auto: true,
            gen_visual: AudioVisual::TrapNation,
            gen_rx: None,
            gen_kind: 0,
            beat_markers: Vec::new(),
            beat_bpm: 0.0,
            beat_rx: None,
            rapid_tool: 0,
            dyn_threshold_db: -40.0,
            dyn_auto_threshold: true,
            dyn_auto_value: None,
            dyn_min_silence: 3.0,
            dyn_padding: 0.0,
            dyn_analysis: None,
            dyn_rx: None,
            play_rate: 1.0,
            user_presets: load_user_presets(),
            preset_name: String::new(),
            autosave_last: Instant::now(),
            autosave_offer: load_autosave_offer(),
            export_queue: Vec::new(),
            versions_open: false,
            context_clip: None,
            context_join: false,
            context_pos: None,
            text_preset_preview: None,
            last_text_create: None,
            text_transparent_next: true,
            track_heights: [24.0, 24.0, 24.0, 24.0, 62.0, 30.0, 24.0, 24.0, 24.0, 24.0],
            beat_music_clip: None,
            beat_pulse_target: None,
            join_cache: None,
            settings_cat: 0,
            settings_search: String::new(),
            settings_backup: None,
            join_dur: 0.5,
            armed_transition: None,
            click_anim: None,
            left_panel_w: 252.0,
            right_panel_w: 320.0,
            right_slide: None,
            left_slide: None,
            left_current_w: if LEFT_COLLAPSED.load(Ordering::Relaxed) {
                LEFT_COLLAPSED_WIDTH
            } else {
                252.0
            },
            right_current_w: if RIGHT_COLLAPSED.load(Ordering::Relaxed) {
                36.0
            } else {
                320.0
            },
            left_prev_mode: 0,
            left_switch_at: None,
            right_prev_tab: 0,
            right_switch_at: None,
            snap_on: true,
            grid_bpm: f64::from_bits(GRID_BPM_BITS.load(Ordering::Relaxed)),
            grid_on: GRID_ON.load(Ordering::Relaxed),
            grid_div: GRID_DIV.load(Ordering::Relaxed),
            overlap_mode: OVERLAP_MODE.load(Ordering::Relaxed),
            mic_rec: None,
            device_inputs: Vec::new(),
            device_outputs: Vec::new(),
            device_input_error: None,
            device_output_error: None,
            device_fetched_at: None,
            device_loading: false,
            device_rx: None,
            mic_at: 0.0,
            track_pick: false,
            track_cancel: Arc::new(AtomicBool::new(false)),
            track_progress: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            track_clip: None,
            chroma_pick: false,
            last_paint: None,
            drop_alert: None,
            elevated: elevation::is_elevated(),
            admin_banner_hidden: false,
            timeline_geom: None,
            tl_offset: egui::Vec2::ZERO,
            tl_viewport: None,
            tl_pan: None,
            tl_zoom_sel: None,
            tl_wheel_latch: None,
            tl_zoom_back: None,
            play_start: 0.0,
            rebind_target: None,
            opened_at: Instant::now(),
            rebind_msg: None,
        };
        // Toggle ligado nas Configurações: abre direto no autosave
        // recuperado, sem a janela Restaurar/Descartar. Não apaga o
        // .cgv-autosave.json — o fluxo normal de autosave segue daí.
        // Com arquivo passado na abertura, quem manda é o arquivo
        // (igual à janela de hoje, que só aparece com projeto vazio).
        if app.initial_files.is_empty()
            && autosave_open_decision(
                AUTOSAVE_AUTO_OPEN.load(Ordering::Relaxed),
                app.autosave_offer.is_some(),
            ) == AutosaveOpen::OpenDirect
        {
            if let Some(project) = app.autosave_offer.take() {
                let n = project.clips.len();
                app.restore_project(
                    project,
                    &format!("abriu no autosave recuperado ({n} clipe(s))"),
                );
            }
        }
        app
    }

    /// Ctrl+T: transformação livre da mídia do clipe selecionado
    /// (igual ao cybergrunge/Photoshop): alças pra redimensionar,
    /// arrastar dentro pra mover, Enter confirma, Esc cancela.
    fn enter_transform(&mut self) {
        let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) else {
            self.status = "seleciona um clipe na timeline pra transformar (Ctrl+T)".into();
            return;
        };
        self.snapshot();
        let clip = &self.project.clips[sel];
        self.transform_backup = Some((clip.transform_scale, clip.transform_x, clip.transform_y));
        self.transform_mode = true;
        self.playing = false;
        self.stop_all_audio();
        let start = self.project.clip_start(sel);
        self.seek(start);
        self.status =
            "transformando: arrasta as alças pra redimensionar, dentro pra mover · Enter confirma · Esc cancela"
                .into();
    }

    fn confirm_transform(&mut self) {
        self.transform_mode = false;
        self.transform_backup = None;
        self.transform_drag = None;
        if let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) {
            let c = &self.project.clips[sel];
            self.status = format!(
                "mídia em {:.0}% · posição {:+.0}%, {:+.0}%",
                c.transform_scale * 100.0,
                c.transform_x * 100.0,
                c.transform_y * 100.0
            );
        }
    }

    fn cancel_transform(&mut self) {
        if let (Some(sel), Some((scale, x, y))) = (
            self.selected.filter(|&i| i < self.project.clips.len()),
            self.transform_backup,
        ) {
            let clip = &mut self.project.clips[sel];
            clip.transform_scale = scale;
            clip.transform_x = x;
            clip.transform_y = y;
        }
        self.transform_mode = false;
        self.transform_backup = None;
        self.transform_drag = None;
        self.status = "transformação cancelada".into();
    }

    fn check_updates_manual(&mut self) {
        if self.update_rx.is_some() {
            self.status = "já estou verificando atualização...".into();
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(update::check_update());
        });
        self.update_rx = Some(rx);
        self.update_manual = true;
        self.update_periodic = false;
        self.update_last_check = Instant::now();
        self.status = "verificando atualização no GitHub...".into();
    }

    /// Checagem automática de tempos em tempos com o app aberto:
    /// achou versão nova, manda o toast estilo Hydra (uma vez
    /// por versão, no poll_update) sem abrir diálogo de novo.
    fn check_updates_periodic(&mut self) {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(update::check_update());
        });
        self.update_rx = Some(rx);
        self.update_manual = false;
        self.update_periodic = true;
        self.update_last_check = Instant::now();
    }

    fn poll_update(&mut self, ctx: &egui::Context) {
        if self.update_rx.is_none() {
            // sem checagem em andamento: agenda a próxima
            // automática e acorda a UI na hora dela
            let elapsed = self.update_last_check.elapsed();
            if update_check_due(elapsed) {
                self.check_updates_periodic();
            } else {
                ctx.request_repaint_after(UPDATE_CHECK_INTERVAL - elapsed);
                return;
            }
        }
        let Some(rx) = &self.update_rx else { return };
        ctx.request_repaint_after(std::time::Duration::from_millis(300));
        match rx.try_recv() {
            Ok(Ok(remote)) => {
                self.update_rx = None;
                if remote > update::APP_VERSION {
                    self.update_available = Some(remote);
                    // periódica só avisa no toast; diálogo é da
                    // abertura/manual (não reabrir o que ele fechou)
                    if !self.update_periodic {
                        self.update_dialog = true;
                    }
                    if self.update_notified != Some(remote) {
                        self.update_notified = Some(remote);
                        let (title, body) = notify::update_available_text(
                            &update::fmt_version(remote),
                        );
                        toast(&title, &body);
                    }
                } else if self.update_manual {
                    self.status = format!(
                        "você já está na versão mais nova (v{})",
                        update::fmt_version(update::APP_VERSION)
                    );
                }
                self.update_manual = false;
                self.update_periodic = false;
            }
            Ok(Err(e)) => {
                self.update_rx = None;
                if self.update_manual {
                    self.status = format!("não consegui verificar atualização: {e}");
                }
                self.update_manual = false;
                self.update_periodic = false;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.update_rx = None;
                self.update_manual = false;
                self.update_periodic = false;
            }
        }
    }

    fn update_window(&mut self, ctx: &egui::Context) {
        if !self.update_dialog {
            return;
        }
        let Some(remote) = self.update_available else {
            self.update_dialog = false;
            return;
        };
        let mut open = true;
        egui::Window::new("⬆ Atualização disponível")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label(format!(
                    "Tem uma versão nova do cybergrunge video: v{} (você está na v{}).",
                    update::fmt_version(remote),
                    update::fmt_version(update::APP_VERSION)
                ));
                ui.label(
                    "Atualizar agora fecha o app, baixa o código novo do GitHub,                      recompila e reabre já atualizado. O .exe antigo fica de backup.",
                );
                ui.hyperlink_to("ver no GitHub", update::UPDATE_REPO_URL);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let btn = egui::Button::new(
                        egui::RichText::new("Atualizar agora").strong().color(on_accent()),
                    )
                    .fill(accent());
                    if ui.add(btn).clicked() {
                        match update::launch_updater(remote) {
                            Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                            Err(e) => self.status = e,
                        }
                    }
                    if ui.button("Depois").clicked() {
                        self.update_dialog = false;
                    }
                });
            });
        if !open {
            self.update_dialog = false;
        }
    }

    /// Novidades da versão: aparece uma vez ao abrir depois de
    /// atualizar (versão guardada ao lado do .exe difere da atual).
    fn release_notes_window(&mut self, ctx: &egui::Context) {
        let t = window_anim(ctx, "release-notes", self.show_release_notes);
        if !self.show_release_notes {
            return;
        }
        let screen = ctx.screen_rect();
        let size = fit_window_size(screen.size(), egui::vec2(680.0, 560.0));
        let (w, h) = (size.x, size.y);
        let mut open = true;
        let mut dismiss = false;
        egui::Window::new("Novidades")
            .collapsible(false)
            .resizable(false)
            .fixed_size([w, h])
            .anchor(egui::Align2::CENTER_CENTER, [0.0, (1.0 - t) * 14.0])
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_opacity(t.clamp(0.0, 1.0));
                ui.label(
                    egui::RichText::new(format!(
                        "{}: v{}",
                        RELEASE_NAME,
                        update::fmt_version(update::APP_VERSION)
                    ))
                    .size(26.0)
                    .strong()
                    .color(text()),
                );
                ui.label(
                    egui::RichText::new(if self.release_notes_line {
                        "o que a atualização grande desta linha trouxe"
                    } else {
                        "o que mudou nesta atualização"
                    })
                    .color(muted()),
                );
                ui.add_space(8.0);
                ui.separator();
                // altura da rolagem calculada do tamanho fixo da
                // janela (cabeçalho + rodapé reservados): o botão
                // nunca sai da tela
                egui::ScrollArea::vertical()
                    .id_salt("release-notes-scroll")
                    .max_height((h - 196.0).max(80.0))
                    .show(ui, |ui| {
                        let notes = if self.release_notes_line {
                            LINE_RELEASE_NOTES
                        } else {
                            RELEASE_NOTES
                        };
                        for (category, items) in notes {
                            ui.add_space(12.0);
                            ui.label(
                                egui::RichText::new(format!("[ {category} ]"))
                                    .size(14.0)
                                    .strong()
                                    .color(accent_light()),
                            );
                            ui.add_space(4.0);
                            for item in *items {
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new("-").color(muted()));
                                    ui.label(
                                        egui::RichText::new(*item).size(14.0).color(text()),
                                    );
                                });
                            }
                        }
                        ui.add_space(12.0);
                    });
                ui.separator();
                ui.add_space(6.0);
                let btn = egui::Button::new(
                    egui::RichText::new("Bora editar").strong().color(on_accent()),
                )
                .fill(accent())
                .min_size(egui::vec2(ui.available_width(), 36.0));
                if ui.add(btn).clicked() {
                    dismiss = true;
                }
            });
        if dismiss || !open {
            self.dismiss_release_notes();
        }
    }

    fn dismiss_release_notes(&mut self) {
        self.show_release_notes = false;
        if self.release_notes_line {
            // rever a linha grande não marca a versão como vista
            self.release_notes_line = false;
            return;
        }
        let _ = appdata::write_data_file(
            ".cgv-last-version",
            &update::fmt_version(update::APP_VERSION),
        );
    }


    fn start_next_queued_export(&mut self) {
        if self.export_queue.is_empty() {
            self.exporting = false;
            return;
        }
        let (project, opts) = self.export_queue.remove(0);
        let label = project.canvas_label();
        let (tx, rx) = std::sync::mpsc::channel();
        self.export_cancel = Arc::new(AtomicBool::new(false));
        render::spawn_export(project, opts, tx, self.export_cancel.clone());
        self.export_rx = Some(rx);
        self.exporting = true;
        self.export_started = Some(Instant::now());
        self.export_progress = (0, 0);
        self.status = format!(
            "fila de exportação: {label} ({} restante(s) depois)",
            self.export_queue.len()
        );
    }

    // ---------- GERAR ----------
    fn generate(&mut self, kind: u8) {
        if self.gen_rx.is_some() {
            self.status = "já estou gerando um clipe, espera aí".into();
            return;
        }
        let (w, h) = self.project.canvas_export_size(false);
        let text = self.gen_text.trim().to_string();
        let gen_visual = self.gen_visual;
        let audio_path = self
            .selected
            .filter(|&i| i < self.project.clips.len())
            .map(|i| self.project.clips[i].clone())
            .filter(|c| c.has_audio || c.kind == MediaKind::Audio)
            .map(|c| c.path);
        if kind == 3 && text.is_empty() {
            self.status = "escreve o texto ali no campo antes de gerar".into();
            return;
        }
        if kind == 4 && audio_path.is_none() {
            self.status = "seleciona um clipe com áudio pra gerar o visualizer".into();
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let r = match kind {
                1 => media::generate_background(w, h),
                2 => media::generate_countdown(w, h),
                3 => media::generate_text_clip(&text, w, h),
                _ => media::generate_visualizer(&audio_path.unwrap(), w, h, gen_visual),
            };
            let _ = tx.send(r);
        });
        self.gen_rx = Some(rx);
        self.gen_kind = kind;
        self.status = "gerando clipe...".into();
    }

    fn poll_gen(&mut self) {
        if let Some(rx) = &self.gen_rx {
            match rx.try_recv() {
                Ok(Ok(path)) => {
                    self.gen_rx = None;
                    if self.gen_kind == 3 {
                        // texto gerado nunca vai pra V1: V2 livre
                        // no playhead, senão V3, sem vínculo
                        match self.project.free_overlay_track(self.playhead, 4.0) {
                            Some(track) => {
                                let at = self.playhead;
                                self.add_files_at(vec![path], Some((at, track)));
                                self.status = format!(
                                    "texto gerado na {} no playhead",
                                    track_name(track)
                                );
                            }
                            None => {
                                self.status =
                                    "V2 e V3 ocupadas nesse trecho — move o playhead e gera de novo"
                                        .into();
                            }
                        }
                    } else {
                        self.add_files(vec![path]);
                        self.status = "clipe gerado e colocado na timeline".into();
                    }
                }
                Ok(Err(e)) => {
                    self.gen_rx = None;
                    self.status = e;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.gen_rx = None,
                Err(_) => {}
            }
        }
        if let Some(rx) = &self.beat_rx {
            match rx.try_recv() {
                Ok(Ok((beats, bpm, offset))) => {
                    self.beat_rx = None;
                    self.beat_markers = beats.iter().map(|b| b + offset).collect();
                    self.beat_bpm = bpm;
                    if let Some(target) = self.beat_pulse_target.take() {
                        self.apply_beat_pulse(target, bpm);
                    } else {
                        self.status = format!(
                            "{} batidas detectadas · ~{:.0} BPM — marcadores na régua",
                            self.beat_markers.len(),
                            bpm
                        );
                    }
                }
                Ok(Err(e)) => {
                    self.beat_rx = None;
                    self.beat_pulse_target = None;
                    self.status = e;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.beat_rx = None;
                    self.beat_pulse_target = None;
                }
                Err(_) => {}
            }
        }
    }


    // ---------- edição dinâmica (corta pausas/silêncios) ----------
    /// Clipe alvo: o selecionado com áudio, senão o primeiro da
    /// V1 com áudio.
    fn dyn_target(&self) -> Option<usize> {
        self.selected
            .filter(|&i| {
                i < self.project.clips.len()
                    && (self.project.clips[i].has_audio
                        || self.project.clips[i].kind == MediaKind::Audio
                        // vídeo com áudio desvinculado: analisa pelo
                        // arquivo e corta os dois juntos
                        || self.project.clips.iter().any(|c| {
                            c.id != self.project.clips[i].id
                                && c.path == self.project.clips[i].path
                                && (c.has_audio || c.kind == MediaKind::Audio)
                        }))
            })
            .or_else(|| {
                self.project
                    .clips
                    .iter()
                    .position(|c| c.track == 0 && c.has_audio)
            })
    }

    fn dyn_analyze(&mut self) {
        let Some(sel) = self.dyn_target() else {
            self.status = "seleciona um clipe com áudio pra Edição Dinâmica".into();
            return;
        };
        let clip = self.project.clips[sel].clone();
        if clip.reverse || clip.is_looping() {
            self.status = "Edição Dinâmica não corta clipe reverso ou em loop".into();
            return;
        }
        let (threshold, min_dur) = (if self.dyn_auto_threshold { None } else { Some(self.dyn_threshold_db) }, self.dyn_min_silence);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let r = media::detect_silences(
                &clip.path,
                clip.in_sec,
                clip.out_sec - clip.in_sec,
                threshold,
                min_dur * clip.speed,
            )
            .map(|(pauses, used_db)| {
                // fonte -> tempo local do clipe (timeline)
                let local: Vec<(f64, f64)> =
                    pauses.iter().map(|(a, b)| (a / clip.speed, b / clip.speed)).collect();
                (clip.id, local, used_db)
            });
            let _ = tx.send(r);
        });
        self.dyn_rx = Some(rx);
        self.dyn_analysis = None;
        self.status = "Edição Dinâmica: analisando o áudio...".into();
    }

    /// Trechos que saem de verdade: pausa menos a folga das pontas.
    fn dyn_cut_ranges(&self, pauses: &[(f64, f64)]) -> Vec<(f64, f64)> {
        pauses
            .iter()
            .map(|(a, b)| (a + self.dyn_padding, b - self.dyn_padding))
            .filter(|(a, b)| b - a > 0.05)
            .collect()
    }

    fn dyn_apply(&mut self) {
        let Some((clip_id, pauses)) = self.dyn_analysis.clone() else {
            return;
        };
        let Some(idx) = self.project.clips.iter().position(|c| c.id == clip_id) else {
            self.dyn_analysis = None;
            self.status = "o clipe analisado não está mais na timeline".into();
            return;
        };
        let ranges = self.dyn_cut_ranges(&pauses);
        if ranges.is_empty() {
            self.status = "nenhuma pausa sobra pra cortar com essa folga".into();
            return;
        }
        let removed_secs: f64 = ranges.iter().map(|(a, b)| b - a).sum();
        self.snapshot();
        let removed = self
            .project
            .remove_ranges_timeline(idx, &ranges, &mut self.next_id);
        if removed == 0 {
            self.undo.pop();
            self.status = "Edição Dinâmica não conseguiu cortar esse clipe".into();
            return;
        }
        self.dyn_analysis = None;
        self.selected = Some(idx);
        self.status = format!(
            "Edição Dinâmica: {removed} pausa(s) cortada(s), {removed_secs:.1}s fora — Ctrl+Z desfaz"
        );
        self.seek(self.playhead.min(self.project.total_duration()));
        self.start_preview();
        if self.playing {
            self.start_audio();
        }
    }

    // ---------- beat sync ----------
    fn detect_beats_selected(&mut self) {
        let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) else {
            self.status = "seleciona um clipe com áudio pra detectar as batidas".into();
            return;
        };
        self.detect_beats_of(sel);
    }

    fn detect_beats_of(&mut self, sel: usize) {
        let clip = self.project.clips[sel].clone();
        if !clip.has_audio && clip.kind != MediaKind::Audio {
            self.status = "esse clipe não tem áudio".into();
            return;
        }
        let offset = self.project.clip_start(sel);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let r = media::detect_beats(&clip.path, clip.in_sec, clip.loop_segment_len().unwrap_or(clip.out_sec - clip.in_sec))
                .map(|(beats, bpm)| {
                    let beats: Vec<f64> = beats.iter().map(|b| b / clip.speed).collect();
                    (beats, bpm * clip.speed, offset)
                });
            let _ = tx.send(r);
        });
        self.beat_rx = Some(rx);
        self.status = "detectando batidas...".into();
    }

    /// Preset "sincronizado na batida": keyframes de escala pulsando
    /// (zoom rápido no beat, volta ao normal logo depois).
    fn apply_beat_pulse(&mut self, target: usize, bpm: f64) {
        let Some(clip) = self.project.clips.get(target).cloned() else { return };
        let start = self.project.clip_start(target);
        let dur = clip.duration();
        let beats: Vec<f64> = self
            .beat_markers
            .iter()
            .map(|b| b - start)
            .filter(|b| *b >= 0.0 && *b < dur - 0.05)
            .take(240)
            .collect();
        if beats.is_empty() {
            self.status = "nenhuma batida caiu dentro do clipe de vídeo".into();
            return;
        }
        self.snapshot();
        let base = clip.transform_scale;
        let mut kfs: Vec<model::Keyframe> = Vec::new();
        let kf = |t: f64, scale: f32| model::Keyframe {
            t,
            scale,
            x: clip.transform_x,
            y: clip.transform_y,
            opacity: clip.opacity,
        };
        if beats[0] > 0.03 {
            kfs.push(kf(0.0, base));
        }
        for (n, &b) in beats.iter().enumerate() {
            let next = beats.get(n + 1).copied().unwrap_or(dur);
            let back = (b + ((next - b) * 0.45).min(0.18)).min(dur);
            kfs.push(kf(b, base * 1.12));
            if back > b + 0.02 {
                kfs.push(kf(back, base));
            }
        }
        let count = beats.len();
        self.project.clips[target].keyframes = kfs;
        self.selected = Some(target);
        self.status = format!(
            "sincronizado na batida: {count} pulso(s) de zoom em \"{}\" · ~{bpm:.0} BPM",
            clip.name
        );
        self.seek(self.playhead);
    }

    fn beat_preset_sync(&mut self) {
        // música: a escolhida no seletor, ou o primeiro clipe com áudio
        let music = self
            .beat_music_clip
            .filter(|&i| i < self.project.clips.len() && self.project.clips[i].has_audio)
            .or_else(|| self.project.clips.iter().position(|c| c.has_audio));
        let Some(music) = music else {
            self.status = "nenhum clipe com áudio pra usar de música".into();
            return;
        };
        // alvo: vídeo selecionado (V1/V2/V3), senão o primeiro da V1
        let target = self
            .selected
            .filter(|&i| i < self.project.clips.len() && (self.project.clips[i].track == 0 || model::is_overlay_video_track(self.project.clips[i].track)))
            .or_else(|| self.project.clips.iter().position(|c| c.track == 0));
        let Some(target) = target else {
            self.status = "nenhum clipe de vídeo pra pulsar".into();
            return;
        };
        if self.selected != Some(target) {
            self.status = format!(
                "sem vídeo selecionado — vou pulsar o primeiro da V1 (\"{}\")",
                self.project.clips[target].name
            );
        }
        self.beat_pulse_target = Some(target);
        self.detect_beats_of(music);
    }

    fn cut_at_beats(&mut self) {
        if self.beat_markers.is_empty() {
            self.status = "detecta as batidas primeiro (aba Áudio)".into();
            return;
        }
        self.snapshot();
        let mut cuts = 0;
        // do fim pro começo pra não bagunçar os tempos
        let mut markers = self.beat_markers.clone();
        markers.sort_by(|a, b| b.partial_cmp(a).unwrap());
        for t in markers {
            let id = self.next_id;
            if self.project.split_at(t, id).is_some() {
                self.next_id += 1;
                cuts += 1;
            }
        }
        if cuts == 0 {
            self.undo.pop();
            self.status = "nenhuma batida caiu no meio de um clipe da V1".into();
        } else {
            self.status = format!("cortado em {cuts} batida(s) ✂");
            self.seek(self.playhead);
        }
    }

    // ---------- presets do usuário ----------
    fn save_user_preset(&mut self) {
        let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) else {
            self.status = "seleciona um clipe pra salvar a pilha dele como preset".into();
            return;
        };
        let name = self.preset_name.trim().to_string();
        if name.is_empty() {
            self.status = "dá um nome pro preset ali no campo".into();
            return;
        }
        let effects = self.project.clips[sel].effects.clone();
        if effects.is_empty() {
            self.status = "esse clipe não tem efeito pra salvar".into();
            return;
        }
        self.user_presets.retain(|p| p.name != name);
        self.user_presets.push(UserPreset { name: name.clone(), effects });
        save_user_presets(&self.user_presets);
        self.preset_name.clear();
        self.status = format!("preset \"{name}\" salvo");
    }

    fn apply_user_preset(&mut self, idx: usize) {
        let Some(preset) = self.user_presets.get(idx).cloned() else { return };
        if let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) {
            self.snapshot();
            self.project.clips[sel].effects = preset.effects;
            self.status = format!("preset {} aplicado", preset.name);
        } else {
            self.demo_effects = preset.effects;
            self.status = format!("preset {} escolhido pro primeiro clipe", preset.name);
        }
    }

    /// Reinicia como usuário comum: salva o autosave antes (o
    /// projeto volta pela oferta de restauração), limpa a flag
    /// RUNASADMIN e relança pelo Explorer. Só fecha se o relançamento
    /// disparou; se falhar, avisa e continua aberto.
    fn restart_unelevated(&mut self) {
        if !self.project.clips.is_empty() {
            if let Ok(text) = serde_json::to_string(&self.project) {
                let _ = appdata::write_data_file(".cgv-autosave.json", &text);
            }
        }
        let exe = std::env::current_exe()
            .unwrap_or_else(|_| PathBuf::from("cybergrunge-video.exe"));
        match elevation::relaunch_unelevated(&exe) {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                self.drop_alert = Some(format!(
                    "{e}\n\nFecha o app e abre ele normal (sem botão direito >                      executar como administrador). Se a caixinha \"Executar este                      programa como administrador\" estiver marcada nas propriedades                      do .exe/atalho, desmarca ela."
                ));
            }
        }
    }

    // ---------- autosave + versões ----------
    fn autosave_tick(&mut self) {
        if self.project.clips.is_empty() || self.autosave_last.elapsed() < Duration::from_secs(60) {
            return;
        }
        self.autosave_last = Instant::now();
        if let Ok(text) = serde_json::to_string(&self.project) {
            let _ = appdata::write_data_file(".cgv-autosave.json", &text);
            save_version_snapshot(&text);
        }
    }

    fn restore_project(&mut self, project: Project, msg: &str) {
        self.snapshot();
        self.project = project;
        self.next_id = self.project.clips.iter().map(|c| c.id).max().unwrap_or(0) + 1;
        self.selected = if self.project.clips.is_empty() { None } else { Some(0) };
        let clips = self.project.clips.clone();
        for c in &clips {
            self.spawn_thumb(c);
        }
        self.show_start = false;
        self.seek(0.0);
        self.status = msg.into();
    }

    fn autosave_window(&mut self, ctx: &egui::Context) {
        if self.autosave_offer.is_none() || !self.project.clips.is_empty() {
            return;
        }
        egui::Window::new("Autosave encontrado")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                let n = self.autosave_offer.as_ref().map(|p| p.clips.len()).unwrap_or(0);
                ui.label(format!(
                    "Tem um projeto salvo automaticamente com {n} clipe(s). Restaurar?"
                ));
                ui.horizontal(|ui| {
                    if ui.button("Restaurar").clicked() {
                        if let Some(p) = self.autosave_offer.take() {
                            self.restore_project(p, "projeto restaurado do autosave");
                        }
                    }
                    if ui.button("Descartar").clicked() {
                        self.autosave_offer = None;
                        appdata::remove_data_file(".cgv-autosave.json");
                    }
                });
            });
    }

    fn versions_window(&mut self, ctx: &egui::Context) {
        if !self.versions_open {
            return;
        }
        let mut open = true;
        egui::Window::new("Versões anteriores")
            .open(&mut open)
            .collapsible(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_min_width(340.0);
                let versions = list_versions();
                if versions.is_empty() {
                    ui.label("nenhuma versão guardada ainda — o autosave cria a cada minuto");
                }
                let mut restore: Option<PathBuf> = None;
                for (label, path) in versions {
                    ui.horizontal(|ui| {
                        ui.label(label);
                        if ui.button("Restaurar").clicked() {
                            restore = Some(path);
                        }
                    });
                }
                if let Some(path) = restore {
                    if let Ok(text) = std::fs::read_to_string(&path) {
                        if let Ok(project) = serde_json::from_str::<Project>(&text) {
                            self.restore_project(project, "versão anterior restaurada");
                            self.versions_open = false;
                        }
                    }
                }
            });
        self.versions_open = open;
    }

    fn snapshot(&mut self) {
        self.undo.push(self.project.clone());
        if self.undo.len() > 30 {
            self.undo.remove(0);
        }
    }

    fn spawn_thumb(&self, clip: &Clip) {
        let tx = self.thumb_tx.clone();
        let clip = clip.clone();
        let id = clip.id;
        std::thread::spawn(move || {
            if let Some(frame) = media::thumbnail(&clip) {
                let _ = tx.send((id, frame));
            }
        });
    }

    fn add_files(&mut self, paths: Vec<PathBuf>) {
        self.add_files_at(paths, None);
    }

    /// Aviso visível (janela) + status: arquivo que não entrou
    /// nunca some em silêncio, sempre com o motivo.
    fn alert_import(&mut self, msg: String) {
        self.status = msg.lines().next().unwrap_or("").to_string();
        self.drop_alert = Some(msg);
    }

    /// Abre um projeto .cgv solto na janela (em vez de tentar
    /// importar como mídia e falhar).
    fn open_project_file(&mut self, path: &Path) -> Result<(), String> {
        let text = std::fs::read_to_string(path).map_err(|e| {
            format!(
                "não consegui abrir o projeto {}: {e}",
                path.file_name().unwrap_or_default().to_string_lossy()
            )
        })?;
        let project: Project = serde_json::from_str(&text).map_err(|e| {
            format!(
                "{} não é um projeto .cgv válido: {e}",
                path.file_name().unwrap_or_default().to_string_lossy()
            )
        })?;
        self.snapshot();
        self.project = project;
        self.next_id = self.project.clips.iter().map(|c| c.id).max().unwrap_or(0) + 1;
        self.selected = if self.project.clips.is_empty() { None } else { Some(0) };
        self.extra_selected.clear();
        let clips = self.project.clips.clone();
        for c in &clips {
            self.spawn_thumb(c);
        }
        self.show_start = false;
        self.seek(0.0);
        self.status = format!(
            "projeto aberto: {}",
            path.file_name().unwrap_or_default().to_string_lossy()
        );
        Ok(())
    }

    /// Adiciona mídia; com `at = (tempo, trilha)` (botão direito
    /// ou soltar arquivo em cima da timeline), o clipe nasce
    /// naquele ponto/trilha: V2/V3/A2/A3 no tempo soltado, V1
    /// inserido na sequência naquele tempo. Sem `at` (soltou em
    /// qualquer outro lugar da janela), fim da V1 — previsível.
    /// Pasta solta expande pras mídias de dentro; .cgv abre o
    /// projeto; o que não entrar vira aviso visível com motivo.
    fn add_files_at(&mut self, paths: Vec<PathBuf>, at: Option<(f64, u8)>) {
        if paths.is_empty() {
            self.alert_import("nenhum arquivo chegou — arrasta de novo, da pasta do arquivo".into());
            return;
        }
        // projeto .cgv solto sozinho abre o projeto
        if paths.len() == 1 && media::normalized_ext(&paths[0]) == "cgv" {
            if let Err(e) = self.open_project_file(&paths[0]) {
                self.alert_import(e);
            }
            return;
        }
        // expande pastas (ordenado, profundidade limitada) e
        // tira duplicado exato do mesmo drop (navegador às vezes
        // entrega o mesmo arquivo duas vezes)
        let mut files: Vec<PathBuf> = Vec::new();
        let mut errors: Vec<String> = Vec::new();
        for path in paths {
            if path.is_dir() {
                let found = collect_media_files(&path, 3);
                if found.is_empty() {
                    errors.push(format!(
                        "a pasta {} não tem vídeo, imagem, GIF nem áudio dentro",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ));
                } else {
                    files.extend(found);
                }
            } else if media::normalized_ext(&path) == "cgv" {
                errors.push(format!(
                    "{} é projeto: solta ele sozinho pra abrir",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ));
            } else if !files.contains(&path) {
                files.push(path);
            }
        }
        if files.is_empty() {
            if !errors.is_empty() {
                self.alert_import(errors.join("\n"));
            }
            return;
        }
        if !self.ffmpeg_ok {
            // pode ter baixado o FFmpeg depois de abrir: confere
            // de novo antes de recusar a importação
            self.ffmpeg_ok =
                media::tool_available("ffmpeg") && media::tool_available("ffprobe");
        }
        if !self.ffmpeg_ok {
            self.alert_import(
                "sem FFmpeg não dá pra importar — clica em Baixar FFmpeg ali em cima e arrasta de novo"
                    .into(),
            );
            return;
        }
        let mut first_new: Option<usize> = None;
        let mut added = 0;
        let mut insert_at = at.map(|(t, _)| t.max(0.0)).unwrap_or(0.0);
        for path in files {
            match media::probe(&path) {
                Ok(info) => {
                    if added == 0 {
                        self.snapshot();
                    }
                    let mut clip = Clip::new(
                        self.next_id,
                        path,
                        info.kind,
                        info.duration,
                        info.width,
                        info.height,
                        info.has_audio,
                    );
                    self.next_id += 1;
                    clip.has_alpha = info.has_alpha;
                    clip.video_codec = info.codec.clone();
                    if info.has_alpha {
                        // transparente não corta pra preencher:
                        // ajusta inteiro, o resto é alpha
                        clip.fit = FitMode::Fit;
                    }
                    if self.project.clips.is_empty() && !self.demo_effects.is_empty() {
                        clip.effects = self.demo_effects.clone();
                    }
                    self.spawn_thumb(&clip);
                    // vídeo/imagem solto numa faixa de áudio cai
                    // na V1 naquele tempo (na A2 ele sumiria);
                    // áudio em faixa V vira visualizer, como sempre
                    let at = match at {
                        Some((t, track)) if model::is_extra_audio_track(track) && info.kind != MediaKind::Audio => {
                            Some((t, 0))
                        }
                        other => other,
                    };
                    let idx = match at {
                        Some((_, track)) if track > 0 => {
                            clip.track = track;
                            clip.link_id = 0;
                            clip.group = 0;
                            clip.start_time = insert_at;
                            insert_at += clip.duration();
                            self.project.clips.push(clip);
                            self.project.clips.len() - 1
                        }
                        Some((t, _)) => {
                            // V1: insere na sequência no tempo
                            // soltado (antes do primeiro clipe da
                            // base que começa depois dele)
                            let mut pos = self.project.clips.len();
                            for (i, c) in self.project.clips.iter().enumerate() {
                                if c.track != 0 {
                                    continue;
                                }
                                if self.project.clip_start(i) + c.duration() > t + 0.001 {
                                    pos = i;
                                    break;
                                }
                            }
                            self.project.clips.insert(pos, clip);
                            pos
                        }
                        None => {
                            self.project.clips.push(clip);
                            self.project.clips.len() - 1
                        }
                    };
                    if first_new.is_none() {
                        first_new = Some(idx);
                    }
                    added += 1;
                }
                Err(e) => errors.push(e),
            }
        }
        if added > 0 {
            let first_new = first_new.unwrap_or(0);
            self.selected = Some(first_new);
            self.show_start = false;
            let start = self.project.clip_start(first_new);
            self.seek(start);
            self.status = format!("{added} clipe(s) na timeline — escolhe um preset ou empilha efeito →");
        }
        if !errors.is_empty() {
            let head = if added > 0 {
                format!("{added} clipe(s) entraram, mas {} não:\n", errors.len())
            } else {
                String::new()
            };
            self.alert_import(format!("{head}{}", errors.join("\n")));
        }
    }

    /// Aplica a transição na junção do clipe `idx` (o que entra),
    /// com a duração do painel, e busca o meio da transição pra
    /// prévia mostrar ela acontecendo na hora. Devolve false (com
    /// status explicando) se não há junção ali.
    fn apply_join_transition(&mut self, idx: usize, kind: Transition) -> bool {
        self.snapshot();
        if !self.project.set_join_transition(idx, kind, self.join_dur) {
            self.undo.pop();
            self.status =
                "transição é no início ou entre dois clipes da V1 — solta/clica na timeline".into();
            return false;
        }
        self.selected = Some(idx);
        self.extra_selected.clear();
        let is_first = self.project.prev_base_clip(idx).is_none();
        let start = self.project.clip_start(idx);
        if kind == Transition::None {
            self.seek(start);
            self.status = "transição removida — corte seco".into();
        } else {
            // meio da transição: a prévia já mostra ela acontecendo
            self.seek(start + self.join_dur * 0.5);
            self.status = if is_first {
                format!(
                    "transição {} de {:.1}s no início — play pra ver",
                    kind.label(),
                    self.join_dur
                )
            } else {
                format!(
                    "transição {} de {:.1}s na junção — play pra ver",
                    kind.label(),
                    self.join_dur
                )
            };
        }
        true
    }

    /// Gerador de texto clicado: NÃO aplica no clipe selecionado —
    /// cria um clipe de texto novo de 4s no playhead, na próxima
    /// trilha V livre (V2, senão V3), transparente ou com fundo
    /// conforme o toggle (Brat sempre verde). O clipe novo fica
    /// selecionado pra editar o texto aqui no painel.
    fn create_text_clip(&mut self, preset: TextPreset) {
        let start = self.playhead;
        // um clipe por ação: clique repetido no mesmo gerador,
        // no mesmo playhead, em menos de 1s não gera outro —
        // era isso que enchia a playlist de textos infinitos
        // quando ele clicava tentando ver o preview
        if let Some((p, at, when)) = self.last_text_create {
            if p == preset && (at - start).abs() < 0.01 && when.elapsed() < Duration::from_secs(1) {
                self.status =
                    "clipe de texto já criado aqui — passa o mouse pra preview, clica uma vez pra criar".into();
                return;
            }
        }
        // já existe clipe desse gerador cobrindo o playhead e
        // selecionado: clicar de novo só mantém ele
        if let Some(i) = self.selected.filter(|&i| i < self.project.clips.len()) {
            let c = &self.project.clips[i];
            if c.kind == MediaKind::Text
                && c.text_preset == preset
                && start >= c.start_time
                && start < c.start_time + c.duration()
            {
                self.status =
                    "esse gerador já tá criado e selecionado aqui — edita o texto no painel".into();
                return;
            }
        }
        let Some(track) = self.project.free_overlay_track(start, 4.0) else {
            self.status =
                "V2 e V3 ocupadas nesse trecho — move o playhead ou libera uma trilha".into();
            return;
        };
        self.snapshot();
        let clip = Clip::new_text(
            self.next_id,
            preset,
            track,
            start,
            self.text_transparent_next,
        );
        self.next_id += 1;
        self.spawn_thumb(&clip);
        self.project.clips.push(clip);
        self.last_text_create = Some((preset, start, Instant::now()));
        self.selected = Some(self.project.clips.len() - 1);
        self.extra_selected.clear();
        self.text_preset_preview = None;
        self.last_sig.clear();
        self.status = format!(
            "clipe de texto {} criado na {} no playhead — escreve nele aqui no painel TEXTO",
            preset.label(),
            track_name(track)
        );
    }

    /// Abre a janela do Brat: sem índice gera clipe novo, com
    /// índice edita o clipe Brat selecionado (carrega os valores
    /// dele pros campos da janela; Cancelar não mexe no clipe).
    fn open_brat_window(&mut self, edit: Option<usize>) {
        if let Some(i) = edit {
            let Some(clip) = self.project.clips.get(i) else { return };
            self.gen_brat_text = clip.text.clone();
            self.gen_brat_mode = clip.brat_mode;
            self.gen_brat_curve = clip.brat_curve.clone();
            self.gen_brat_duration = (clip.out_sec - clip.in_sec).max(1.0);
            self.gen_brat_dur_auto = false;
        }
        self.brat_edit = edit;
        self.brat_open = true;
    }

    /// Aplica a janela do Brat num clipe já criado.
    fn apply_brat_edit(&mut self, i: usize) {
        if i >= self.project.clips.len() {
            return;
        }
        self.snapshot();
        let text = self.gen_brat_text.trim().to_string();
        let clip = &mut self.project.clips[i];
        clip.text = if text.is_empty() { "brat".into() } else { text };
        clip.brat_mode = self.gen_brat_mode;
        clip.brat_curve = self.gen_brat_curve.clone();
        clip.out_sec = clip.in_sec + self.gen_brat_duration.clamp(1.0, 60.0);
        let clip = self.project.clips[i].clone();
        self.spawn_thumb(&clip);
        self.last_sig.clear();
        self.status = "Brat atualizado".into();
    }

    /// Gerador Brat (GERAR): clipe de texto verde com as palavras
    /// surgindo uma a uma. Nunca vai pra V1: próxima V livre no
    /// playhead (V2, depois V3), mesmo com a base vazia.
    /// Duração pelo nº de palavras (~2 por segundo), ajustável
    /// pelas bordas como clipe normal.
    fn create_brat_clip(&mut self) {
        let text = self.gen_brat_text.trim().to_string();
        let text = if text.is_empty() { "brat".to_string() } else { text };
        let words = text.split_whitespace().count().max(1);
        let dur = if self.gen_brat_dur_auto {
            (words as f64 * 0.5).clamp(2.0, 15.0)
        } else {
            self.gen_brat_duration.clamp(1.0, 60.0)
        };
        let (track, start) = match self.project.free_overlay_track(self.playhead, dur) {
            Some(track) => (track, self.playhead),
            None => {
                self.status =
                    "V2 e V3 ocupadas nesse trecho — move o playhead ou libera uma trilha"
                        .into();
                return;
            }
        };
        self.snapshot();
        let mut clip = Clip::new_text(self.next_id, TextPreset::Brat, track, start, false);
        self.next_id += 1;
        clip.text = text;
        clip.out_sec = dur;
        clip.brat_mode = self.gen_brat_mode;
        clip.brat_curve = self.gen_brat_curve.clone();
        self.spawn_thumb(&clip);
        self.project.clips.push(clip);
        self.selected = Some(self.project.clips.len() - 1);
        self.extra_selected.clear();
        self.last_sig.clear();
        self.seek(start);
        self.status = format!(
            "Brat criado na {} — palavras surgindo uma a uma, play pra ver",
            track_name(track)
        );
    }

    /// Liga o stream da mídia de fundo do Chroma Key de um clipe
    /// (chave própria nos mapas de overlay: id com bit alto).
    fn start_chroma_bg_preview(&mut self, clip: &Clip, local: f64, timeline_start: f64, w: u32, h: u32) {
        let Some(bg) = clip.chroma_bg_clip() else { return };
        let key = bg.id;
        let preview = self
            .overlay_previews
            .entry(key)
            .or_insert_with(media::spawn_preview);
        let gen = self.overlay_gens.entry(key).or_insert(0);
        *gen += 1;
        let gen = *gen;
        let source_start = bg.source_time_at(local);
        let _ = preview.cmd_tx.send(PreviewCmd::Start {
            gen,
            clip: bg,
            source_start,
            local_start: local,
            timeline_start,
            w,
            h,
            playing: self.playing,
        });
    }

    fn seek(&mut self, t: f64) {
        self.fx_state.reset();
        self.fx_state_before.reset();
        self.fx_last_t = -1.0;
        self.fx_time_offset = 0.0;
        let total = self.project.total_duration();
        self.playhead = t.clamp(0.0, total.max(0.0));
        self.last_seek_at = Instant::now();
        self.start_preview();
        if self.playing {
            self.start_audio();
        }
    }

    fn start_preview(&mut self) {
        let Some((idx, start, local)) = self.project.clip_at(self.playhead) else {
            return;
        };
        let clip = self.project.clips[idx].clone();
        let (w, h) = self.project.canvas_preview_size();
        self.preview_clip = Some(idx);
        self.preview_gen += 1;
        let gen = self.preview_gen;
        // com loop o tempo na fonte dá wrap no trecho que repete;
        // reverso tocando continua aproximação (frame parado é exato)
        let source_start = clip.source_time_at(local);
        let _ = self.preview.cmd_tx.send(PreviewCmd::Start {
            gen,
            clip: clip.clone(),
            source_start,
            local_start: local,
            timeline_start: start,
            w,
            h,
            playing: self.playing,
        });
        self.start_chroma_bg_preview(&clip, local, start, w, h);
        // camadas V2/V3: stream próprio pra não congelar
        for idx in self.project.overlays_at(self.playhead) {
            let oclip = self.project.clips[idx].clone();
            let olocal = (self.playhead - oclip.start_time).max(0.0);
            let osource = oclip.source_time_at(olocal);
            let preview = self
                .overlay_previews
                .entry(oclip.id)
                .or_insert_with(media::spawn_preview);
            let ogen = self.overlay_gens.entry(oclip.id).or_insert(0);
            *ogen += 1;
            let ogen = *ogen;
            let _ = preview.cmd_tx.send(PreviewCmd::Start {
                gen: ogen,
                clip: oclip.clone(),
                source_start: osource,
                local_start: olocal,
                timeline_start: oclip.start_time,
                w,
                h,
                playing: self.playing,
            });
            self.start_chroma_bg_preview(&oclip, olocal, oclip.start_time, w, h);
        }
    }

    fn stop_all_audio(&mut self) {
        self.audio.stop();
        self.audio_clip = None;
        self.audio_segment = None;
        for (_, mut a) in self.extra_audio.drain() {
            a.stop();
        }
        self.extra_audio_segments.clear();
    }

    /// Liga os ffplay das trilhas extras ativas no playhead e desliga
    /// os que saíram (clipe que entra no meio começa no ponto certo).
    fn sync_extra_audio(&mut self) {
        if !self.audio_on || !self.playing || !self.ffplay_ok || self.play_rate <= 0.0 {
            for (_, mut a) in self.extra_audio.drain() {
                a.stop();
            }
            self.extra_audio_segments.clear();
            return;
        }
        let active = self.project.extra_audio_at(self.playhead);
        let mut active_ids: Vec<u64> =
            active.iter().map(|&i| self.project.clips[i].id).collect();
        // clipe da base saindo no overlap (fade out) fica vivo
        // até a região sobreposta acabar
        if let Some((idx, _, local)) = self.project.clip_at(self.playhead) {
            let ov = self.project.overlap_of(idx);
            if ov > 0.01 && local < ov {
                if let Some(prev) = self.project.prev_base_clip(idx) {
                    active_ids.push(self.project.clips[prev].id);
                }
            }
        }
        let stale: Vec<u64> = self
            .extra_audio
            .keys()
            .filter(|id| !active_ids.contains(id))
            .cloned()
            .collect();
        for id in stale {
            if let Some(mut a) = self.extra_audio.remove(&id) {
                a.stop();
            }
            self.extra_audio_segments.remove(&id);
        }
        for i in active {
            let clip = self.project.clips[i].clone();
            let local = (self.playhead - clip.start_time).max(0.0);
            let key = audio_segment_key(&clip, self.play_rate);
            if let Some(player) = self.extra_audio.get_mut(&clip.id) {
                let same_segment = self
                    .extra_audio_segments
                    .get(&clip.id)
                    .map(|(k, _)| *k == key)
                    .unwrap_or(false);
                // mesmo pedaço tocando: mantém. Pedaço novo na
                // emenda (ou ffplay que morreu cedo) religa no
                // ponto atual da timeline, nunca no começo.
                let remaining = clip.duration() - local;
                let died_early = !player.is_running()
                    && remaining > 0.35
                    && clip.volume > 0.01
                    && self
                        .extra_audio_segments
                        .get(&clip.id)
                        .map(|(_, at)| at.elapsed() > Duration::from_millis(700))
                        .unwrap_or(true);
                if same_segment && !died_early {
                    continue;
                }
                player.stop();
            }
            let source_start = clip.source_time_at(local);
            let mut player = AudioPreview::new();
            // overlap na mesma trilha: fade cruzado na prévia
            let (fi, fo) = crate::render::same_track_overlap_fades(&self.project, i);
            let rate = self.play_rate.max(0.05);
            let fade_in_left = (fi - local).max(0.0) / rate;
            let fade_out_start = (clip.duration() - fo - local).max(0.0) / rate;
            if clip.loop_active() {
                player.play_looping(
                    &clip.path,
                    clip.in_sec,
                    clip.source_duration,
                    source_start,
                    (clip.duration() - local).max(0.0) * clip.speed,
                    clip.speed * rate,
                    clip.volume,
                    clip.pitch_follow,
                );
            } else {
                player.play_with_fades(
                    &clip.path,
                    source_start,
                    (clip.out_sec - source_start).max(0.0),
                    clip.speed * rate,
                    clip.volume,
                    clip.pitch_follow,
                    fade_in_left,
                    fade_out_start,
                    if fo > 0.01 { fo / rate } else { 0.0 },
                );
            }
            self.extra_audio.insert(clip.id, player);
            self.extra_audio_segments
                .insert(clip.id, (key, Instant::now()));
        }
    }

    fn start_audio(&mut self) {
        self.stop_all_audio();
        // ré (J) não toca áudio pra frente em pedacinhos
        if !self.audio_on || !self.playing || !self.ffplay_ok || self.play_rate <= 0.0 {
            return;
        }
        let rate = self.play_rate.max(0.05);
        if let Some((idx, _start, local)) = self.project.clip_at(self.playhead) {
            // overlap estilo FL: quem entra sobe de volume e quem
            // sai continua tocando descendo (crossfade de verdade)
            let ov = self.project.overlap_of(idx);
            let in_overlap = ov > 0.01 && local < ov;
            if in_overlap {
                if let Some(prev_idx) = self.project.prev_base_clip(idx) {
                    let prev = self.project.clips[prev_idx].clone();
                    if prev.has_audio && !prev.reverse && !prev.muted {
                        let prev_local = prev.duration() - ov + local;
                        let prev_source = prev.source_time_at(prev_local);
                        let mut player = AudioPreview::new();
                        player.play_with_fades(
                            &prev.path,
                            prev_source,
                            (prev.out_sec - prev_source).max(0.0),
                            prev.speed * rate,
                            prev.volume,
                            prev.pitch_follow,
                            0.0,
                            0.0,
                            (ov - local) / rate,
                        );
                        self.extra_audio.insert(prev.id, player);
                    }
                }
            }
            let clip = &self.project.clips[idx];
            if clip.has_audio && !clip.reverse && !clip.muted {
                let source_start = clip.source_time_at(local);
                if clip.loop_active() {
                    self.audio.play_looping(
                        &clip.path,
                        clip.in_sec,
                        clip.source_duration,
                        source_start,
                        (clip.duration() - local).max(0.0) * clip.speed,
                        clip.speed * rate,
                        clip.volume,
                        clip.pitch_follow,
                    );
                } else {
                    self.audio.play_with_fades(
                        &clip.path,
                        source_start,
                        clip.out_sec - source_start,
                        clip.speed * rate,
                        clip.volume,
                        clip.pitch_follow,
                        if in_overlap { (ov - local) / rate } else { 0.0 },
                        0.0,
                        0.0,
                    );
                }
                self.audio_clip = Some(idx);
                self.audio_segment = Some(audio_segment_key(clip, self.play_rate));
                self.audio_started_at = Instant::now();
            }
        }
        // A2/A3 (e V2/V3 com áudio) tocam junto da base
        self.sync_extra_audio();
    }

    fn toggle_play(&mut self) {
        if self.project.clips.is_empty() {
            self.demo_playing = !self.demo_playing;
            return;
        }
        if self.playing {
            self.playing = false;
            self.stop_all_audio();
            self.start_preview(); // congela no frame atual
        } else {
            if self.playhead >= self.project.total_duration() - 0.05 {
                self.playhead = 0.0;
                self.fx_state.reset();
                self.fx_state_before.reset();
                self.fx_last_t = -1.0;
                self.fx_time_offset = 0.0;
            }
            self.playing = true;
            self.last_tick = Instant::now();
            self.start_preview();
            self.start_audio();
        }
    }

    fn tick(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let dt = (now - self.last_tick).as_secs_f64().min(0.1);
        self.last_tick = now;

        if self.project.clips.is_empty() {
            if self.demo_playing {
                self.demo_t += dt;
            }
            ctx.request_repaint_after(Duration::from_millis(33));
            return;
        }
        if let Some(t) = self.pending_seek {
            if self.last_seek_at.elapsed() > Duration::from_millis(120) {
                self.pending_seek = None;
                self.seek(t);
            }
        }
        if self.playing {
            self.playhead += dt * self.play_rate;
            if self.play_rate < 0.0 {
                if self.playhead <= 0.0 {
                    self.playhead = 0.0;
                    self.playing = false;
                    self.play_rate = 1.0;
                    self.seek(0.0);
                    ctx.request_repaint_after(Duration::from_millis(16));
                    return;
                }
                if self.last_seek_at.elapsed() > Duration::from_millis(200) {
                    let t = self.playhead;
                    self.seek(t);
                }
                ctx.request_repaint_after(Duration::from_millis(16));
                return;
            }
            let total = self.project.total_duration();
            if self.playhead >= total {
                if self.loop_playback && total > 0.0 {
                    // Loop suave: carrega o overshoot (não descarta o
                    // pedaço que passou do fim), NÃO reseta o estado
                    // dos efeitos — histórico do Gross Beat/eco e a
                    // fase atravessam a emenda via fx_time_offset —
                    // e reinicia preview/áudio uma vez só, já na
                    // posição certa. Frames velhos da fila são
                    // descartados pela geração do stream.
                    let (wrapped, loops) = loop_wrap(self.playhead, total);
                    self.playhead = wrapped;
                    self.fx_time_offset += total * loops as f64;
                    self.overlay_cache.clear();
                    self.start_preview();
                    self.start_audio();
                } else {
                    self.playhead = total;
                    self.playing = false;
                    self.stop_all_audio();
                    self.seek(total - 0.04);
                    self.status = "fim — aperta play pra ver de novo".into();
                }
            } else if let Some((idx, _, local)) = self.project.clip_at(self.playhead) {
                let clip = &self.project.clips[idx];
                let want_segment = if clip.has_audio && !clip.reverse && !clip.muted {
                    Some(audio_segment_key(clip, self.play_rate))
                } else {
                    None
                };
                // Emenda do corte: o pedaço novo tem in/out novos.
                // Religar pelo segmento (não só pelo índice da
                // prévia, que pode ter sido atualizado sem áudio)
                // garante que cada trecho toca no seu tempo.
                let segment_changed = self.audio_on
                    && self.ffplay_ok
                    && self.play_rate > 0.0
                    && self.audio_segment != want_segment;
                let died_early = self.audio_on
                    && self.ffplay_ok
                    && self.play_rate > 0.0
                    && want_segment.is_some()
                    && clip.volume > 0.01
                    && clip.duration() - local > 0.35
                    && !self.audio.is_running()
                    && self.audio_started_at.elapsed() > Duration::from_millis(700);
                if self.preview_clip != Some(idx) {
                    self.start_preview();
                    self.start_audio();
                } else if segment_changed || died_early {
                    self.start_audio();
                }
                // camada que entra no meio: liga o stream dela;
                // camada que saiu: desliga pra poder religar depois
                let mut active: Vec<u64> = self
                    .project
                    .overlays_at(self.playhead)
                    .iter()
                    .map(|&i| self.project.clips[i].id)
                    .collect();
                // streams de fundo do chroma (base + overlays)
                // também estão ativos: não desligar como stale
                if let Some((bidx, _, _)) = self.project.clip_at(self.playhead) {
                    if let Some(bg) = self.project.clips[bidx].chroma_bg_clip() {
                        active.push(bg.id);
                    }
                }
                for &i in &self.project.overlays_at(self.playhead) {
                    if let Some(bg) = self.project.clips[i].chroma_bg_clip() {
                        active.push(bg.id);
                    }
                }
                let stale: Vec<u64> = self
                    .overlay_previews
                    .keys()
                    .filter(|id| !active.contains(id))
                    .cloned()
                    .collect();
                for id in stale {
                    if let Some(p) = self.overlay_previews.remove(&id) {
                        let _ = p.cmd_tx.send(PreviewCmd::Stop);
                    }
                    self.overlay_cache.remove(&id);
                }
                if active.iter().any(|id| !self.overlay_previews.contains_key(id)) {
                    self.start_preview();
                }
                self.sync_extra_audio();
            }
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    fn poll_channels(&mut self, ctx: &egui::Context) {
        self.poll_device_scan(ctx);
        if let Some(rx) = &self.dyn_rx {
            match rx.try_recv() {
                Ok(Ok((clip_id, pauses, used_db))) => {
                    self.dyn_rx = None;
                    self.dyn_auto_value = Some(used_db);
                    let n = pauses.len();
                    self.dyn_analysis = Some((clip_id, pauses));
                    self.status = if n == 0 {
                        "Edição Dinâmica: nenhuma pausa longa achada nesse clipe".into()
                    } else {
                        format!("Edição Dinâmica: {n} pausa(s) achada(s) — confere e aplica")
                    };
                }
                Ok(Err(e)) => {
                    self.dyn_rx = None;
                    self.status = e;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.dyn_rx = None;
                }
                Err(_) => {}
            }
        }
        // frames da prévia: fica só com o mais recente
        let mut latest = None;
        while let Ok(f) = self.preview.frame_rx.try_recv() {
            if f.gen == self.preview_gen {
                latest = Some(f);
            }
        }
        if let Some(f) = latest {
            self.raw_frame = Some((f.clip_id, f.timeline_t, f.local_t, f.frame));
            self.last_sig.clear();
        }
        while let Ok((id, frame)) = self.thumb_rx.try_recv() {
            let img = egui::ColorImage::from_rgba_unmultiplied(
                [frame.w as usize, frame.h as usize],
                &frame.data,
            );
            let tex = ctx.load_texture(format!("thumb{id}"), img, egui::TextureOptions::LINEAR);
            self.thumbs.insert(id, tex);
        }
        if let Some(rx) = self.setup_rx.take() {
            let mut finished = false;
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    SetupMsg::Status(s) => self.setup_status = s,
                    SetupMsg::Done(Ok(())) => {
                        self.ffmpeg_ok = media::tool_available("ffmpeg")
                            && media::tool_available("ffprobe");
                        self.ffplay_ok = media::tool_available("ffplay");
                        self.setup_status = "FFmpeg pronto! já pode importar mídia".into();
                        self.status = self.setup_status.clone();
                        finished = true;
                    }
                    SetupMsg::Done(Err(e)) => {
                        self.setup_status = format!("deu ruim: {e}");
                        finished = true;
                    }
                }
            }
            if !finished {
                self.setup_rx = Some(rx);
            }
        }
        if let Some(rx) = self.export_rx.take() {
            let mut finished = false;
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    ExportMsg::Progress { done, total } => {
                        self.export_progress = (done, total);
                    }
                    ExportMsg::Done(Ok(path)) => {
                        self.status = format!("exportado: {}", path.display());
                        let nome = path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| path.display().to_string());
                        self.last_export = Some(path);
                        finished = true;
                        // som só no fim da fila inteira
                        let fila_acabou = self.export_queue.is_empty();
                        self.start_next_queued_export();
                        if fila_acabou {
                            let (title, body) = notify::export_done_text(&nome);
                            toast(&title, &body);
                            if EXPORT_SOUND.load(Ordering::Relaxed) {
                                media::play_export_done_sound(true);
                            }
                        }
                    }
                    ExportMsg::Done(Err(e)) => {
                        // cancelamento do próprio usuário não é erro:
                        // sem som grave nesse caso
                        let cancelada = e.contains("cancelada");
                        self.status = format!("exportação: {e}");
                        finished = true;
                        self.export_queue.clear();
                        self.exporting = false;
                        if !cancelada {
                            let (title, body) = notify::export_error_text(&e);
                            toast(&title, &body);
                            if EXPORT_SOUND.load(Ordering::Relaxed) {
                                media::play_export_done_sound(false);
                            }
                        }
                    }
                }
            }
            if !finished {
                self.export_rx = Some(rx);
            }
        }
    }

    /// Atualiza a textura do preview. Sem clipe: nada de cena
    /// padrão — fundo preto e o nome do app centralizado (desenho
    /// feito na tela do preview).
    fn refresh_texture(&mut self, ctx: &egui::Context) {
        if self.project.clips.is_empty() {
            self.texture = None;
            return;
        }
        let Some((clip_id, timeline_t, local_t, raw)) = &self.raw_frame else {
            return;
        };
        let Some(mut clip) = self.project.clips.iter().find(|c| c.id == *clip_id).cloned() else {
            return;
        };
        // segurar a tecla de antes/depois (padrão H; B virou
        // Paint igual FL): frame sem efeitos
        let compare_b = keybind_for("compare_hold")
            .and_then(|b| b.egui_key().map(|k| (b, k)))
            .map_or(false, |(b, k)| {
                ctx.input(|i| {
                    i.key_down(k)
                        && i.modifiers.ctrl == b.ctrl
                        && i.modifiers.shift == b.shift
                        && i.modifiers.alt == b.alt
                })
            });
        if compare_b {
            clip.effects.clear();
            ctx.request_repaint();
        }
        // hover de mesclagem de efeito: troca só no clone da prévia
        if let Some((ci, ei, mode)) = self.fx_blend_preview {
            if self.project.clips.get(ci).map(|c| c.id) == Some(clip.id) {
                if let Some(e) = clip.effects.get_mut(ei) {
                    e.blend = mode;
                }
            }
        }
        let sig = {
            use std::collections::hash_map::DefaultHasher;
            use std::hash::{Hash, Hasher};
            let mut hasher = DefaultHasher::new();
            clip_id.hash(&mut hasher);
            ((*timeline_t * 1000.0) as i64).hash(&mut hasher);
            clip.effects.len().hash(&mut hasher);
            for e in &clip.effects {
                (e.intensity as i32).hash(&mut hasher);
                e.enabled.hash(&mut hasher);
                format!("{:?}", e.blend).hash(&mut hasher);
                if let Some(p) = &e.palette {
                    p.name.hash(&mut hasher);
                    p.palette.hash(&mut hasher);
                    ((p.mean[0] * 10.0) as i32).hash(&mut hasher);
                    ((p.mean[1] * 10.0) as i32).hash(&mut hasher);
                    ((p.mean[2] * 10.0) as i32).hash(&mut hasher);
                }
                for p in e.params {
                    (p as i32).hash(&mut hasher);
                }
            }
            (clip.opacity * 100.0) as i32;
            ((clip.opacity * 100.0) as i32).hash(&mut hasher);
            ((clip.transform_scale * 100.0) as i32).hash(&mut hasher);
            clip.text.hash(&mut hasher);
            ((clip.text_size * 10.0) as i32).hash(&mut hasher);
            format!("{:?}", clip.text_pos).hash(&mut hasher);
            clip.text_color.hash(&mut hasher);
            clip.text_bg.hash(&mut hasher);
            format!("{:?}", clip.text_anim).hash(&mut hasher);
            clip.text_font.hash(&mut hasher);
            format!("{:?}", clip.text_preset).hash(&mut hasher);
            format!("{:?}", clip.join_transition).hash(&mut hasher);
            ((clip.join_transition_dur * 100.0) as i32).hash(&mut hasher);
            format!("{:?}", clip.transition).hash(&mut hasher);
            ((clip.transition_dur * 100.0) as i32).hash(&mut hasher);
            clip.text_transparent_bg.hash(&mut hasher);
            format!("{:?}", clip.chroma_bg_mode).hash(&mut hasher);
            clip.chroma_bg_path.hash(&mut hasher);
            clip.chroma_bg_color.hash(&mut hasher);
            format!("{:?}", clip.brat_mode).hash(&mut hasher);
            format!("{:?}", clip.brat_curve).hash(&mut hasher);
            // camadas V2/V3 ativas: editar o clipe de texto (ou
            // qualquer overlay) com o vídeo pausado tem que
            // atualizar a prévia na hora
            for idx in self.project.overlays_at(*timeline_t) {
                let o = &self.project.clips[idx];
                o.id.hash(&mut hasher);
                o.text.hash(&mut hasher);
                ((o.text_size * 10.0) as i32).hash(&mut hasher);
                format!("{:?}", o.text_pos).hash(&mut hasher);
                o.text_color.hash(&mut hasher);
                o.text_bg.hash(&mut hasher);
                format!("{:?}", o.text_anim).hash(&mut hasher);
                o.text_font.hash(&mut hasher);
                format!("{:?}", o.text_preset).hash(&mut hasher);
                o.text_transparent_bg.hash(&mut hasher);
                format!("{:?}", o.brat_mode).hash(&mut hasher);
                format!("{:?}", o.brat_curve).hash(&mut hasher);
                ((o.opacity * 100.0) as i32).hash(&mut hasher);
                format!("{:?}", o.blend).hash(&mut hasher);
                ((o.start_time * 100.0) as i32).hash(&mut hasher);
                ((o.duration() * 100.0) as i32).hash(&mut hasher);
                o.effects.len().hash(&mut hasher);
                format!("{:?}", o.chroma_bg_mode).hash(&mut hasher);
                o.chroma_bg_path.hash(&mut hasher);
                o.chroma_bg_color.hash(&mut hasher);
                for e in &o.effects {
                    (e.intensity as i32).hash(&mut hasher);
                    e.enabled.hash(&mut hasher);
                    if let Some(p) = &e.palette {
                        p.name.hash(&mut hasher);
                        p.palette.hash(&mut hasher);
                    }
                    for p in e.params {
                        (p as i32).hash(&mut hasher);
                    }
                }
                o.mask_shape.hash(&mut hasher);
                ((o.mask_size * 100.0) as i32).hash(&mut hasher);
            }
            format!("{:?}", self.blend_preview).hash(&mut hasher);
            format!("{:?}", self.fx_blend_preview).hash(&mut hasher);
            format!("{:?}", self.text_preset_preview).hash(&mut hasher);
            self.text_transparent_next.hash(&mut hasher);
            compare_b.hash(&mut hasher);
            format!("{:x}", hasher.finish())
        };
        if sig == self.last_sig {
            return;
        }
        self.last_sig = sig;
        // frame novo avança o estado temporal; reprocessar o mesmo frame
        // (mexeu num slider pausado) parte do estado de antes dele
        if (*timeline_t - self.fx_last_t).abs() > 0.001 {
            self.fx_state_before = self.fx_state.clone();
            self.fx_last_t = *timeline_t;
        } else {
            self.fx_state = self.fx_state_before.clone();
        }
        let mut frame = raw.clone();
        let base_bg = chroma_bg_frame(&mut self.overlay_cache, &clip, *local_t, frame.w, frame.h);
        effects::process_clip_frame_bg(
            &mut frame,
            &clip,
            *local_t,
            *timeline_t + self.fx_time_offset,
            &mut self.fx_state,
            base_bg.as_ref(),
        );
        // transição de junção com o clipe anterior da V1
        if let Some(idx) = self.project.clips.iter().position(|c| c.id == clip.id) {
            if let Some(progress) = self.project.join_transition_progress(idx, *local_t) {
                if let Some(prev_idx) = self.project.prev_base_clip(idx) {
                    let prev = self.project.clips[prev_idx].clone();
                    let dur = clip.join_transition_dur.clamp(0.05, 3.0);
                    let prev_local = (prev.duration() - dur + *local_t).max(0.0);
                    let quant = (prev_local * 30.0) as i64;
                    let cached = match &self.join_cache {
                        Some((id, q, f)) if *id == prev.id && *q == quant => {
                            Some(f.clone())
                        }
                        _ => None,
                    };
                    let prev_frame = cached.or_else(|| {
                        let f = media::extract_frame(&prev, prev_local, frame.w, frame.h);
                        if let Some(f) = &f {
                            self.join_cache = Some((prev.id, quant, f.clone()));
                        }
                        f
                    });
                    if let Some(mut prev_frame) = prev_frame {
                        let mut st = effects::FxState::default();
                        let prev_bg = chroma_bg_frame(
                            &mut self.overlay_cache,
                            &prev,
                            prev_local,
                            prev_frame.w,
                            prev_frame.h,
                        );
                        effects::process_clip_frame_bg(
                            &mut prev_frame,
                            &prev,
                            prev_local,
                            *timeline_t - dur + *local_t + self.fx_time_offset,
                            &mut st,
                            prev_bg.as_ref(),
                        );
                        effects::compose_join_transition(
                            &mut frame,
                            &prev_frame,
                            clip.join_transition,
                            progress,
                        );
                    }
                }
            }
        }
        // camadas V2/V3 compostas sobre a base (mesclagem do inspector)
        let t = *timeline_t;
        for idx in self.project.overlays_at(t) {
            let oclip = self.project.clips[idx].clone();
            let local = t - oclip.start_time;
            let over = match self.overlay_cache.get(&oclip.id) {
                Some((_, f)) => Some(f.clone()),
                None => {
                    let f = media::extract_frame(&oclip, local, frame.w, frame.h);
                    if let Some(f) = &f {
                        self.overlay_cache
                            .insert(oclip.id, ((local * 30.0) as i64, f.clone()));
                    }
                    f
                }
            };
            if let Some(mut over) = over {
                let mut oclip = oclip;
            if compare_b {
                oclip.effects.clear();
            }
                if let Some((ci, ei, mode)) = self.fx_blend_preview {
                    if ci == idx {
                        if let Some(e) = oclip.effects.get_mut(ei) {
                            e.blend = mode;
                        }
                    }
                }
                let mut st = effects::FxState::default();
                let over_bg =
                    chroma_bg_frame(&mut self.overlay_cache, &oclip, local, over.w, over.h);
                effects::process_clip_frame_bg(
                    &mut over,
                    &oclip,
                    local,
                    t + self.fx_time_offset,
                    &mut st,
                    over_bg.as_ref(),
                );
                let mode = match self.blend_preview {
                    Some((i, m)) if i == idx => m,
                    _ => oclip.blend,
                };
                effects::blend_frames(&mut frame, &over, mode, oclip.opacity, (t * 24.0) as i64);
            }
        }
        if let Some((i, mode)) = self.blend_preview {
            let is_overlay = self.project.overlays_at(t).contains(&i);
            if !is_overlay {
                // clipe base: mostra a mesclagem dele sobre ele mesmo
                let over = frame.clone();
                let op = self
                    .project
                    .clips
                    .get(i)
                    .map(|c| c.opacity)
                    .unwrap_or(1.0);
                effects::blend_frames(&mut frame, &over, mode, op, (t * 24.0) as i64);
            }
        }
        // preview de gerador no hover: desenha um clipe de texto
        // sintético sobre a prévia, sem criar clipe nenhum
        if let Some(preset) = self.text_preset_preview {
            let mut ghost = Clip::new_text(0, preset, 1, t, self.text_transparent_next);
            if let Some(i) = self.selected.filter(|&i| i < self.project.clips.len()) {
                let sel = &self.project.clips[i];
                if !sel.text.trim().is_empty() {
                    ghost.text = sel.text.clone();
                }
                ghost.text_font = sel.text_font.clone();
            }
            let mut over = Frame::new(frame.w, frame.h);
            let mut st = effects::FxState::default();
            // meio do gerador, pra animação aparecer no hover
            effects::process_clip_frame(&mut over, &ghost, 2.0, t, &mut st);
            // sutil: preview do hover entra a 85%, sem empurrar nada
            effects::blend_frames(&mut frame, &over, BlendMode::Normal, 0.85, (t * 24.0) as i64);
        }
        self.set_texture(ctx, frame);
    }

    fn set_texture(&mut self, ctx: &egui::Context, frame: Frame) {
        let img = egui::ColorImage::from_rgba_unmultiplied(
            [frame.w as usize, frame.h as usize],
            &frame.data,
        );
        match &mut self.texture {
            Some(tex) if tex.size() == [frame.w as usize, frame.h as usize] => {
                tex.set(img, egui::TextureOptions::LINEAR);
            }
            _ => {
                self.texture =
                    Some(ctx.load_texture("preview", img, egui::TextureOptions::LINEAR));
            }
        }
    }

    fn apply_preset(&mut self, idx: usize) {
        let preset = &presets()[idx];
        let mut fx: Vec<EffectInstance> =
            preset.effects.iter().map(|(k, i)| EffectInstance::new(*k, *i)).collect();
        for (i, params) in preset.params {
            if let Some(e) = fx.get_mut(*i) {
                e.params = *params;
            }
        }
        if let Some(sel) = self.selected {
            if sel < self.project.clips.len() {
                self.snapshot();
                self.project.clips[sel].effects = fx;
                self.status = format!("preset {} no clipe {}", preset.name, self.project.clips[sel].name);
                return;
            }
        }
        self.demo_effects = fx;
        self.status = format!("preset {} (vai pro primeiro clipe que você importar)", preset.name);
    }

    fn random_effects(&mut self) {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(42);
        let mut s = seed | 1;
        let mut next = move || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        let all = EffectKind::all();
        let mut fx = Vec::new();
        let mut used = Vec::new();
        for _ in 0..3 {
            let mut kind = all[(next() % all.len() as u64) as usize];
            while used.contains(&kind) {
                kind = all[(next() % all.len() as u64) as usize];
            }
            used.push(kind);
            fx.push(EffectInstance::new(kind, 40.0 + (next() % 55) as f32));
        }
        let names: Vec<&str> = fx.iter().map(|e| e.kind.name()).collect();
        if let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) {
            self.snapshot();
            self.project.clips[sel].effects = fx;
        } else {
            self.demo_effects = fx;
        }
        self.status = format!("🎲 saiu: {}", names.join(" + "));
    }

    /// Desvincula o áudio do vídeo: vira clipe de áudio separado na
    /// A2 (dá pra arrastar/mexer sozinho) e o vídeo fica mudo.
    fn unlink_audio(&mut self, idx: usize) {
        let Some(clip) = self.project.clips.get(idx).cloned() else { return };
        if !clip.has_audio {
            self.status = "esse clipe não tem áudio pra desvincular".into();
            return;
        }
        self.snapshot();
        let start = self.project.clip_start(idx);
        let mut audio = clip.clone();
        audio.id = self.next_id;
        self.next_id += 1;
        audio.kind = MediaKind::Audio;
        audio.name = format!("{} (áudio)", clip.name);
        // A2 se estiver livre no trecho, senão A3
        audio.track = self.project.free_audio_track(start, clip.duration());
        audio.start_time = start;
        audio.effects.clear();
        audio.text.clear();
        audio.keyframes.clear();
        audio.muted = false;
        audio.group = 0;
        audio.link_id = 0;
        let track = audio.track;
        self.spawn_thumb(&audio);
        self.project.clips[idx].has_audio = false;
        self.project.clips[idx].volume = 0.0;
        self.project.clips.push(audio);
        self.selected = Some(self.project.clips.len() - 1);
        self.status = format!(
            "áudio desvinculado — tá na trilha {}, arrasta ele pra onde quiser",
            track_name(track)
        );
        self.seek(self.playhead);
    }

    fn split_at_playhead(&mut self) {
        self.snapshot();
        let id = self.next_id;
        match self.project.split_at(self.playhead, id) {
            Some(idx) => {
                self.next_id += 1;
                self.selected = Some(idx);
                let clip = self.project.clips[idx].clone();
                self.spawn_thumb(&clip);
                self.status = "cortado ✂".into();
                self.seek(self.playhead);
            }
            None => {
                self.undo.pop();
                self.status = "chega o playhead mais pro meio do clipe pra cortar".into();
            }
        }
    }

    /// Lâmina (C): corta o clipe idx no tempo t. Quem chama cuida
    /// do snapshot (um por clique/arrasto inteiro).
    fn blade_cut(&mut self, idx: usize, t: f64) -> bool {
        let id = self.next_id;
        match self.project.split_clip_at(idx, t, id) {
            Some(new_idx) => {
                self.next_id += 1;
                self.selected = Some(new_idx);
                let clip = self.project.clips[new_idx].clone();
                self.spawn_thumb(&clip);
                self.status = "cortado ✂ (C de novo ou Esc volta pra selecionar)".into();
                true
            }
            None => false,
        }
    }

    fn duplicate_selected(&mut self, linked: bool) {
        let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) else {
            return;
        };
        self.snapshot();
        let id = self.next_id;
        self.next_id += 1;
        if let Some(idx) = self.project.duplicate_clip(sel, id, linked) {
            let clip = self.project.clips[idx].clone();
            self.spawn_thumb(&clip);
            self.selected = Some(idx);
            self.status = if linked {
                format!(
                    "clipe duplicado VINCULADO ({} cópias — editar uma edita todas)",
                    self.project.linked_count(idx)
                )
            } else {
                "clipe duplicado".into()
            };
        }
    }

    fn delete_selected(&mut self) {
        let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) else {
            return;
        };
        self.snapshot();
        let clip = self.project.clips.remove(sel);
        self.thumbs.remove(&clip.id);
        self.selected = if self.project.clips.is_empty() {
            None
        } else {
            Some(sel.min(self.project.clips.len() - 1))
        };
        self.playing = false;
        self.stop_all_audio();
        let _ = self.preview.cmd_tx.send(PreviewCmd::Stop);
        self.raw_frame = None;
        self.seek(self.playhead.min(self.project.total_duration()));
        self.status = format!("{} apagado (Ctrl+Z desfaz)", clip.name);
    }

    fn move_selected(&mut self, dir: i32) {
        let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) else {
            return;
        };
        let other = sel as i32 + dir;
        if other < 0 || other as usize >= self.project.clips.len() {
            return;
        }
        self.snapshot();
        self.project.clips.swap(sel, other as usize);
        self.selected = Some(other as usize);
        self.seek(self.project.clip_start(other as usize));
    }

    fn freeze_frame(&mut self) {
        let Some((idx, _start, local)) = self.project.clip_at(self.playhead) else {
            self.status = "sem clipe no playhead pra congelar".into();
            return;
        };
        let clip = self.project.clips[idx].clone();
        let (w, h) = self.project.canvas_export_size(false);
        let source_t = clip.source_time_at(local);
        let dir = std::env::temp_dir().join("cybergrunge-video-frames");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(format!("frame-{}-{}.bmp", clip.id, (self.playhead * 100.0) as u64));
        match media::extract_frame_png(&clip, source_t, w, h, &path) {
            Ok(()) => {
                self.snapshot();
                let mut frozen = Clip::new(
                    self.next_id,
                    path,
                    MediaKind::Image,
                    0.0,
                    w,
                    h,
                    false,
                );
                self.next_id += 1;
                frozen.name = format!("{} (congelado)", clip.name);
                frozen.out_sec = self.freeze_secs;
                frozen.effects = clip.effects.clone();
                frozen.text = clip.text.clone();
                self.spawn_thumb(&frozen);
                self.project.clips.insert(idx + 1, frozen);
                self.selected = Some(idx + 1);
                let start = self.project.clip_start(idx + 1);
                self.seek(start);
                self.status = format!("frame congelado por {:.0}s", self.freeze_secs);
            }
            Err(e) => self.status = e,
        }
    }

    fn paste_from_clipboard(&mut self) {
        let Ok(mut clipboard) = arboard::Clipboard::new() else {
            self.status = "não acessei a área de transferência".into();
            return;
        };
        if let Ok(img) = clipboard.get_image() {
            let dir = std::env::temp_dir().join("cybergrunge-video-colado");
            let _ = std::fs::create_dir_all(&dir);
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let path = dir.join(format!("colado-{stamp}.bmp"));
            // BMP 32-bit a partir do RGBA da área de transferência
            let (w, h) = (img.width as u32, img.height as u32);
            let mut bmp: Vec<u8> = Vec::with_capacity(54 + img.bytes.len());
            bmp.extend_from_slice(b"BM");
            bmp.extend_from_slice(&(54 + img.bytes.len() as u32).to_le_bytes());
            bmp.extend_from_slice(&[0; 4]);
            bmp.extend_from_slice(&54u32.to_le_bytes());
            bmp.extend_from_slice(&40u32.to_le_bytes());
            bmp.extend_from_slice(&(w as i32).to_le_bytes());
            bmp.extend_from_slice(&(-(h as i32)).to_le_bytes());
            bmp.extend_from_slice(&1u16.to_le_bytes());
            bmp.extend_from_slice(&32u16.to_le_bytes());
            bmp.extend_from_slice(&[0; 24]);
            for px in img.bytes.chunks(4) {
                if px.len() == 4 {
                    bmp.extend_from_slice(&[px[2], px[1], px[0], 255]);
                }
            }
            match std::fs::write(&path, bmp) {
                Ok(()) => self.add_files(vec![path]),
                Err(e) => self.status = format!("não salvei a imagem colada: {e}"),
            }
            return;
        }
        if let Ok(text) = clipboard.get_text() {
            let path = PathBuf::from(text.trim().trim_matches('"'));
            if path.exists() {
                self.add_files(vec![path]);
                return;
            }
        }
        self.status = "nada colável — copia uma imagem ou o caminho de um arquivo".into();
    }
}

// ------------------------------------------------------------------ UI

impl App {
    fn top_bar(&mut self, ctx: &egui::Context) {
        // Segunda linha removida a pedido do Victor: nome/estado,
        // Mídia, áudio, formato, versão, resolução e Exportar saíram
        // daqui (formato foi pra timeline; resto vive nos menus/rail).
        if self.elevated && !self.admin_banner_hidden {
            egui::TopBottomPanel::top("admin-banner")
                .frame(panel_frame(egui::Color32::from_rgb(0x33, 0x14, 0x14)))
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            "⚠ O app está rodando como ADMINISTRADOR — por isso o Windows                              bloqueia arrastar áudio/vídeo do Explorer ou do navegador pra                              cá (símbolo de bloqueio, o arquivo nem chega). Não precisa de                              administrador pra usar nem pra atualizar.",
                        );
                        if ui
                            .button("Reiniciar sem administrador")
                            .on_hover_text(
                                "fecha e reabre como usuário comum (e desmarca o                                  \"executar como administrador\" do app): arrastar volta a funcionar",
                            )
                            .clicked()
                        {
                            self.restart_unelevated();
                        }
                        if ui.button("Importar mídia...").clicked() {
                            self.pick_media();
                        }
                        ui.label("Enquanto isso: Ctrl+V cola arquivo/caminho, e arrastar da biblioteca interna funciona.");
                        if ui.button("Agora não").clicked() {
                            self.admin_banner_hidden = true;
                        }
                    });
                });
        }
        if !self.ffmpeg_ok {
            egui::TopBottomPanel::top("ffmpeg-banner")
                .frame(panel_frame(egui::Color32::from_rgb(0x2A, 0x20, 0x10)))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("⚠ Falta o FFmpeg (é ele que lê e exporta o vídeo).");
                        if self.setup_rx.is_none() {
                            if ui.button("Baixar FFmpeg agora").clicked() {
                                let (tx, rx) = std::sync::mpsc::channel();
                                media::spawn_ffmpeg_setup(tx);
                                self.setup_rx = Some(rx);
                                self.setup_status = "começando…".into();
                            }
                        }
                        ui.label(&self.setup_status);
                    });
                });
        }
    }

    /// Rail de ícones da esquerda (referência NOISE).
    /// Barra de menus com dropdown (Arquivo/Editar/Exibir/Efeitos/Ajuda).
    fn menus(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
                egui::MenuBar::new().ui(ui, |ui| {
                    ui.menu_button("Arquivo", |ui| {
                        ui.set_min_width(240.0);
                        if ui.button("Novo projeto").clicked() {
                            self.snapshot();
                            self.project = Project::default();
                            self.selected = None;
                            self.playhead = 0.0;
                            self.texture = None;
                            ui.close();
                        }
                        if ui.button("Abrir projeto (.cgv)...").clicked() {
                            ui.close();
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("Projeto cybergrunge video (.cgv)", &["cgv", "json"])
                                .pick_file()
                            {
                                if let Ok(text) = std::fs::read_to_string(&path) {
                                    if let Ok(project) = serde_json::from_str::<Project>(&text) {
                                        self.snapshot();
                                        self.project = project;
                                        self.next_id = self.project.clips.iter().map(|c| c.id).max().unwrap_or(0) + 1;
                                        self.selected = if self.project.clips.is_empty() { None } else { Some(0) };
                                        let clips = self.project.clips.clone();
                                        for c in &clips { self.spawn_thumb(c); }
                                        self.seek(0.0);
                                        self.status = "projeto aberto".into();
                                    }
                                }
                            }
                        }
                        if ui.button("Salvar projeto (.cgv)...").clicked() {
                            ui.close();
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("Projeto cybergrunge video (.cgv)", &["cgv", "json"])
                                .set_file_name("projeto.cgv")
                                .save_file()
                            {
                                if let Ok(text) = serde_json::to_string_pretty(&self.project) {
                                    let _ = std::fs::write(&path, &text);
                                    save_version_snapshot(&text);
                                    self.status = format!("projeto salvo em {}", path.display());
                                }
                            }
                        }
                        if ui.button("Versões anteriores...").clicked() {
                            self.versions_open = true;
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Importar mídia...").clicked() {
                            ui.close();
                            self.pick_media();
                        }
                        if ui.button("Capa 3D (frente e verso)...").clicked() {
                            self.cover_open = true;
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Exportar...").clicked() {
                            self.export_open = true;
                            ui.close();
                        }
                        if ui.button("Sair").clicked() {
                            std::process::exit(0);
                        }
                    });
                    ui.menu_button("Editar", |ui| {
                        ui.set_min_width(240.0);
                        if ui.button("Desfazer (Ctrl+Z)").clicked() {
                            ui.close();
                            if let Some(prev) = self.undo.pop() {
                                self.project = prev;
                                self.status = "desfeito".into();
                            }
                        }
                        if ui.button("Cortar no playhead (Shift+C)").clicked() {
                            self.split_at_playhead();
                            ui.close();
                        }
                        if ui
                            .button("Duplicar clipe")
                            .on_hover_text("Ctrl+clique: duplicar vinculado (editar uma cópia edita todas)")
                            .clicked()
                        {
                            let linked = ui.input(|i| i.modifiers.ctrl);
                            self.duplicate_selected(linked);
                            ui.close();
                        }
                        if ui
                            .button("Duplicar vinculado")
                            .on_hover_text("cópia do mesmo clipe: qualquer edição vale pra todas")
                            .clicked()
                        {
                            self.duplicate_selected(true);
                            ui.close();
                        }
                        if ui.button("Apagar clipe (Delete)").clicked() {
                            self.delete_selected();
                            ui.close();
                        }
                        if ui
                        .button("Cobrir toda a timeline")
                        .on_hover_text("estica este clipe até o fim do último conteúdo da timeline")
                        .clicked()
                    {
                        if let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) {
                            self.snapshot();
                            if self.project.cover_timeline(sel) {
                                self.last_sig.clear();
                                self.status = "clipe esticado cobrindo toda a timeline".into();
                            } else { self.undo.pop(); }
                        }
                        ui.close();
                    }
                    if ui.button("Adicionar mídia").clicked() {
                        self.pick_media();
                        ui.close();
                    }
                    if ui.button("Congelar frame").clicked() {
                            self.freeze_frame();
                            ui.close();
                        }
                        if ui.button("Transformar mídia (Ctrl+T)").clicked() {
                            self.enter_transform();
                            ui.close();
                        }
                    });
                    ui.menu_button("Exibir", |ui| {
                        ui.set_min_width(240.0);
                        if ui.button("Mídia").clicked() { self.left_mode = 0; ui.close(); }
                        if ui.button("Presets").clicked() { self.left_mode = 1; ui.close(); }
                        if ui.button("Ferramentas").clicked() { self.left_mode = 2; ui.close(); }
                        ui.separator();
                        if ui.button("Inspector").clicked() { self.open_right_tab(ctx, 0); ui.close(); }
                        if ui.button("Efeitos").clicked() { self.open_right_tab(ctx, 1); ui.close(); }
                        if ui.button("Áudio").clicked() { self.open_right_tab(ctx, 2); ui.close(); }
                        ui.separator();
                        let audio_label = if self.audio_on {
                            "Áudio da prévia: ligado"
                        } else {
                            "Áudio da prévia: desligado"
                        };
                        if ui.button(audio_label).clicked() {
                            self.audio_on = !self.audio_on;
                            if self.audio_on {
                                self.start_audio();
                            } else {
                                self.stop_all_audio();
                            }
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Zoom da interface +").clicked() {
                            set_ui_zoom(ctx, zoom_after(ui_zoom(), 1.1));
                            ui.close();
                        }
                        if ui.button("Zoom da interface -").clicked() {
                            set_ui_zoom(ctx, zoom_after(ui_zoom(), 1.0 / 1.1));
                            ui.close();
                        }
                        if ui.button("Zoom da interface 100%").clicked() {
                            set_ui_zoom(ctx, 1.0);
                            ui.close();
                        }
                    });
                    ui.menu_button("Janela", |ui| {
                        ui.set_min_width(240.0);
                        if ui.button("Mídia").clicked() { self.left_mode = 0; ui.close(); }
                        if ui.button("Presets").clicked() { self.left_mode = 1; ui.close(); }
                        if ui.button("Ferramentas").clicked() { self.left_mode = 2; ui.close(); }
                        ui.separator();
                        if ui.button("Inspector").clicked() { self.open_right_tab(ctx, 0); ui.close(); }
                        if ui.button("Efeitos").clicked() { self.open_right_tab(ctx, 1); ui.close(); }
                        if ui.button("Áudio").clicked() { self.open_right_tab(ctx, 2); ui.close(); }
                        ui.separator();
                        if ui.button("Configurações").clicked() {
                            self.settings_open = true;
                            ui.close();
                        }
                    });
                    ui.menu_button("Vídeo", |ui| {
                        ui.set_min_width(240.0);
                        if ui.button("Transformar mídia (Ctrl+T)").clicked() {
                            self.enter_transform();
                            ui.close();
                        }
                        if ui
                        .button("Cobrir toda a timeline")
                        .on_hover_text("estica este clipe até o fim do último conteúdo da timeline")
                        .clicked()
                    {
                        if let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) {
                            self.snapshot();
                            if self.project.cover_timeline(sel) {
                                self.last_sig.clear();
                                self.status = "clipe esticado cobrindo toda a timeline".into();
                            } else { self.undo.pop(); }
                        }
                        ui.close();
                    }
                    if ui.button("Adicionar mídia").clicked() {
                        self.pick_media();
                        ui.close();
                    }
                    if ui.button("Congelar frame").clicked() {
                            self.freeze_frame();
                            ui.close();
                        }
                        if ui.button("Cortar no playhead (Shift+C)").clicked() {
                            self.split_at_playhead();
                            ui.close();
                        }
                        ui.separator();
                        for (track, label) in [(0u8, "Mover clipe pra V1 base"), (1, "Mover clipe pra V2"), (2, "Mover clipe pra V3"), (5, "Mover clipe pra V4"), (6, "Mover clipe pra V5"), (3, "Mover clipe pra A2 áudio"), (4, "Mover clipe pra A3 áudio"), (7, "Mover clipe pra A4 áudio"), (8, "Mover clipe pra A5 áudio")] {
                            if ui.button(label).clicked() {
                                if let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) {
                                    self.snapshot();
                                    let start = self.project.clip_start(sel);
                                    let clip = &mut self.project.clips[sel];
                                    if track > 0 && clip.track == 0 {
                                        clip.start_time = start;
                                    }
                                    clip.track = track;
                                }
                                ui.close();
                            }
                        }
                        ui.separator();
                        if ui.button("Loop ligado/desligado").clicked() {
                            self.loop_playback = !self.loop_playback;
                            ui.close();
                        }
                        if ui.button("Capa 3D (frente e verso)...").clicked() {
                            self.cover_open = true;
                            ui.close();
                        }
                    });
                    ui.menu_button("Áudio", |ui| {
                        ui.set_min_width(240.0);
                        self.audio_device_items(ui);
                        ui.separator();
                        if ui.button("Áudio: EQ, compressor, ruído").clicked() {
                            self.open_right_tab(ctx, 2);
                            ui.close();
                        }
                        if ui.button("Configurações de áudio...").clicked() {
                            self.settings_cat = 3;
                            self.settings_open = true;
                            ui.close();
                        }
                    });
                    ui.menu_button("Efeitos", |ui| {
                        ui.set_min_width(240.0);
                        if ui.button("Aleatório").clicked() {
                            self.random_effects();
                            ui.close();
                        }
                        if ui.button("Limpar efeitos do clipe").clicked() {
                            if let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) {
                                self.snapshot();
                                self.project.clips[sel].effects.clear();
                            }
                            ui.close();
                        }
                        if ui.button("Aplicar pilha em todos").clicked() {
                            if let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) {
                                let stack = self.project.clips[sel].effects.clone();
                                self.snapshot();
                                for c in &mut self.project.clips { c.effects = stack.clone(); }
                            }
                            ui.close();
                        }
                    });
                    ui.menu_button("Ajustes", |ui| {
                        ui.set_min_width(240.0);
                        if ui.button("Cor e exposição (inspector)").clicked() {
                            self.open_right_tab(ctx, 0);
                            ui.close();
                        }
                        if ui.button("Áudio: EQ, compressor, ruído").clicked() {
                            self.open_right_tab(ctx, 2);
                            ui.close();
                        }
                        if ui.button("Crop — recorte livre").clicked() {
                            self.open_right_tab(ctx, 0);
                            ui.close();
                        }
                        if ui.button("Keyframes").clicked() {
                            self.open_right_tab(ctx, 0);
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Zerar ajustes de cor do clipe").clicked() {
                            if let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) {
                                self.snapshot();
                                self.project.clips[sel].reset_adjustments();
                            }
                            ui.close();
                        }
                    });
                    ui.menu_button("Misc", |ui| {
                        ui.set_min_width(240.0);
                        if ui.button("Verificar atualizações").clicked() {
                            self.check_updates_manual();
                            ui.close();
                        }
                        if ui.button("Novidades desta versão").clicked() {
                            self.release_notes_line = false;
                            self.show_release_notes = true;
                            ui.close();
                        }
                        if ui.button("Configurações").clicked() {
                            self.settings_open = true;
                            ui.close();
                        }
                        ui.label(format!("cybergrunge video v{}", update::fmt_version(update::APP_VERSION)));
                        ui.label("Espaço play/stop · C corta · S slip · Ctrl+T transforma");
                        ui.label("Alt/Ctrl+roda na timeline zoom · fora dela zoom da UI");
                    });
                });
    }

    /// Barra de título estilo Illustrator: ícone, separador, menus;
    /// à direita retângulo com o nome da atualização e botões da janela.
    /// Janela sem decoração do sistema: arrastar a área vazia move,
    /// duplo clique maximiza/restaura.
    fn title_bar(&mut self, ctx: &egui::Context) {
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        egui::TopBottomPanel::top("title")
            .frame(panel_frame(bg()))
            .exact_height(40.0)
            .show(ctx, |ui| {
                let bar = ui.max_rect();
                // área de arrasto atrás dos widgets (menus/botões têm prioridade)
                let drag = ui.interact(
                    bar,
                    egui::Id::new("title-drag"),
                    egui::Sense::click_and_drag(),
                );
                if drag.drag_started() {
                    if let Some(pos) = drag.interact_pointer_pos() {
                        // só arrasta da área vazia (depois dos menus, antes do retângulo)
                        if pos.x > bar.left() + 600.0 && pos.x < bar.right() - 300.0 {
                            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                        }
                    }
                }
                if drag.double_clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                }
                ui.horizontal_centered(|ui| {
                    // ícone do app: imagem nova do Victor (動画 roxo),
                    // RGBA cru embutido, textura criada uma vez
                    let tex = self.icon_tex.get_or_insert_with(|| {
                        let img = egui::ColorImage::from_rgba_unmultiplied(
                            [64, 64],
                            crate::icon_top::ICON_TOP_RGBA,
                        );
                        ctx.load_texture("app-icon", img, egui::TextureOptions::LINEAR)
                    });
                    ui.add(
                        egui::Image::new((tex.id(), egui::vec2(26.0, 26.0)))
                            .corner_radius(egui::CornerRadius::ZERO),
                    );
                    ui.separator();
                    self.menus(ctx, ui);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // fechar (hover vermelho), maximizar/restaurar, minimizar
                        // ícones do Victor, glifos do mesmo tamanho visual
                        if window_icon_button(ui, Icon::Close, "fechar").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        let max_icon = if maximized {
                            Icon::Restore
                        } else {
                            Icon::Maximize
                        };
                        if window_icon_button(
                            ui,
                            max_icon,
                            if maximized { "restaurar" } else { "maximizar" },
                        )
                        .clicked()
                        {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(
                                !maximized,
                            ));
                        }
                        if window_icon_button(ui, Icon::Minimize, "minimizar").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                        }
                        ui.add_space(6.0);
                        // retângulo só com o nome da atualização
                        let pill = egui::Button::new(
                            egui::RichText::new(RELEASE_NAME.to_uppercase())
                                .size(12.0)
                                .strong()
                                .color(on_accent()),
                        )
                        .fill(accent())
                        .corner_radius(egui::CornerRadius::ZERO)
                        .min_size(egui::vec2(0.0, 24.0));
                        if ui
                            .add(pill)
                            .on_hover_text(format!(
                                "{} v{} — verificar atualização no GitHub",
                                RELEASE_NAME,
                                update::fmt_version(update::APP_VERSION)
                            ))
                            .clicked()
                        {
                            self.check_updates_manual();
                        }
                    });
                });
            });
    }

    /// Alças de resize nas bordas/cantos (janela sem decoração).
    fn resize_handles(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            return;
        }
        let screen = ctx.screen_rect();
        let e = 6.0;
        let c = 14.0;
        use egui::ResizeDirection::*;
        let zones: [(egui::Rect, egui::ResizeDirection, egui::CursorIcon); 8] = [
            (
                egui::Rect::from_min_max(screen.min, egui::pos2(screen.max.x, screen.min.y + e)),
                North,
                egui::CursorIcon::ResizeNorth,
            ),
            (
                egui::Rect::from_min_max(egui::pos2(screen.min.x, screen.max.y - e), screen.max),
                South,
                egui::CursorIcon::ResizeSouth,
            ),
            (
                egui::Rect::from_min_max(screen.min, egui::pos2(screen.min.x + e, screen.max.y)),
                West,
                egui::CursorIcon::ResizeWest,
            ),
            (
                egui::Rect::from_min_max(egui::pos2(screen.max.x - e, screen.min.y), screen.max),
                East,
                egui::CursorIcon::ResizeEast,
            ),
            (
                egui::Rect::from_min_size(screen.min, egui::vec2(c, c)),
                NorthWest,
                egui::CursorIcon::ResizeNorthWest,
            ),
            (
                egui::Rect::from_min_size(
                    egui::pos2(screen.max.x - c, screen.min.y),
                    egui::vec2(c, c),
                ),
                NorthEast,
                egui::CursorIcon::ResizeNorthEast,
            ),
            (
                egui::Rect::from_min_size(
                    egui::pos2(screen.min.x, screen.max.y - c),
                    egui::vec2(c, c),
                ),
                SouthWest,
                egui::CursorIcon::ResizeSouthWest,
            ),
            (
                egui::Rect::from_min_size(
                    egui::pos2(screen.max.x - c, screen.max.y - c),
                    egui::vec2(c, c),
                ),
                SouthEast,
                egui::CursorIcon::ResizeSouthEast,
            ),
        ];
        for (rect, dir, cursor) in zones {
            let resp = egui::Area::new(egui::Id::new(("resize", dir as u8)))
                .fixed_pos(rect.min)
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    ui.allocate_exact_size(rect.size(), egui::Sense::drag()).1
                })
                .inner;
            if resp.hovered() || resp.dragged() {
                ctx.set_cursor_icon(cursor);
            }
            if resp.drag_started() {
                ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
            }
        }
    }

    fn pick_media(&mut self) {
        let mut all: Vec<&str> = Vec::new();
        all.extend(VIDEO_EXTS);
        all.extend(IMAGE_EXTS);
        all.extend(AUDIO_EXTS);
        all.push("gif");
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter("Tudo (vídeo/imagem/GIF/áudio)", &all)
            .add_filter("Vídeo", VIDEO_EXTS)
            .add_filter("Imagem e GIF", IMAGE_EXTS)
            .add_filter("Áudio / música", AUDIO_EXTS)
            .pick_files()
        {
            self.add_files(paths);
        }
    }

    /// "Adicionar mídia" do botão direito: seletor de arquivo
    /// e o clipe nasce no ponto/trilha clicados.
    fn pick_media_at(&mut self, at: (f64, u8)) {
        let mut all: Vec<&str> = Vec::new();
        all.extend(VIDEO_EXTS);
        all.extend(IMAGE_EXTS);
        all.extend(AUDIO_EXTS);
        all.push("gif");
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter("Tudo (vídeo/imagem/GIF/áudio)", &all)
            .add_filter("Vídeo", VIDEO_EXTS)
            .add_filter("Imagem e GIF", IMAGE_EXTS)
            .add_filter("Áudio / música", AUDIO_EXTS)
            .pick_files()
        {
            self.add_files_at(paths, Some(at));
        }
    }

    fn icon_rail(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("rail")
            .resizable(false)
            .exact_width(RAIL_WIDTH)
            .frame(egui::Frame::default().fill(bg()).inner_margin(egui::Margin::same(6)))
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    let items: [(LIcon, &str); 8] = [
                        (LIcon::Film, "MÍDIA"),
                        (LIcon::LayoutGrid, "PRESETS"),
                        (LIcon::Sparkles, "GERAR"),
                        (LIcon::ArrowLeftRight, "TRANSIÇ."),
                        (LIcon::Wrench, "FERRAM."),
                        (LIcon::Type, "TEXTO"),
                        (LIcon::Scissors, "EDIÇÃO RAPIDA"),
                        (LIcon::Settings, "CONFIG"),
                    ];
                    for (i, (icon, tip)) in items.iter().enumerate() {
                        let active = match i {
                            0 => !self.left_collapsed && self.left_mode == 0,
                            1 => !self.left_collapsed && self.left_mode == 1,
                            2 => !self.left_collapsed && self.left_mode == 3,
                            3 => !self.left_collapsed && self.left_mode == 4,
                            4 => !self.left_collapsed && self.left_mode == 2,
                            // recolhido, nenhuma aba está "acesa":
                            // clicar em TEXTO/EDIÇÃO RAPIDA reabre o painel
                            5 => !self.left_collapsed && self.left_mode == 5,
                            6 => !self.left_collapsed && self.left_mode == 6,
                            _ => self.settings_open,
                        };
                        let (rect, resp) = ui.allocate_exact_size(
                            egui::vec2(70.0, 48.0),
                            egui::Sense::click(),
                        );
                        let fg = if active {
                            on_accent()
                        } else if resp.hovered() {
                            accent_light()
                        } else {
                            text()
                        };
                        let painter = ui.painter();
                        painter.rect_filled(
                            rect,
                            0.0,
                            if active { accent() } else { panel2() },
                        );
                        painter.rect_stroke(
                            rect.shrink(0.5),
                            0.0,
                            egui::Stroke::new(1.0_f32, muted()),
                            egui::StrokeKind::Inside,
                        );
                        draw_lucide(
                            painter,
                            egui::Rect::from_center_size(
                                egui::pos2(rect.center().x, rect.top() + 16.0),
                                egui::vec2(18.0, 18.0),
                            ),
                            *icon,
                            fg,
                        );
                        painter.text(
                            egui::pos2(rect.center().x, rect.bottom() - 11.0),
                            egui::Align2::CENTER_CENTER,
                            *tip,
                            egui::FontId::proportional(if tip.chars().count() > 9 { 8.5 } else { 10.0 }),
                            fg,
                        );
                        if resp.on_hover_text(*tip).clicked() {
                            match i {
                                // clicar no rail reabre o painel
                                0 => { self.left_mode = 0; self.set_left_collapsed(false); }
                                1 => { self.left_mode = 1; self.set_left_collapsed(false); }
                                2 => { self.left_mode = 3; self.set_left_collapsed(false); }
                                3 => { self.left_mode = 4; self.set_left_collapsed(false); }
                                4 => { self.left_mode = 2; self.set_left_collapsed(false); }
                                5 => { self.left_mode = 5; self.set_left_collapsed(false); }
                                6 => { self.left_mode = 6; self.set_left_collapsed(false); }
                                _ => self.settings_open = true,
                            }
                        }
                        ui.add_space(6.0);
                    }
                });
            });
    }

    /// Recolhe/expande o painel esquerdo e persiste, igual ao
    /// direito: deslize suave se animações ligadas.
    fn set_left_collapsed(&mut self, collapsed: bool) {
        if self.left_collapsed != collapsed {
            self.left_collapsed = collapsed;
            LEFT_COLLAPSED.store(collapsed, Ordering::Relaxed);
            save_prefs(ui_zoom());
            self.left_slide = if anim_sidebar_on() {
                Some((self.left_current_w, Instant::now()))
            } else {
                None
            };
        }
    }

    fn set_overlap_mode(&mut self, overlap: bool) {
        self.overlap_mode = overlap;
        OVERLAP_MODE.store(overlap, Ordering::Relaxed);
        save_prefs(ui_zoom());
        self.status = if overlap {
            "modo Overlapar: arrastar pra cima do vizinho cria crossfade em X".into()
        } else {
            "modo Encaixar: arrastar encosta no vizinho, sem sobrepor".into()
        };
    }

    /// Seletor Encaixar/Overlapar (toolbar da timeline e Ferramentas).
    fn overlap_mode_selector(&mut self, ui: &mut egui::Ui, icon_only: bool) {
        for (value, icon, label, hover) in [
            (false, LIcon::Magnet, "Encaixar", "arrastar encosta/gruda no vizinho, sem sobrepor"),
            (true, LIcon::Blend, "Overlapar", "arrastar pra cima do vizinho sobrepõe com crossfade em X"),
        ] {
            let active = self.overlap_mode == value;
            let resp = if icon_only {
                lucide_icon_button(ui, icon, active, true, label)
                    .on_hover_text(format!("{label}: {hover}"))
            } else {
                lucide_button(ui, icon, label, active, true).on_hover_text(hover)
            };
            if resp.clicked() && !active {
                self.set_overlap_mode(value);
            }
        }
    }

    fn left_panel(&mut self, ctx: &egui::Context) {
        // trocar de painel no rail desliza a largura e faz fade do
        // conteúdo (toggle "barra lateral"/"painel e abas")
        if self.left_mode != 5 && self.text_preset_preview.is_some() {
            self.text_preset_preview = None;
            self.last_sig.clear();
        }
        if self.left_mode != self.left_prev_mode {
            self.left_prev_mode = self.left_mode;
            self.left_switch_at = if anim_sidebar_on() || anim_tabs_on() {
                Some(Instant::now())
            } else {
                None
            };
        }
        let progress = match self.left_switch_at {
            Some(at) => {
                let k = at.elapsed().as_secs_f32() / 0.26;
                if k >= 1.0 {
                    self.left_switch_at = None;
                    1.0
                } else {
                    ctx.request_repaint();
                    k
                }
            }
            None => 1.0,
        };
        // recolher/expandir desliza entre a faixa fina (36) e a
        // largura expandida, igual ao painel direito
        let target = left_panel_target_width(self.left_collapsed, self.left_panel_w);
        let (slide_w, slide_settled) = match self.left_slide {
            Some((from, at)) if anim_sidebar_on() => {
                let k = at.elapsed().as_secs_f32() / 0.30;
                if k >= 1.0 {
                    self.left_slide = None;
                    (target, true)
                } else {
                    ctx.request_repaint();
                    (slide_width(from, target, k), false)
                }
            }
            _ => {
                self.left_slide = None;
                (target, true)
            }
        };
        let settled = progress >= 1.0 && slide_settled;
        let width = if self.left_collapsed || !slide_settled {
            slide_w
        } else if anim_sidebar_on() {
            slide_width((self.left_panel_w - LEFT_COLLAPSED_WIDTH).max(LEFT_PANEL_MIN), self.left_panel_w, progress)
        } else {
            self.left_panel_w
        };
        self.left_current_w = width;
        let opacity = if anim_tabs_on() {
            0.15 + 0.85 * ease_out(progress)
        } else {
            1.0
        };
        let panel = egui::SidePanel::left("left").frame(
            egui::Frame::default().fill(panel()).inner_margin(egui::Margin::same(4)),
        );
        let panel = if settled && !self.left_collapsed {
            panel
                .resizable(true)
                .default_width(self.left_panel_w)
                .width_range(LEFT_PANEL_MIN..=520.0)
        } else {
            panel.resizable(false).exact_width(width)
        };
        let resp = panel.show(ctx, |ui| {
              if width < LEFT_COLLAPSED_WIDTH + 8.0 {
                  // faixa fina (recolhido): só o botão de mostrar.
                  // Expandido no mínimo novo (110) mostra o conteúdo.
                  let btn = egui::Button::new(
                      egui::RichText::new(">>").size(16.0).strong().color(on_accent()),
                  )
                  .fill(accent())
                  .corner_radius(egui::CornerRadius::ZERO)
                  .min_size(egui::vec2(42.0, 48.0));
                  if ui
                      .add(btn)
                      .on_hover_text("Mostrar painel esquerdo (mídia, presets, gerar...) — Ctrl+Shift+B")
                      .clicked()
                  {
                      self.set_left_collapsed(false);
                  }
                  return;
              }
              // altura FIXA: with_layout sem limite ocupava o painel
              // inteiro e empurrava o conteúdo pra fora (painel vazio)
              ui.allocate_ui_with_layout(
                  egui::vec2(ui.available_width(), 26.0),
                  egui::Layout::right_to_left(egui::Align::Center),
                  |ui| {
                  let btn = egui::Button::new(
                      egui::RichText::new("<<").strong().color(text()),
                  )
                  .fill(panel2())
                  .stroke(egui::Stroke::new(1.0_f32, muted()))
                  .corner_radius(egui::CornerRadius::ZERO)
                  .min_size(egui::vec2(36.0, 26.0));
                  if ui
                      .add(btn)
                      .on_hover_text("Recolher painel esquerdo — a prévia ganha largura (Ctrl+Shift+B)")
                      .clicked()
                  {
                      self.set_left_collapsed(true);
                  }
              });
              ui.set_opacity(opacity);
              egui::ScrollArea::both().id_salt("left-scroll").auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().slider_width = (ui.available_width() - 90.0).clamp(50.0, 190.0);
                if self.left_mode == 5 {
                    section(ui, "TEXTO");
                    let sel = self.selected.filter(|&i| i < self.project.clips.len());
                    match sel {
                        None => {
                            ui.label(egui::RichText::new("seleciona um clipe pra escrever nele, ou clica num gerador aqui embaixo").color(muted()));
                        }
                        Some(sel) => {
                            ui.label(egui::RichText::new(format!("clipe: {}", self.project.clips[sel].name)).small().color(muted()));
                            ui.add_space(4.0);
                            {
                                let clip = &mut self.project.clips[sel];
                                ui.add(
                                    egui::TextEdit::multiline(&mut clip.text)
                                        .hint_text("escreve o texto aqui…")
                                        .desired_rows(3)
                                        .desired_width(f32::INFINITY),
                                );
                                ui.horizontal(|ui| {
                                    ui.label("Tamanho");
                                    ui.add(egui::Slider::new(&mut clip.text_size, 20.0..=160.0));
                                });
                                ui.horizontal_wrapped(|ui| {
                                    ui.label("Posição");
                                    for (pos, name) in [(TextPos::Top, "em cima"), (TextPos::Center, "centro"), (TextPos::Bottom, "embaixo")] {
                                        if ui.selectable_label(clip.text_pos == pos, name).clicked() {
                                            clip.text_pos = pos;
                                        }
                                    }
                                });
                                ui.horizontal_wrapped(|ui| {
                                    ui.label("Cor");
                                    for (name, rgb) in [
                                        ("branco", [255, 255, 255]),
                                        ("preto", [0, 0, 0]),
                                        ("magenta", [255, 46, 166]),
                                        ("ciano", [34, 211, 238]),
                                        ("amarelo", [250, 204, 21]),
                                        ("verde brat", [138, 206, 0]),
                                    ] {
                                        let btn = egui::Button::new("■")
                                            .fill(egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]))
                                            .small();
                                        if ui.add(btn).on_hover_text(name).clicked() {
                                            clip.text_color = rgb;
                                        }
                                    }
                                    ui.color_edit_button_srgb(&mut clip.text_color);
                                });
                                ui.horizontal_wrapped(|ui| {
                                    ui.checkbox(&mut clip.text_bg, "fundo escuro");
                                    ui.label("Animação");
                                    egui::ComboBox::from_id_salt("textanim-panel")
                                        .selected_text(match clip.text_anim {
                                            TextAnim::None => "nenhuma",
                                            TextAnim::Pulse => "pulsar",
                                            TextAnim::Glitch => "glitch",
                                            TextAnim::SlideUp => "subir",
                                            TextAnim::Typewriter => "digitando",
                                        })
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(&mut clip.text_anim, TextAnim::None, "nenhuma");
                                            ui.selectable_value(&mut clip.text_anim, TextAnim::Pulse, "pulsar");
                                            ui.selectable_value(&mut clip.text_anim, TextAnim::Glitch, "glitch");
                                            ui.selectable_value(&mut clip.text_anim, TextAnim::SlideUp, "subir");
                                            ui.selectable_value(&mut clip.text_anim, TextAnim::Typewriter, "digitando");
                                        });
                                });
                                // fonte instalada com busca
                                ui.horizontal(|ui| {
                                    ui.label("Fonte");
                                    let current_name = if clip.text_font.trim().is_empty() {
                                        "cybergrunge".to_string()
                                    } else {
                                        std::path::Path::new(&clip.text_font)
                                            .file_stem()
                                            .map(|s| s.to_string_lossy().replace(['-', '_'], " "))
                                            .unwrap_or_else(|| clip.text_font.clone())
                                    };
                                    egui::ComboBox::from_id_salt("text-font-panel")
                                        .selected_text(current_name)
                                        .width(190.0)
                                        .height(340.0)
                                        .show_ui(ui, |ui| {
                                            let search_id = egui::Id::new("font-search-panel");
                                            let mut query: String = ui.memory(|m| m.data.get_temp(search_id)).unwrap_or_default();
                                            if ui.add(egui::TextEdit::singleline(&mut query).hint_text("buscar fonte...").desired_width(220.0)).changed() {
                                                ui.memory_mut(|m| m.data.insert_temp(search_id, query.clone()));
                                            }
                                            if ui.selectable_label(clip.text_font.trim().is_empty(), "cybergrunge (bitmap)").clicked() {
                                                clip.text_font.clear();
                                            }
                                            let q = query.trim().to_lowercase();
                                            let mut shown = 0;
                                            for f in crate::font::system_fonts() {
                                                if shown >= 250 { break; }
                                                if !q.is_empty() && !f.name.to_lowercase().contains(&q) { continue; }
                                                shown += 1;
                                                let path = f.path.to_string_lossy().into_owned();
                                                if ui.selectable_label(clip.text_font == path, &f.name).clicked() {
                                                    clip.text_font = path;
                                                }
                                            }
                                            if shown == 0 {
                                                ui.label(egui::RichText::new("nenhuma fonte encontrada").small().color(muted()));
                                            }
                                        });
                                });
                            }
                        }
                    }
                    // clipe Brat selecionado: edita na mesma
                    // janela do GERAR (igual à Capa 3D)
                    if let Some(i) = sel.filter(|&i| {
                        self.project.clips[i].text_preset == TextPreset::Brat
                    }) {
                        ui.add_space(8.0);
                        section(ui, "BRAT");
                        ui.label(egui::RichText::new("texto, modo e automação de velocidade ficam na janela do Brat").small().color(muted()));
                        let btn = egui::Button::new(
                            egui::RichText::new("Editar Brat...").strong().color(egui::Color32::BLACK),
                        )
                        .fill(egui::Color32::from_rgb(138, 206, 0))
                        .min_size(egui::vec2(ui.available_width(), 34.0));
                        if ui.add(btn).clicked() {
                            self.open_brat_window(Some(i));
                        }
                    }
                    ui.add_space(8.0);
                    section(ui, "GERADORES DE TEXTO");
                    ui.label(egui::RichText::new("estilo Movie Maker — passa o mouse pra preview (não cria nada), clica uma vez pra criar o clipe no playhead, na V2–V5 livre").small().color(muted()));
                    ui.add_space(4.0);
                    // toggle do fundo: decide o nascimento do próximo
                    // gerador e edita o clipe de texto selecionado
                    let sel_text = sel.filter(|&i| self.project.clips[i].kind == MediaKind::Text);
                    let sel_brat = sel_text
                        .map(|i| self.project.clips[i].text_preset == TextPreset::Brat)
                        .unwrap_or(false);
                    let mut transparent = sel_text
                        .map(|i| self.project.clips[i].text_transparent_bg)
                        .unwrap_or(self.text_transparent_next);
                    let before_transparent = transparent;
                    ui.add_enabled(
                        !sel_brat,
                        egui::Checkbox::new(&mut transparent, "fundo transparente"),
                    )
                    .on_hover_text("ligado: só o texto sobre o vídeo de baixo · desligado: fundo escuro opaco");
                    if sel_brat {
                        ui.label(egui::RichText::new("Brat mantém o fundo verde da capa").small().color(muted()));
                    }
                    if transparent != before_transparent {
                        if let Some(i) = sel_text {
                            self.project.clips[i].text_transparent_bg = transparent;
                        }
                        self.text_transparent_next = transparent;
                        self.last_sig.clear();
                    }
                    ui.add_space(4.0);
                    let current_preset = sel.map(|i| self.project.clips[i].text_preset);
                    let mut create_preset: Option<TextPreset> = None;
                    let mut hover_preset: Option<TextPreset> = None;
                    for &preset in TextPreset::all() {
                        let active = current_preset == Some(preset)
                            && sel_text.is_some();
                        let (fill, fg) = if preset == TextPreset::Brat {
                            (egui::Color32::from_rgb(138, 206, 0), egui::Color32::BLACK)
                        } else if active {
                            (accent(), on_accent())
                        } else {
                            (panel2(), text())
                        };
                        let btn = egui::Button::new(
                            egui::RichText::new(format!("{}\n{}", preset.label(), preset.desc()))
                                .size(12.0)
                                .color(fg),
                        )
                        .fill(fill)
                        .min_size(egui::vec2(ui.available_width(), 46.0));
                        let resp = ui.add(btn);
                        if resp.hovered() {
                            // preview só visual na prévia:
                            // hover NUNCA cria clipe
                            hover_preset = Some(preset);
                        }
                        if resp.clicked() {
                            create_preset = Some(preset);
                        }
                        ui.add_space(4.0);
                    }
                    if current_preset.map_or(false, |p| p != TextPreset::None)
                        && ui.button("Tirar gerador (texto normal)").clicked()
                    {
                        if let Some(i) = sel {
                            self.snapshot();
                            self.project.clips[i].apply_text_preset(TextPreset::None);
                            self.last_sig.clear();
                            self.status = "gerador removido — texto normal".into();
                        }
                    }
                    if self.text_preset_preview != hover_preset {
                        self.text_preset_preview = hover_preset;
                        self.last_sig.clear();
                    }
                    if let Some(preset) = create_preset {
                        self.create_text_clip(preset);
                    }
                    return;
                }
                if self.left_mode == 4 {
                    section(ui, "TRANSIÇÕES");
                    ui.label(egui::RichText::new("arrasta a transição pra timeline (no início ou entre dois clipes da V1) — ou clica nela e depois clica na timeline onde quer aplicar").small().color(muted()));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Duração");
                        ui.add(egui::Slider::new(&mut self.join_dur, 0.1..=3.0).suffix("s"));
                    });
                    ui.add_space(6.0);
                    let sel = self.selected.filter(|&i| i < self.project.clips.len());
                    let current = sel.map(|i| {
                        let c = &self.project.clips[i];
                        if c.join_transition != Transition::None {
                            c.join_transition
                        } else {
                            c.transition
                        }
                    });
                    if let Some(kind) = self.armed_transition {
                        ui.label(
                            egui::RichText::new(format!(
                                "{} armada — clica na timeline no início ou entre dois clipes pra aplicar (clica nela de novo pra cancelar)",
                                kind.label()
                            ))
                            .small()
                            .color(accent_light()),
                        );
                        ui.add_space(4.0);
                    }
                    let mut apply: Option<Transition> = None;
                    for (kind, desc) in [
                        (Transition::Fade, "crossfade: os dois clipes se misturam"),
                        (Transition::Wipe, "borda varre da esquerda pra direita"),
                        (Transition::Slide, "o clipe novo desliza sobre o anterior"),
                        (Transition::Zoom, "o novo chega ampliado e assenta"),
                        (Transition::Flash, "clarão branco no meio da junção"),
                        (Transition::Glitch, "o novo entra glitchado e resolve"),
                        (Transition::PagePeel, "imagem descolada revelando a outra"),
                        (Transition::StickerPeel, "arrancando um adesivo, verso branco"),
                        (Transition::PageCurl, "página de livro virando"),
                        (Transition::StarWipe, "estrela expandindo e substituindo"),
                        (Transition::HeartWipe, "a próxima aparece dentro de um coração"),
                        (Transition::Checker, "quadradinhos revelando a próxima"),
                        (Transition::ClockWipe, "varredura circular igual relógio"),
                        (Transition::Blinds, "persianas revelando em faixas"),
                        (Transition::Spiral, "espiral girando e abrindo"),
                        (Transition::Iris, "círculo abrindo igual lente de câmera"),
                    ] {
                        let active = current == Some(kind) || self.armed_transition == Some(kind);
                        // item arrastável: solta na timeline entre
                        // dois clipes da V1 (payload Transition);
                        // clique continua aplicando no selecionado
                        let (rect, resp) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 46.0),
                            egui::Sense::click_and_drag(),
                        );
                        resp.dnd_set_drag_payload(kind);
                        let painter = ui.painter_at(rect);
                        painter.rect_filled(
                            rect,
                            0.0,
                            if active { accent() } else { panel2() },
                        );
                        if resp.hovered() || resp.dragged() {
                            painter.rect_stroke(
                                rect,
                                0.0,
                                egui::Stroke::new(1.5_f32, accent_light()),
                                egui::StrokeKind::Inside,
                            );
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                        }
                        let fg = if active { on_accent() } else { text() };
                        let clip_painter = painter.with_clip_rect(rect);
                        clip_painter.text(
                            egui::pos2(rect.min.x + 10.0, rect.min.y + 7.0),
                            egui::Align2::LEFT_TOP,
                            kind.label(),
                            egui::FontId::proportional(12.5),
                            fg,
                        );
                        clip_painter.text(
                            egui::pos2(rect.min.x + 10.0, rect.min.y + 25.0),
                            egui::Align2::LEFT_TOP,
                            desc,
                            egui::FontId::proportional(11.0),
                            if active { fg } else { muted() },
                        );
                        if resp.clicked() {
                            apply = Some(kind);
                        }
                        ui.add_space(4.0);
                    }
                    if current.map_or(false, |c| c != Transition::None)
                        && ui.button("Tirar transição (corte seco)").clicked()
                    {
                        apply = Some(Transition::None);
                    }
                    if let Some(kind) = apply {
                        if kind == Transition::None {
                            if let Some(i) = sel {
                                self.apply_join_transition(i, kind);
                            }
                        } else if self.armed_transition == Some(kind) {
                            self.armed_transition = None;
                            self.status = "transição desarmada".into();
                        } else {
                            // clique arma: o próximo clique na
                            // timeline aplica (arrastar também vale)
                            self.armed_transition = Some(kind);
                            self.status = format!(
                                "{} armada — clica na timeline no início ou entre dois clipes pra aplicar",
                                kind.label()
                            );
                        }
                    }
                    return;
                }

                if self.left_mode == 6 {
                    section(ui, "EDIÇÃO RAPIDA");
                    ui.label(egui::RichText::new("ferramentas pra editar rápido, sem montar na mão").small().color(muted()));
                    ui.add_space(6.0);
                    // lista de ferramentas da área, igual ao GERAR:
                    // novas ferramentas entram aqui como itens
                    for (kind, name, desc) in [
                        (0u8, "Edição Dinâmica", "corta pausas/silêncios longos, vídeo e áudio juntos"),
                    ] {
                        let active = self.rapid_tool == kind;
                        let (fill, fg) = if active {
                            (accent(), on_accent())
                        } else {
                            (panel2(), text())
                        };
                        let btn = egui::Button::new(
                            egui::RichText::new(format!("{name}\n{desc}")).size(12.0).color(fg),
                        )
                        .fill(fill)
                        .min_size(egui::vec2(ui.available_width(), 46.0));
                        if ui.add(btn).clicked() {
                            self.rapid_tool = kind;
                        }
                        ui.add_space(4.0);
                    }
                    ui.add_space(4.0);
                    if self.rapid_tool == 0 {
                    section(ui, "EDIÇÃO DINÂMICA");
                    ui.label("analisa o áudio e corta as pausas/silêncios longos, vídeo e áudio juntos — os pedaços encostam na timeline");
                    ui.add_space(6.0);
                    match self.dyn_target() {
                        Some(sel) => {
                            ui.label(format!("clipe: {}", self.project.clips[sel].name));
                        }
                        None => {
                            ui.label(egui::RichText::new("seleciona um clipe com áudio na timeline").color(muted()));
                        }
                    }
                    ui.add_space(4.0);
                    let mut changed = false;
                    ui.horizontal(|ui| {
                        ui.label("Pausa mínima");
                        changed |= ui
                            .add(egui::Slider::new(&mut self.dyn_min_silence, 0.5..=10.0).suffix("s"))
                            .changed();
                    });
                    ui.horizontal(|ui| {
                        ui.label("Limiar de silêncio");
                        changed |= ui
                            .checkbox(&mut self.dyn_auto_threshold, "Auto")
                            .changed();
                        if self.dyn_auto_threshold {
                            match self.dyn_auto_value {
                                Some(v) => ui.label(format!("auto: {v:.0} dB")),
                                None => ui.label(egui::RichText::new("auto: analisa pra calcular").color(muted())),
                            };
                        } else {
                            changed |= ui
                                .add(egui::Slider::new(&mut self.dyn_threshold_db, -60.0..=-20.0).suffix(" dB"))
                                .changed();
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Folga nas pontas");
                        ui.add(egui::Slider::new(&mut self.dyn_padding, 0.0..=1.0).suffix("s"));
                    });
                    if changed {
                        // limiar/pausa mínima mudam a análise: pede outra
                        self.dyn_analysis = None;
                    }
                    ui.label(egui::RichText::new("limiar mais alto (ex.: -25 dB) trata som baixo como silêncio; mais baixo (-50 dB) só corta silêncio de verdade").small().color(muted()));
                    ui.add_space(6.0);
                    let analyzing = self.dyn_rx.is_some();
                    if ui
                        .add_enabled(
                            !analyzing && self.dyn_target().is_some(),
                            egui::Button::new(if analyzing {
                                "Analisando o áudio..."
                            } else {
                                "Analisar pausas"
                            })
                            .min_size(egui::vec2(ui.available_width(), 34.0)),
                        )
                        .clicked()
                    {
                        self.dyn_analyze();
                    }
                    if let Some((clip_id, pauses)) = self.dyn_analysis.clone() {
                        ui.add_space(8.0);
                        if pauses.is_empty() {
                            ui.label("nenhuma pausa longa achada com esses ajustes");
                        } else {
                            let ranges = self.dyn_cut_ranges(&pauses);
                            let removed_secs: f64 = ranges.iter().map(|(a, b)| b - a).sum();
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} pausa(s) achada(s) · {:.1}s saem da timeline",
                                    pauses.len(),
                                    removed_secs
                                ))
                                .strong(),
                            );
                            let clip_start = self
                                .project
                                .clips
                                .iter()
                                .position(|c| c.id == clip_id)
                                .map(|i| self.project.clip_start(i))
                                .unwrap_or(0.0);
                            for (n, (a, b)) in pauses.iter().take(12).enumerate() {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{}. {} → {} ({:.1}s de pausa)",
                                        n + 1,
                                        fmt_time(clip_start + a),
                                        fmt_time(clip_start + b),
                                        b - a
                                    ))
                                    .small()
                                    .color(muted()),
                                );
                            }
                            if pauses.len() > 12 {
                                ui.label(egui::RichText::new(format!("... e mais {}", pauses.len() - 12)).small().color(muted()));
                            }
                            ui.add_space(6.0);
                            let btn = egui::Button::new(
                                egui::RichText::new(format!(
                                    "Cortar {} pausa(s)",
                                    ranges.len()
                                ))
                                .strong()
                                .color(on_accent()),
                            )
                            .fill(accent())
                            .min_size(egui::vec2(ui.available_width(), 36.0));
                            if ui.add_enabled(!ranges.is_empty(), btn).clicked() {
                                self.dyn_apply();
                            }
                            ui.label(egui::RichText::new("dá pra desfazer com Ctrl+Z").small().color(muted()));
                        }
                    }
                    }
                    return;
                }
                if self.left_mode == 3 {
                    section(ui, "GERAR");
                    ui.label(egui::RichText::new("cria mídia nova e coloca na timeline").small().color(muted()));
                    ui.add_space(6.0);
                    // ordem alfabética, botões discretos (visual limpo)
                    for (kind, name, desc) in [
                        (5u8, "Brat", "verde brat, palavra por palavra igual à trend"),
                        (0, "Capa 3D", "frente, verso e lombada girando em 3D"),
                        (6, "CD 3D", "caixa de CD com a capa girando inclinada, sem fundo"),
                        (2, "Contagem regressiva", "5, 4, 3, 2, 1 em roxo"),
                        (7, "Disco na capa", "capa com disco de vinil/CD saindo pela direita, sem fundo"),
                        (1, "Fundo animado", "gradiente roxo que respira + grão, 5s"),
                        (3, "Texto animado", "texto subindo sobre fundo escuro, 4s"),
                        (4, "Visualizer da música", "estilo escolhido abaixo, do clipe de áudio selecionado"),
                    ] {
                        let enabled = self.gen_rx.is_none();
                        let (rect, resp) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 40.0),
                            if enabled { egui::Sense::click() } else { egui::Sense::hover() },
                        );
                        let hovered = enabled && resp.hovered();
                        let painter = ui.painter();
                        painter.rect_filled(rect, 0.0, panel2());
                        if hovered {
                            painter.rect_stroke(
                                rect,
                                0.0,
                                egui::Stroke::new(1.0, accent_light()),
                                egui::StrokeKind::Inside,
                            );
                        }
                        painter.text(
                            egui::pos2(rect.left() + 10.0, rect.top() + 5.0),
                            egui::Align2::LEFT_TOP,
                            name,
                            egui::FontId::proportional(12.5),
                            if hovered { accent_light() } else { text() },
                        );
                        painter.text(
                            egui::pos2(rect.left() + 10.0, rect.top() + 22.0),
                            egui::Align2::LEFT_TOP,
                            desc,
                            egui::FontId::proportional(11.0),
                            muted(),
                        );
                        if enabled && resp.on_hover_text(format!("{name} — {desc}")).clicked() {
                            if kind == 0 {
                                self.cover_open = true;
                            } else if kind == 6 {
                                self.cd_open = true;
                            } else if kind == 7 {
                                self.disc_open = true;
                            } else if kind == 5 {
                                self.open_brat_window(None);
                            } else {
                                self.generate(kind);
                            }
                        }
                        ui.add_space(4.0);
                        if kind == 4 {
                            ui.horizontal(|ui| {
                                ui.label("Estilo");
                                egui::ComboBox::from_id_salt("gen-visual")
                                    .selected_text(self.gen_visual.label())
                                    .show_ui(ui, |ui| {
                                        for &style in AudioVisual::all() {
                                            ui.selectable_value(
                                                &mut self.gen_visual,
                                                style,
                                                style.label(),
                                            );
                                        }
                                    });
                            });
                            ui.add_space(4.0);
                        }
                        if kind == 3 {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.gen_text)
                                    .hint_text("texto do clipe animado...")
                                    .desired_width(f32::INFINITY),
                            );
                            ui.add_space(4.0);
                        }
                    }
                    if self.gen_rx.is_some() {
                        ui.label(egui::RichText::new("gerando...").color(muted()));
                    }
                    return;
                }
                if self.left_mode == 2 {
                    section(ui, "FERRAMENTAS");
                    ui.add_space(4.0);
                    for (i, (icon, name, desc)) in [
                        (LIcon::MousePointer2, "Selecionar (E)", "mover clipes na timeline"),
                        (LIcon::Scissors, "Cortar (C)", "lâmina: clica no clipe pra cortar"),
                        (LIcon::Crop, "Crop", "recorte livre no inspector"),
                        (LIcon::Type, "Texto", "legenda do clipe no inspector"),
                        (LIcon::Maximize2, "Mover / Transformar", "Ctrl+T: escala e posição"),
                        (LIcon::Snowflake, "Congelar frame", "frame parado vira clipe"),
                        (LIcon::VolumeX, "Mute (T)", "clica num clipe pra mutar/desmutar"),
                        (LIcon::MoveHorizontal, "Slip (S)", "arrasta: desliza o conteúdo dentro do clipe"),
                        (LIcon::Pencil, "Desenhar (P)", "clica: coloca uma cópia do selecionado"),
                        (LIcon::Eraser, "Apagar (D)", "clica num clipe pra apagar"),
                        (LIcon::Search, "Zoom (Z)", "clica aproxima, Alt+clique afasta"),
                        (LIcon::Axe, "Chop", "fatia o clipe nas batidas detectadas"),
                        (LIcon::Paintbrush, "Pintar (B)", "arrasta: pinta cópias do selecionado"),
                        (LIcon::Play, "Playback (Y)", "clica: toca a partir dali"),
                    ]
                    .iter()
                    .enumerate()
                    {
                        let active = self.tool == i as u8;
                        let (rect, resp) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 42.0),
                            egui::Sense::click(),
                        );
                        let fg = if active {
                            on_accent()
                        } else if resp.hovered() {
                            accent_light()
                        } else {
                            text()
                        };
                        let painter = ui.painter();
                        painter.rect_filled(rect, 0.0, if active { accent() } else { panel2() });
                        draw_lucide(
                            painter,
                            egui::Rect::from_center_size(
                                egui::pos2(rect.left() + 19.0, rect.center().y),
                                egui::vec2(18.0, 18.0),
                            ),
                            *icon,
                            fg,
                        );
                        painter.text(
                            egui::pos2(rect.left() + 36.0, rect.top() + 6.0),
                            egui::Align2::LEFT_TOP,
                            *name,
                            egui::FontId::proportional(12.5),
                            fg,
                        );
                        painter.text(
                            egui::pos2(rect.left() + 36.0, rect.top() + 23.0),
                            egui::Align2::LEFT_TOP,
                            *desc,
                            egui::FontId::proportional(11.0),
                            if active { on_accent() } else { muted() },
                        );
                        if resp.on_hover_text(format!("{name} — {desc}")).clicked() {
                            self.tool = i as u8;
                            match i {
                                1 | 6 | 7 | 8 | 9 | 10 | 11 | 12 | 13 => self.set_tool(i as u8),
                                2 => self.open_right_tab(ctx, 0),
                                3 => self.left_mode = 5,
                                4 => self.enter_transform(),
                                5 => self.freeze_frame(),
                                _ => {}
                            }
                        }
                        ui.add_space(4.0);
                    }
                    ui.separator();
                    ui.label("Duração do frame congelado");
                    ui.add(egui::Slider::new(&mut self.freeze_secs, 0.5..=10.0).suffix("s"));
                    ui.separator();
                    ui.horizontal(|ui| {
                        lucide_label(ui, LIcon::Magnet);
                        ui.checkbox(&mut self.snap_on, "Ímã (snap) na timeline — Backspace alterna, Alt segurado desliga");
                    });
                    ui.horizontal(|ui| {
                        ui.label("Arrastar clipe:");
                        self.overlap_mode_selector(ui, false);
                    });
                    let mic_label = if self.mic_rec.is_some() { "Parar gravação" } else { "Gravar do microfone" };
                    if lucide_button(ui, LIcon::Mic, mic_label, self.mic_rec.is_some(), true)
                        .on_hover_text("gravar do microfone direto na timeline")
                        .clicked()
                    {
                        self.toggle_mic();
                    }
                    if let Some(rec) = &self.mic_rec {
                        ui.label(format!("gravando há {:.0}s", rec.started.elapsed().as_secs_f64()));
                        ui.ctx().request_repaint();
                    }
                    return;
                }
                if self.left_mode == 0 {
                    // MEDIA LIBRARY (referência): categorias + grade
                    ui.horizontal(|ui| {
                        section(ui, "MÍDIA");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("+").on_hover_text("importar mídia").clicked() {
                                let mut all: Vec<&str> = Vec::new();
                                all.extend(VIDEO_EXTS);
                                all.extend(IMAGE_EXTS);
                                all.extend(AUDIO_EXTS);
                                all.push("gif");
                                if let Some(paths) = rfd::FileDialog::new()
                                    .add_filter("Tudo (vídeo/imagem/GIF/áudio)", &all)
                                    .pick_files()
                                {
                                    self.add_files(paths);
                                }
                            }
                        });
                    });
                    ui.add_space(4.0);
                    // biblioteca = uma entrada por arquivo; cópia
                    // duplicada/vinculada na timeline não repete a
                    // mídia aqui nem infla os contadores
                    let library = self.project.media_library_indices();
                    let n = library.len();
                    let nv = library.iter().filter(|&&i| self.project.clips[i].kind == MediaKind::Video).count();
                    let na = library.iter().filter(|&&i| self.project.clips[i].kind == MediaKind::Audio).count();
                    let ni = library.iter().filter(|&&i| matches!(self.project.clips[i].kind, MediaKind::Image | MediaKind::Gif)).count();
                    for (label, count) in [
                        ("Tudo", n),
                        ("Vídeo", nv),
                        ("Áudio", na),
                        ("Imagens", ni),
                    ] {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(label).color(text()));
                            ui.label(egui::RichText::new(format!("({count})")).color(muted()));
                        });
                    }
                    ui.add_space(8.0);
                    if library.is_empty() {
                        ui.label(egui::RichText::new("nenhuma mídia ainda —\narrasta pra janela ou clica no +").color(muted()));
                    }
                    // destaca a mídia mesmo se quem tá selecionado
                    // na timeline é uma cópia duplicada dela
                    let selected_path = self
                        .selected
                        .and_then(|i| self.project.clips.get(i))
                        .map(|c| c.path.clone());
                    let mut goto: Option<usize> = None;
                    egui::Grid::new("media-grid").num_columns(2).spacing([6.0, 6.0]).show(ui, |ui| {
                        for (pos, &i) in library.iter().enumerate() {
                            let clip = &self.project.clips[i];
                            let selected = selected_path.as_ref() == Some(&clip.path);
                            let (rect, resp) = ui.allocate_exact_size(
                                egui::vec2(112.0, 72.0),
                                egui::Sense::click_and_drag(),
                            );
                            resp.dnd_set_drag_payload(i);
                            let painter = ui.painter_at(rect);
                            painter.rect_filled(rect, 0.0, panel2());
                            if let Some(tex) = self.thumbs.get(&clip.id) {
                                painter.image(
                                    tex.id(),
                                    rect,
                                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                                    egui::Color32::WHITE,
                                );
                            } else {
                                painter.text(
                                    rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    clip.kind.badge(),
                                    egui::FontId::proportional(20.0),
                                    muted(),
                                );
                            }
                            painter.rect_stroke(
                                rect,
                                0.0,
                                egui::Stroke::new(if selected { 2.0_f32 } else { 1.0_f32 }, if selected { accent() } else { border() }),
                                egui::StrokeKind::Inside,
                            );
                            painter.with_clip_rect(rect).text(
                                egui::pos2(rect.min.x + 4.0, rect.max.y - 15.0),
                                egui::Align2::LEFT_TOP,
                                &clip.name,
                                egui::FontId::proportional(10.5),
                                egui::Color32::WHITE,
                            );
                            if resp.clicked() {
                                goto = Some(i);
                            }
                            if pos % 2 == 1 {
                                ui.end_row();
                            }
                        }
                    });
                    if let Some(i) = goto {
                        self.selected = Some(i);
                        let start = self.project.clip_start(i);
                        self.seek(start);
                    }
                    return;
                }
                section(ui, "SINCRONIZADO NA BATIDA");
                {
                    let music_options: Vec<usize> = self
                        .project
                        .clips
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| c.has_audio)
                        .map(|(i, _)| i)
                        .collect();
                    if music_options.is_empty() {
                        ui.label("importa uma música pra sincronizar o zoom nas batidas");
                    } else {
                        if self.beat_music_clip.map_or(true, |i| !music_options.contains(&i)) {
                            self.beat_music_clip = Some(music_options[0]);
                        }
                        ui.label("música:");
                        let current = self.beat_music_clip.unwrap();
                        egui::ComboBox::from_id_salt("beat-music")
                            .selected_text(format!(
                                "{} ({})",
                                self.project.clips[current].name,
                                track_name(self.project.clips[current].track)
                            ))
                            .show_ui(ui, |ui| {
                                for &i in &music_options {
                                    let label = format!(
                                        "{} ({})",
                                        self.project.clips[i].name,
                                        track_name(self.project.clips[i].track)
                                    );
                                    if ui
                                        .selectable_label(self.beat_music_clip == Some(i), label)
                                        .clicked()
                                    {
                                        self.beat_music_clip = Some(i);
                                    }
                                }
                            });
                        if self.beat_rx.is_some() {
                            ui.label("detectando batidas...");
                        } else if ui.button("Sincronizar na batida").clicked() {
                            self.beat_preset_sync();
                        }
                        ui.label(
                            egui::RichText::new(
                                "pulso de zoom no clipe de vídeo selecionado (ou no primeiro da V1)",
                            )
                            .small()
                            .color(muted()),
                        );
                        if !self.beat_markers.is_empty() {
                            ui.label(format!(
                                "{} batidas · ~{:.0} BPM",
                                self.beat_markers.len(),
                                self.beat_bpm
                            ));
                        }
                    }
                }
                ui.add_space(6.0);
                ui.label(egui::RichText::new("PRESETS · 1 CLIQUE").strong().color(muted()));
                ui.add_space(4.0);
                let presets_scroll = egui::ScrollArea::vertical().id_salt("presets").max_height(430.0).show(ui, |ui| {
                    for (i, preset) in presets().iter().enumerate() {
                        let text = format!("{}\n{}", preset.name, preset.desc);
                        let btn = egui::Button::new(egui::RichText::new(text).size(13.0))
                            .fill(panel2())
                            .min_size(egui::vec2(ui.available_width(), 40.0));
                        if ui.add(btn).clicked() {
                            self.apply_preset(i);
                        }
                        ui.add_space(4.0);
                    }
                });
                capture_nested_scroll(ui, presets_scroll.inner_rect);
                section(ui, "MEUS PRESETS");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.preset_name)
                            .hint_text("nome do preset...")
                            .desired_width(130.0),
                    );
                    if ui.button("Salvar pilha").clicked() {
                        self.save_user_preset();
                    }
                });
                let mut apply_user: Option<usize> = None;
                let mut delete_user: Option<usize> = None;
                for (i, preset) in self.user_presets.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let btn = egui::Button::new(
                            egui::RichText::new(format!("{}\n{} efeito(s) — teu", preset.name, preset.effects.len())).size(12.0),
                        )
                        .fill(panel2())
                        .min_size(egui::vec2(ui.available_width() - 70.0, 36.0));
                        if ui.add(btn).clicked() {
                            apply_user = Some(i);
                        }
                        if ui.button("apagar").clicked() {
                            delete_user = Some(i);
                        }
                    });
                }
                if let Some(i) = apply_user {
                    self.apply_user_preset(i);
                }
                if let Some(i) = delete_user {
                    let removed = self.user_presets.remove(i);
                    save_user_presets(&self.user_presets);
                    self.status = format!("preset {} apagado", removed.name);
                }
                ui.horizontal(|ui| {
                    if ui.button("Aleatório").clicked() {
                        self.random_effects();
                    }
                    if ui.button("Limpar efeitos").clicked() {
                        if let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) {
                            self.snapshot();
                            self.project.clips[sel].effects.clear();
                        } else {
                            self.demo_effects.clear();
                        }
                        self.status = "efeitos limpos".into();
                    }
                });
                ui.separator();
                section(ui, "CLIPES");
                if self.project.clips.is_empty() {
                    ui.label("nenhum ainda — arrasta vídeo,\nimagem, GIF ou música pra cá");
                }
                let mut goto: Option<usize> = None;
                for (i, clip) in self.project.clips.iter().enumerate() {
                    let label = format!(
                        "{}. {} {}  ({:.1}s)",
                        i + 1,
                        clip.kind.badge(),
                        clip.name,
                        clip.duration()
                    );
                    let marked = self.selected == Some(i) || self.extra_selected.contains(&i);
                    if ui.selectable_label(marked, label).clicked() {
                        if ui.input(|inp| inp.modifiers.ctrl) {
                            if let Some(pos) = self.extra_selected.iter().position(|&x| x == i) {
                                self.extra_selected.remove(pos);
                            } else if self.selected != Some(i) {
                                self.extra_selected.push(i);
                            }
                            self.status = format!(
                                "{} clipe(s) marcados — Ctrl+G agrupa",
                                self.extra_selected.len() + 1
                            );
                        } else {
                            self.extra_selected.clear();
                            goto = Some(i);
                        }
                    }
                }
                if let Some(i) = goto {
                    self.selected = Some(i);
                    let start = self.project.clip_start(i);
                    self.seek(start);
                }
              });
            });
        if settled && !self.left_collapsed {
            self.left_panel_w = resp.response.rect.width().clamp(LEFT_PANEL_MIN, 520.0);
        }
    }

    /// Recolhe/expande o painel direito e persiste a preferência.
    /// Automático na transição de seleção (sync_right_panel): sem
    /// clipe selecionado recolhe pra prévia ganhar largura, ao
    /// selecionar expande de volta. Expandir manualmente sem
    /// seleção fica aberto até desselecionar de novo ou recolher
    /// no botão — a sincronização só age quando a seleção muda.
    fn set_right_collapsed(&mut self, _ctx: &egui::Context, collapsed: bool) {
        if self.right_collapsed != collapsed {
            self.right_collapsed = collapsed;
            RIGHT_COLLAPSED.store(collapsed, Ordering::Relaxed);
            save_prefs(ui_zoom());
            // deslize suave de largura a partir da largura atual
            self.right_slide = if anim_sidebar_on() {
                Some((self.right_current_w, Instant::now()))
            } else {
                None
            };
        }
    }

    /// Vai pra uma aba do painel direito mostrando o painel: pedir
    /// Inspector/Efeitos/Áudio em qualquer menu com o painel
    /// recolhido tem que abrir o painel, não só trocar a aba
    /// escondida.
    fn open_right_tab(&mut self, ctx: &egui::Context, tab: u8) {
        self.right_tab = tab;
        self.set_right_collapsed(ctx, false);
    }

    fn sync_right_panel(&mut self, ctx: &egui::Context) {
        let has = self
            .selected
            .is_some_and(|i| i < self.project.clips.len());
        if self.prev_has_selection != Some(has) {
            self.prev_has_selection = Some(has);
            self.set_right_collapsed(ctx, !has);
        }
    }

    fn right_panel(&mut self, ctx: &egui::Context) {
        // troca de aba: fade do conteúdo (toggle "painel e abas")
        if self.right_tab != self.right_prev_tab {
            self.right_prev_tab = self.right_tab;
            self.right_switch_at = if anim_tabs_on() {
                Some(Instant::now())
            } else {
                None
            };
        }
        let tab_opacity = match self.right_switch_at {
            Some(at) => {
                let k = at.elapsed().as_secs_f32() / 0.24;
                if k >= 1.0 {
                    self.right_switch_at = None;
                    1.0
                } else {
                    ctx.request_repaint();
                    0.15 + 0.85 * ease_out(k)
                }
            }
            None => 1.0,
        };
        // recolher/expandir desliza a largura entre a faixa fina
        // (36) e a largura expandida que o usuário deixou
        let target = right_panel_target_width(self.right_collapsed, self.right_panel_w);
        let (width, settled) = match self.right_slide {
            Some((from, at)) if anim_sidebar_on() => {
                let k = at.elapsed().as_secs_f32() / 0.30;
                if k >= 1.0 {
                    self.right_slide = None;
                    (target, true)
                } else {
                    ctx.request_repaint();
                    (slide_width(from, target, k), false)
                }
            }
            _ => {
                self.right_slide = None;
                (target, true)
            }
        };
        self.right_current_w = width;
        let panel = egui::SidePanel::right("right").frame(panel_frame(panel()));
        let panel = if settled && !self.right_collapsed {
            panel
                .resizable(true)
                .default_width(self.right_panel_w)
                .width_range(RIGHT_PANEL_MIN..=600.0)
        } else {
            panel.resizable(false).exact_width(width)
        };
        let resp = panel.show(ctx, |ui| {
            if width < 80.0 {
                // faixa fina (recolhido ou deslizando): só o botão.
                // Expandido no mínimo novo (150) mostra o conteúdo.
                // de mostrar, sempre alcançável
                let btn = egui::Button::new(
                    egui::RichText::new("◀").strong().color(text()),
                )
                .fill(panel2())
                .corner_radius(egui::CornerRadius::ZERO)
                .min_size(egui::vec2(28.0, 36.0));
                if ui
                    .add(btn)
                    .on_hover_text("Mostrar painel do clipe (inspector, efeitos e áudio)")
                    .clicked()
                {
                    self.set_right_collapsed(ctx, false);
                }
                return;
            }
            ui.set_opacity(tab_opacity);
                // abas INSPECTOR / EFFECTS / AUDIO (referência NOISE)
                ui.horizontal_wrapped(|ui| {
                    for (i, label) in ["CLIPE", "EFEITOS", "ÁUDIO"].iter().enumerate() {
                        let active = self.right_tab == i as u8;
                        // aba ativa: fundo accent (selection do egui),
                        // então o texto é on_accent — accent sobre
                        // accent sumia (issue de visibilidade)
                        let text = egui::RichText::new(*label)
                            .strong()
                            .color(if active { on_accent() } else { muted() });
                        if ui.selectable_label(active, text).clicked() {
                            self.right_tab = i as u8;
                        }
                    }
                    // recolher o painel: a prévia ganha a largura
                    // (inline, sem layout right_to_left que sobrepunha)
                    let btn = egui::Button::new(
                        egui::RichText::new("▶").strong().color(muted()),
                    )
                    .fill(panel2())
                    .corner_radius(egui::CornerRadius::ZERO)
                    .min_size(egui::vec2(28.0, 26.0));
                    if ui
                        .add(btn)
                        .on_hover_text("Recolher painel do clipe — a prévia ganha largura")
                        .clicked()
                    {
                        self.set_right_collapsed(ctx, true);
                    }
                });
                ui.separator();
                egui::ScrollArea::both().id_salt("right-scroll").auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().slider_width = (ui.available_width() - 90.0).clamp(50.0, 190.0);
                    let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) else {
                        section(ui, "SEM CLIPE AINDA");
                        ui.label(
                            "Importa uma mídia pra começar. Se escolher um preset \
                             antes, ele já entra no primeiro clipe.",
                        );
                        ui.add_space(8.0);
                        section(ui, "PRESET ESCOLHIDO");
                        for e in &self.demo_effects {
                            ui.label(format!("• {} — {:.0}%", e.kind.name(), e.intensity));
                        }
                        return;
                    };

                    let clip_name = self.project.clips[sel].name.clone();
                    let kind_label = self.project.clips[sel].kind.label();
                    ui.label(
                        egui::RichText::new(format!("CLIPE · {clip_name} ({kind_label})"))
                            .strong()
                            .color(muted()),
                    );
                    if self.project.clips[sel].link_id != 0 {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "vinculado a {} cópias — editar aqui edita todas",
                                    self.project.linked_count(sel)
                                ))
                                .small()
                                .color(accent_light()),
                            );
                            if ui.button("Desvincular esta cópia").clicked() {
                                self.snapshot();
                                self.project.clips[sel].link_id = 0;
                                self.status =
                                    "cópia desvinculada — agora edita sozinha".into();
                            }
                        });
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Cortar").on_hover_text("corta no playhead (Shift+C)").clicked() {
                            self.split_at_playhead();
                        }
                        if ui
                            .button("Duplicar")
                            .on_hover_text("Ctrl+clique: duplicar vinculado (editar uma cópia edita todas)")
                            .clicked()
                        {
                            let linked = ui.input(|i| i.modifiers.ctrl);
                            self.duplicate_selected(linked);
                        }
                        if ui.button("Apagar").clicked() {
                            self.delete_selected();
                        }
                        if ui.button("◀").on_hover_text("mover pra esquerda").clicked() {
                            self.move_selected(-1);
                        }
                        if ui.button("▶").on_hover_text("mover pra direita").clicked() {
                            self.move_selected(1);
                        }
                        if ui.button("Congelar frame").on_hover_text("cria um clipe de imagem parado neste frame").clicked() {
                            self.freeze_frame();
                        }
                        if self.project.clips[sel].has_audio {
                            let muted = self.project.clips[sel].muted;
                            if ui
                                .button(if muted { "Desmutar" } else { "Mutar" })
                                .on_hover_text("silencia só este clipe (prévia e exportação)")
                                .clicked()
                            {
                                self.project.clips[sel].muted = !muted;
                                self.status = if muted {
                                    "clipe desmutado".into()
                                } else {
                                    "clipe mutado".into()
                                };
                                if self.playing {
                                    self.start_audio();
                                }
                            }
                        }
                    });
                    let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) else {
                        return;
                    };

                    if self.right_tab == 2 {
                        // ---------- aba AUDIO
                        section(ui, "ÁUDIO");
                        let clip = &mut self.project.clips[sel];
                        if clip.has_audio {
                            ui.label("Volume");
                            let mut vol = clip.volume * 100.0;
                            if ui.add(egui::Slider::new(&mut vol, 0.0..=150.0).suffix("%")).changed() {
                                clip.volume = vol / 100.0;
                            }
                            let muted = clip.muted;
                            if ui
                                .button(if muted { "Desmutar clipe" } else { "Mutar clipe" })
                                .clicked()
                            {
                                clip.muted = !muted;
                                if self.playing {
                                    self.start_audio();
                                }
                            }
                            if muted {
                                ui.label("mutado — silêncio na prévia e na exportação");
                            }
                        } else {
                            ui.label("este clipe não tem áudio");
                        }
                        section(ui, "BEAT SYNC");
                        if self.beat_rx.is_some() {
                            ui.label("detectando batidas...");
                        } else if ui.button("Detectar batidas").clicked() {
                            self.detect_beats_selected();
                        }
                        if !self.beat_markers.is_empty() {
                            ui.label(format!(
                                "{} batidas · ~{:.0} BPM",
                                self.beat_markers.len(),
                                self.beat_bpm
                            ));
                            ui.horizontal_wrapped(|ui| {
                                if ui.button("Cortar nas batidas").clicked() {
                                    self.cut_at_beats();
                                }
                                if ui.button("Limpar marcadores").clicked() {
                                    self.beat_markers.clear();
                                    self.beat_bpm = 0.0;
                                }
                            });
                        }
                        let audio_label = if self.audio_on { "áudio da prévia: ligado" } else { "áudio da prévia: desligado" };
                        if ui.button(audio_label).clicked() {
                            self.audio_on = !self.audio_on;
                            if self.audio_on {
                                self.start_audio();
                            } else {
                                self.stop_all_audio();
                            }
                        }
                        return;
                    }
                    if self.right_tab == 0 {
                        // ---------- TRANSFORM (referência)
                        section(ui, "TRANSFORMAR");
                        {
                            let (ew, eh) = self.project.canvas_export_size(true);
                            let clip = &mut self.project.clips[sel];
                            let mut px = ew as f32 / 2.0 + clip.transform_x * ew as f32;
                            let mut py = eh as f32 / 2.0 + clip.transform_y * eh as f32;
                            ui.horizontal(|ui| {
                                ui.label("Posição");
                                if ui.add(egui::DragValue::new(&mut px).speed(2.0)).changed() {
                                    clip.transform_x = ((px - ew as f32 / 2.0) / ew as f32).clamp(-1.0, 1.0);
                                }
                                if ui.add(egui::DragValue::new(&mut py).speed(2.0)).changed() {
                                    clip.transform_y = ((py - eh as f32 / 2.0) / eh as f32).clamp(-1.0, 1.0);
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label("Escala");
                                let mut pct = clip.transform_scale * 100.0;
                                if ui.add(egui::DragValue::new(&mut pct).speed(1.0).suffix(" %")).changed() {
                                    clip.transform_scale = (pct / 100.0).clamp(0.1, 4.0);
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label("Rotação");
                                ui.label(format!("{:.1} °", clip.rotation as f32));
                                if ui.small_button("girar 90°").clicked() {
                                    clip.rotation = (clip.rotation + 90) % 360;
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label("Opacidade");
                                let mut pct = clip.opacity * 100.0;
                                if ui.add(egui::Slider::new(&mut pct, 0.0..=100.0).suffix("%")).changed() {
                                    clip.opacity = pct / 100.0;
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label("MESCLAGEM");
                                let mut hovered: Option<BlendMode> = None;
                                let mut clicked: Option<BlendMode> = None;
                                egui::ComboBox::from_id_salt("blend")
                                    .selected_text(clip.blend.label())
                                    .show_ui(ui, |ui| {
                                        for &b in BlendMode::all() {
                                            let resp = ui.selectable_label(clip.blend == b, b.label());
                                            if resp.hovered() {
                                                hovered = Some(b);
                                            }
                                            if resp.clicked() {
                                                clicked = Some(b);
                                            }
                                        }
                                    });
                                if let Some(b) = clicked {
                                    clip.blend = b;
                                    self.blend_preview = None;
                                } else {
                                    // hover mostra como fica, sem aplicar
                                    self.blend_preview = hovered.map(|b| (sel, b));
                                }
                            });
                            ui.add_space(4.0);
                            section(ui, "COR");
                            ui.horizontal(|ui| {
                                ui.label("Exposição");
                                ui.add(egui::Slider::new(&mut clip.exposure, -3.0..=3.0));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Contraste");
                                ui.add(egui::Slider::new(&mut clip.contrast, -100.0..=100.0));
                            });
                        }
                        ui.separator();
                        // ---------- TRILHA / CAMADA
                        section(ui, "TRILHA / CAMADA");
                        ui.horizontal_wrapped(|ui| {
                            for (track, label) in [(0u8, "V1 base"), (1, "V2"), (2, "V3"), (5, "V4"), (6, "V5"), (3, "A2 áudio"), (4, "A3 áudio"), (7, "A4 áudio"), (8, "A5 áudio")] {
                                let active = self.project.clips[sel].track == track;
                                if ui.selectable_label(active, label).clicked() {
                                    self.snapshot();
                                    let start = self.project.clip_start(sel);
                                    let clip = &mut self.project.clips[sel];
                                    if track > 0 && clip.track == 0 {
                                        clip.start_time = start;
                                    }
                                    clip.track = track;
                                    self.status = format!("clipe movido pra {label}");
                                }
                            }
                        });
                        if self.project.clips[sel].track > 0 {
                            ui.horizontal(|ui| {
                                ui.label("Início na timeline");
                                let total = self.project.total_duration().max(10.0);
                                ui.add(
                                    egui::Slider::new(&mut self.project.clips[sel].start_time, 0.0..=total)
                                        .suffix("s"),
                                );
                            });
                            ui.label("a mesclagem (BLEND MODE) e a opacidade valem sobre a trilha de baixo");
                        }
                        ui.separator();
                        // ---------- KEYFRAMES
                        section(ui, "KEYFRAMES");
                        ui.label(format!("{} keyframe(s) — animam escala, posição e opacidade", self.project.clips[sel].keyframes.len()));
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Adicionar keyframe no playhead").clicked() {
                                let start = self.project.clip_start(sel);
                                let local = (self.playhead - start).clamp(0.0, self.project.clips[sel].duration());
                                let clip = &mut self.project.clips[sel];
                                clip.keyframes.retain(|k| (k.t - local).abs() > 0.05);
                                clip.keyframes.push(model::Keyframe {
                                    t: local,
                                    scale: clip.transform_scale,
                                    x: clip.transform_x,
                                    y: clip.transform_y,
                                    opacity: clip.opacity,
                                });
                                self.status = format!("keyframe em {local:.1}s do clipe");
                            }
                            if ui.button("Limpar keyframes").clicked() {
                                self.project.clips[sel].keyframes.clear();
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Rastrear objeto (marcar na prévia)").clicked() {
                                self.track_pick = true;
                                self.track_clip = Some(sel);
                                let start = self.project.clip_start(sel);
                                self.seek(start);
                                self.status = "clica no objeto na prévia pra rastrear ele".into();
                            }
                            if ui.button("Rastrear centro").clicked() {
                                self.start_tracking(sel, (0.5, 0.5));
                            }
                            if self.track_rx.is_some() {
                                ui.label(format!("rastreando {}%...", self.track_progress.load(Ordering::Relaxed)));
                                if ui.button("Cancelar rastreio").clicked() {
                                    self.track_cancel.store(true, Ordering::Relaxed);
                                }
                                ui.ctx().request_repaint();
                            }
                        });
                        ui.label(egui::RichText::new("depois de rastrear, o texto/overlay deste clipe cola no objeto via keyframes").small().color(muted()));
                        ui.separator();
                        // ---------- CROP livre
                        ui.label(egui::RichText::new("CROP — recorte livre").strong().color(muted()));
                        {
                            let clip = &mut self.project.clips[sel];
                            for (label, idx) in [("Esquerda", 0usize), ("Topo", 1), ("Direita", 2), ("Baixo", 3)] {
                                ui.horizontal(|ui| {
                                    ui.label(label);
                                    let mut pct = clip.crop[idx] * 100.0;
                                    if ui.add(egui::Slider::new(&mut pct, 0.0..=45.0).suffix("%")).changed() {
                                        clip.crop[idx] = pct / 100.0;
                                    }
                                });
                            }
                            if ui.button("Zerar crop").clicked() {
                                clip.crop = [0.0; 4];
                            }
                        }
                        section(ui, "MÁSCARA DA CAMADA");
                        {
                            let clip = &mut self.project.clips[sel];
                            ui.horizontal_wrapped(|ui| {
                                for (shape, label) in [(0u8, "nenhuma"), (1, "retângulo"), (2, "círculo")] {
                                    if ui.selectable_label(clip.mask_shape == shape, label).clicked() {
                                        clip.mask_shape = shape;
                                    }
                                }
                            });
                            if clip.mask_shape != 0 {
                                ui.horizontal(|ui| {
                                    ui.label("Tamanho");
                                    let mut pct = clip.mask_size * 100.0;
                                    if ui.add(egui::Slider::new(&mut pct, 10.0..=100.0).suffix("%")).changed() {
                                        clip.mask_size = pct / 100.0;
                                    }
                                });
                                ui.horizontal(|ui| {
                                    ui.label("Borda suave");
                                    let mut pct = clip.mask_feather * 100.0;
                                    if ui.add(egui::Slider::new(&mut pct, 0.0..=50.0).suffix("%")).changed() {
                                        clip.mask_feather = pct / 100.0;
                                    }
                                });
                                ui.label(egui::RichText::new("fora da máscara a camada de baixo aparece (V2–V5)").small().color(muted()));
                            }
                        }
                        ui.separator();
                    }

                    // ---------- clipe
                    if self.right_tab == 0 {
                    egui::CollapsingHeader::new("Clipe").default_open(true).show(ui, |ui| {
                        let mut restart = false;
                        let mut want_transform = false;
                        let has_prev_base = self.project.prev_base_clip(sel).is_some();
                        {
                            let clip = &mut self.project.clips[sel];
                            section(ui, "VELOCIDADE");
                            let r = ui.add(
                                egui::Slider::new(&mut clip.speed, 0.1..=8.0)
                                    .logarithmic(true)
                                    .suffix("x"),
                            );
                            restart |= r.drag_stopped() || r.lost_focus();
                            ui.horizontal_wrapped(|ui| {
                                for v in [0.25, 0.5, 1.0, 1.5, 2.0, 4.0] {
                                    if ui.selectable_label((clip.speed - v).abs() < 0.01, format!("{v}x")).clicked() {
                                        clip.speed = v;
                                        restart = true;
                                    }
                                }
                            });
                            ui.label(
                                egui::RichText::new(format!(
                                    "duração na timeline: {:.1}s (muda com a velocidade)",
                                    clip.duration()
                                ))
                                .small()
                                .color(muted()),
                            );
                            ui.label(egui::RichText::new("VELOCIDADE DESENHADA (ramp)").small().strong().color(muted()));
                            ui.label(egui::RichText::new("clica pra adicionar nó, arrasta pra mover, botão direito apaga · Y = multiplicador sobre a velocidade").small().color(muted()));
                            if brat_automation_editor(ui, &mut clip.speed_curve) {
                                restart = true;
                            }
                            if !clip.speed_curve.is_empty() && ui.button("Limpar curva de velocidade").clicked() {
                                clip.speed_curve.clear();
                                restart = true;
                            }
                            if clip.has_audio {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label("Pitch:");
                                    if ui
                                        .selectable_label(!clip.pitch_follow, "manter pitch")
                                        .on_hover_text("velocidade muda, voz continua igual (atempo)")
                                        .clicked()
                                    {
                                        clip.pitch_follow = false;
                                        restart = true;
                                    }
                                    if ui
                                        .selectable_label(clip.pitch_follow, "pitch junto")
                                        .on_hover_text("acelerar afina (chipmunk), desacelerar engrossa")
                                        .clicked()
                                    {
                                        clip.pitch_follow = true;
                                        restart = true;
                                    }
                                });
                            }
                            if clip.has_audio {
                                ui.label("Volume");
                                let mut vol = clip.volume * 100.0;
                                if ui.add(egui::Slider::new(&mut vol, 0.0..=150.0).suffix("%")).changed() {
                                    clip.volume = vol / 100.0;
                                }
                            }
                            ui.label(if clip.kind == MediaKind::Image {
                                "Duração na timeline (início/fim)"
                            } else {
                                "Corte — início / fim (s)"
                            });
                            // in fica dentro da fonte; out pode passar
                            // dela — esticar além repete o trecho (loop)
                            let max_in = (clip.out_sec - 0.2)
                                .min(clip.source_duration - 0.2)
                                .max(0.0);
                            let before_in = clip.in_sec;
                            let r = ui.add(egui::Slider::new(&mut clip.in_sec, 0.0..=max_in));
                            if (clip.in_sec - before_in).abs() > 0.0001 {
                                clip.loop_phase = 0.0;
                            }
                            restart |= r.drag_stopped() || r.lost_focus();
                            let min_out = clip.in_sec + 0.2;
                            let max_out = clip.max_out_sec();
                            let r = ui.add(egui::Slider::new(&mut clip.out_sec, min_out..=max_out));
                            restart |= r.drag_stopped() || r.lost_focus();
                            if clip.is_looping() {
                                let seg = clip.loop_segment_len().unwrap_or(1.0);
                                ui.label(
                                    egui::RichText::new(format!(
                                        "loop: o trecho de {seg:.1}s repete {:.1}x",
                                        (clip.out_sec - clip.in_sec) / seg
                                    ))
                                    .small()
                                    .color(accent_light()),
                                );
                            }
                            ui.horizontal(|ui| {
                                ui.label("Fade in");
                                ui.add(egui::Slider::new(&mut clip.fade_in, 0.0..=2.0).suffix("s"));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Fade out");
                                ui.add(egui::Slider::new(&mut clip.fade_out, 0.0..=2.0).suffix("s"));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Transição de entrada");
                                egui::ComboBox::from_id_salt("transition")
                                    .selected_text(clip.transition.label())
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut clip.transition, Transition::None, "nenhuma");
                                        for &t in Transition::join_all() {
                                            ui.selectable_value(&mut clip.transition, t, t.label());
                                        }
                                    });
                            });
                            if clip.transition != Transition::None {
                                ui.horizontal(|ui| {
                                    ui.label("Duração da entrada");
                                    ui.add(egui::Slider::new(&mut clip.transition_dur, 0.1..=3.0).suffix("s"));
                                });
                            }
                            // overlap estilo FL: sobrepor o anterior
                            // vira crossfade em X (arrastar na timeline
                            // também cria)
                            if clip.track == 0 && has_prev_base {
                                ui.horizontal(|ui| {
                                    ui.label("Overlap c/ anterior");
                                    let max_ov = (clip.duration() * 0.95).max(0.1);
                                    let r = ui.add(
                                        egui::Slider::new(
                                            &mut clip.overlap_prev,
                                            0.0..=max_ov,
                                        )
                                        .suffix("s"),
                                    );
                                    if r.changed() {
                                        if clip.overlap_prev < 0.03 {
                                            clip.overlap_prev = 0.0;
                                            if clip.join_transition == Transition::Fade {
                                                clip.join_transition = Transition::None;
                                            }
                                        } else {
                                            if clip.join_transition == Transition::None {
                                                clip.join_transition = Transition::Fade;
                                            }
                                            clip.join_transition_dur = clip.overlap_prev;
                                        }
                                        restart = true;
                                    }
                                });
                            }
                            // transição na junção com o clipe anterior (0.38)
                            if clip.track == 0 {
                                ui.horizontal(|ui| {
                                    ui.label("Transição com o anterior");
                                    egui::ComboBox::from_id_salt("join-transition")
                                        .selected_text(clip.join_transition.label())
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(&mut clip.join_transition, Transition::None, "nenhuma (corte seco)");
                                            for &t in Transition::join_all() {
                                                ui.selectable_value(&mut clip.join_transition, t, t.label());
                                            }
                                        });
                                });
                                if clip.join_transition != Transition::None {
                                    ui.horizontal(|ui| {
                                        ui.label("Duração da transição");
                                        ui.add(egui::Slider::new(&mut clip.join_transition_dur, 0.1..=3.0).suffix("s"));
                                    });
                                    if !has_prev_base {
                                        ui.label(egui::RichText::new("este é o primeiro clipe da V1 — aqui vale a transição de entrada, no início").small().color(muted()));
                                    }
                                }
                            }
                            ui.horizontal(|ui| {
                                ui.label("Enquadramento");
                                let before = clip.fit;
                                egui::ComboBox::from_id_salt("fit")
                                    .selected_text(match clip.fit {
                                        FitMode::Fill => "preencher (corta)",
                                        FitMode::Fit => "ajustar (barras)",
                                        FitMode::BlurBg => "ajustar (fundo blur)",
                                    })
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut clip.fit, FitMode::Fill, "preencher (corta)");
                                        ui.selectable_value(&mut clip.fit, FitMode::Fit, "ajustar (barras)");
                                        ui.selectable_value(&mut clip.fit, FitMode::BlurBg, "ajustar (fundo blur)");
                                    });
                                restart |= clip.fit != before;
                            });
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .button("Transformar (Ctrl+T)")
                                    .on_hover_text("redimensionar e mover a mídia no canvas, com alças")
                                    .clicked()
                                {
                                    want_transform = true;
                                }
                                if clip.transform_active()
                                    && ui.button("Centralizar mídia").clicked()
                                {
                                    clip.reset_transform();
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label("Escala da mídia");
                                let mut pct = clip.transform_scale * 100.0;
                                if ui
                                    .add(egui::Slider::new(&mut pct, 10.0..=400.0).suffix("%"))
                                    .changed()
                                {
                                    clip.transform_scale = pct / 100.0;
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label("Posição X");
                                let mut pct = clip.transform_x * 100.0;
                                if ui
                                    .add(egui::Slider::new(&mut pct, -100.0..=100.0).suffix("%"))
                                    .changed()
                                {
                                    clip.transform_x = pct / 100.0;
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label("Posição Y");
                                let mut pct = clip.transform_y * 100.0;
                                if ui
                                    .add(egui::Slider::new(&mut pct, -100.0..=100.0).suffix("%"))
                                    .changed()
                                {
                                    clip.transform_y = pct / 100.0;
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label("Zoom do corte");
                                let r = ui.add(egui::Slider::new(&mut clip.crop_zoom, 1.0..=3.0).suffix("x"));
                                restart |= r.drag_stopped() || r.lost_focus();
                            });
                            ui.horizontal_wrapped(|ui| {
                                if ui.button("Girar 90°").clicked() {
                                    clip.rotation = (clip.rotation + 90) % 360;
                                    restart = true;
                                }
                                if ui.selectable_label(clip.flip_h, "Espelhar H").clicked() {
                                    clip.flip_h = !clip.flip_h;
                                    restart = true;
                                }
                                if ui.selectable_label(clip.flip_v, "Espelhar V").clicked() {
                                    clip.flip_v = !clip.flip_v;
                                    restart = true;
                                }
                                if clip.kind != MediaKind::Image
                                    && ui.selectable_label(clip.reverse, "Reverso").clicked()
                                {
                                    clip.reverse = !clip.reverse;
                                    restart = true;
                                }
                            });
                            if clip.kind == MediaKind::Audio {
                                ui.horizontal(|ui| {
                                    ui.label("Visual da música");
                                    let before = clip.audio_visual;
                                    egui::ComboBox::from_id_salt("audiovisual")
                                        .selected_text(clip.audio_visual.label())
                                        .show_ui(ui, |ui| {
                                            for &style in AudioVisual::all() {
                                                ui.selectable_value(
                                                    &mut clip.audio_visual,
                                                    style,
                                                    style.label(),
                                                );
                                            }
                                        });
                                    restart |= clip.audio_visual != before;
                                });
                            }
                        }
                        if restart {
                            self.seek(self.playhead.min(self.project.total_duration()));
                        }
                        if want_transform {
                            self.enter_transform();
                        }
                    });

                    // ---------- ajustes
                    egui::CollapsingHeader::new("Ajustes de cor").default_open(false).show(ui, |ui| {
                        let clip = &mut self.project.clips[sel];
                        for (label, val, range) in [
                            ("Brilho", &mut clip.brightness, -100.0..=100.0),
                            ("Contraste", &mut clip.contrast, -100.0..=100.0),
                            ("Saturação", &mut clip.saturation, -100.0..=100.0),
                            ("Exposição", &mut clip.exposure, -3.0..=3.0),
                            ("Gama", &mut clip.gamma, -100.0..=100.0),
                            ("Temperatura", &mut clip.temperature, -100.0..=100.0),
                            ("Tint", &mut clip.tint, -100.0..=100.0),
                            ("Vibração", &mut clip.vibrance, -100.0..=100.0),
                            ("Sombras", &mut clip.shadows, -100.0..=100.0),
                            ("Realces", &mut clip.highlights, -100.0..=100.0),
                            ("Ponto preto", &mut clip.black_point, 0.0..=100.0),
                            ("Ponto branco", &mut clip.white_point, 0.0..=100.0),
                            ("Matiz", &mut clip.hue, -180.0..=180.0),
                        ] {
                            ui.horizontal(|ui| {
                                ui.label(label);
                                ui.add(egui::Slider::new(val, range));
                            });
                        }
                        if ui.button("Zerar ajustes").clicked() {
                            self.project.clips[sel].reset_adjustments();
                        }
                    });

                    // ---------- texto
                    egui::CollapsingHeader::new("Texto / legenda").default_open(true).show(ui, |ui| {
                        let clip = &mut self.project.clips[sel];
                        ui.add(
                            egui::TextEdit::multiline(&mut clip.text)
                                .hint_text("escreve a legenda aqui…")
                                .desired_rows(2)
                                .desired_width(f32::INFINITY),
                        );
                        ui.horizontal(|ui| {
                            ui.label("Tamanho");
                            ui.add(egui::Slider::new(&mut clip.text_size, 20.0..=120.0));
                        });
                        // fonte: cybergrunge bitmap ou uma instalada
                        ui.horizontal(|ui| {
                            ui.label("Fonte");
                            let current_name = if clip.text_font.trim().is_empty() {
                                "cybergrunge".to_string()
                            } else {
                                std::path::Path::new(&clip.text_font)
                                    .file_stem()
                                    .map(|s| s.to_string_lossy().replace(['-', '_'], " "))
                                    .unwrap_or_else(|| clip.text_font.clone())
                            };
                            egui::ComboBox::from_id_salt("text-font")
                                .selected_text(current_name)
                                .width(190.0)
                                .height(340.0)
                                .show_ui(ui, |ui| {
                                    let search_id = egui::Id::new("font-search");
                                    let mut query: String = ui
                                        .memory(|m| m.data.get_temp(search_id))
                                        .unwrap_or_default();
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(&mut query)
                                                .hint_text("buscar fonte...")
                                                .desired_width(220.0),
                                        )
                                        .changed()
                                    {
                                        ui.memory_mut(|m| {
                                            m.data.insert_temp(search_id, query.clone())
                                        });
                                    }
                                    if ui
                                        .selectable_label(
                                            clip.text_font.trim().is_empty(),
                                            "cybergrunge (bitmap)",
                                        )
                                        .clicked()
                                    {
                                        clip.text_font.clear();
                                    }
                                    let q = query.trim().to_lowercase();
                                    let mut shown = 0;
                                    for f in crate::font::system_fonts() {
                                        if shown >= 250 {
                                            break;
                                        }
                                        if !q.is_empty()
                                            && !f.name.to_lowercase().contains(&q)
                                        {
                                            continue;
                                        }
                                        shown += 1;
                                        let path = f.path.to_string_lossy().into_owned();
                                        if ui
                                            .selectable_label(
                                                clip.text_font == path,
                                                &f.name,
                                            )
                                            .clicked()
                                        {
                                            clip.text_font = path;
                                        }
                                    }
                                    if shown == 0 {
                                        ui.label(
                                            egui::RichText::new("nenhuma fonte encontrada")
                                                .small()
                                                .color(muted()),
                                        );
                                    }
                                });
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Posição");
                            egui::ComboBox::from_id_salt("textpos")
                                .selected_text(match clip.text_pos {
                                    TextPos::Bottom => "embaixo",
                                    TextPos::Center => "centro",
                                    TextPos::Top => "em cima",
                                })
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut clip.text_pos, TextPos::Bottom, "embaixo");
                                    ui.selectable_value(&mut clip.text_pos, TextPos::Center, "centro");
                                    ui.selectable_value(&mut clip.text_pos, TextPos::Top, "em cima");
                                });
                            ui.label("Cor");
                            for (name, rgb) in [
                                ("branco", [255, 255, 255]),
                                ("magenta", [255, 46, 166]),
                                ("ciano", [34, 211, 238]),
                                ("amarelo", [250, 204, 21]),
                                ("verde", [74, 255, 140]),
                                ("preto", [0, 0, 0]),
                            ] {
                                let selected = clip.text_color == rgb;
                                let btn = egui::Button::new("■")
                                    .fill(egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]))
                                    .small();
                                if ui.add(btn).on_hover_text(name).clicked() {
                                    clip.text_color = rgb;
                                }
                                let _ = selected;
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.checkbox(&mut clip.text_bg, "fundo escuro");
                            ui.label("Animação");
                            egui::ComboBox::from_id_salt("textanim")
                                .selected_text(match clip.text_anim {
                                    TextAnim::None => "nenhuma",
                                    TextAnim::Pulse => "pulsar",
                                    TextAnim::Glitch => "glitch",
                                    TextAnim::SlideUp => "subir",
                                    TextAnim::Typewriter => "digitando",
                                })
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut clip.text_anim, TextAnim::None, "nenhuma");
                                    ui.selectable_value(&mut clip.text_anim, TextAnim::Pulse, "pulsar");
                                    ui.selectable_value(&mut clip.text_anim, TextAnim::Glitch, "glitch");
                                    ui.selectable_value(&mut clip.text_anim, TextAnim::SlideUp, "subir");
                                    ui.selectable_value(&mut clip.text_anim, TextAnim::Typewriter, "digitando");
                                });
                        });
                    });

                    } // fim aba INSPECTOR
                    if self.right_tab != 1 {
                        return;
                    }
                    // ---------- CHROMA KEY: o que vai atrás do recorte
                    ui.separator();
                    section(ui, "CHROMA KEY");
                    {
                        let chroma_idx = self.project.clips[sel]
                            .effects
                            .iter()
                            .position(|e| e.kind == EffectKind::ChromaKey);
                        match chroma_idx {
                            None => {
                                ui.label("recorta a cor de fundo (tela verde/azul) e coloca outra mídia, uma cor ou transparência atrás");
                                if ui.button("Adicionar Chroma Key").clicked() {
                                    self.snapshot();
                                    self.project.clips[sel].add_effect(EffectKind::ChromaKey);
                                    self.status = "Chroma Key na pilha — escolhe o fundo aqui em cima".into();
                                }
                            }
                            Some(ci) => {
                                let mut pending_mode: Option<ChromaBgMode> = None;
                                let mut pick_bg = false;
                                let mut remove_bg = false;
                                let mut pick_color = false;
                                {
                                    let clip = &mut self.project.clips[sel];
                                    if !clip.effects[ci].enabled {
                                        ui.label(egui::RichText::new("efeito desligado na pilha — liga o checkbox dele aqui embaixo").small().color(muted()));
                                    }
                                    ui.label("atrás do recorte vai:");
                                    for mode in [
                                        ChromaBgMode::Transparent,
                                        ChromaBgMode::Media,
                                        ChromaBgMode::Color,
                                    ] {
                                        if ui.radio(clip.chroma_bg_mode == mode, mode.label()).clicked()
                                            && clip.chroma_bg_mode != mode
                                        {
                                            pending_mode = Some(mode);
                                        }
                                    }
                                    match clip.chroma_bg_mode {
                                        ChromaBgMode::Transparent => {
                                            ui.label(egui::RichText::new("mostra a camada de baixo (V1 atrás das camadas)").small().color(muted()));
                                        }
                                        ChromaBgMode::Media => {
                                            if clip.chroma_bg_path.as_os_str().is_empty() {
                                                ui.label("nenhuma mídia ainda");
                                            } else {
                                                ui.label(format!(
                                                    "fundo: {} ({})",
                                                    clip.chroma_bg_path
                                                        .file_name()
                                                        .map(|n| n.to_string_lossy().into_owned())
                                                        .unwrap_or_default(),
                                                    clip.chroma_bg_kind.label()
                                                ));
                                                ui.label(egui::RichText::new("vídeo/GIF mais curto que o clipe repete em loop").small().color(muted()));
                                            }
                                            ui.horizontal_wrapped(|ui| {
                                                let label = if clip.chroma_bg_path.as_os_str().is_empty() {
                                                    "Adicionar mídia de fundo..."
                                                } else {
                                                    "Trocar mídia..."
                                                };
                                                if ui.button(label).clicked() {
                                                    pick_bg = true;
                                                }
                                                if !clip.chroma_bg_path.as_os_str().is_empty()
                                                    && ui.button("Remover mídia").clicked()
                                                {
                                                    remove_bg = true;
                                                }
                                            });
                                        }
                                        ChromaBgMode::Color => {
                                            ui.horizontal(|ui| {
                                                ui.label("Cor do fundo");
                                                ui.color_edit_button_srgb(&mut clip.chroma_bg_color);
                                            });
                                        }
                                    }
                                    ui.horizontal_wrapped(|ui| {
                                        if ui.button("Conta-gotas: pegar cor na prévia").clicked() {
                                            pick_color = true;
                                        }
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label("Tolerância");
                                        ui.add(egui::Slider::new(&mut clip.effects[ci].params[1], 0.0..=100.0).suffix("%"));
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label("Suavidade");
                                        ui.add(egui::Slider::new(&mut clip.effects[ci].params[2], 0.0..=100.0).suffix("%"));
                                    });
                                }
                                if pick_color {
                                    self.chroma_pick = true;
                                    self.status = "clica na cor que some, direto na prévia".into();
                                }
                                if let Some(mode) = pending_mode {
                                    self.snapshot();
                                    self.project.clips[sel].chroma_bg_mode = mode;
                                    self.status = format!("fundo do chroma: {}", mode.label());
                                    if mode == ChromaBgMode::Media
                                        && self.project.clips[sel].chroma_bg_path.as_os_str().is_empty()
                                    {
                                        pick_bg = true;
                                    }
                                    self.start_preview();
                                }
                                if remove_bg {
                                    self.snapshot();
                                    let clip = &mut self.project.clips[sel];
                                    clip.chroma_bg_path = PathBuf::new();
                                    clip.chroma_bg_duration = 0.0;
                                    clip.chroma_bg_mode = ChromaBgMode::Transparent;
                                    self.status = "mídia de fundo removida — chroma transparente".into();
                                    self.start_preview();
                                }
                                if pick_bg {
                                    let mut exts: Vec<&str> = Vec::new();
                                    exts.extend(VIDEO_EXTS);
                                    exts.extend(IMAGE_EXTS);
                                    exts.push("gif");
                                    if let Some(path) = rfd::FileDialog::new()
                                        .add_filter("Mídia de fundo (vídeo/imagem/GIF)", &exts)
                                        .add_filter("Vídeo", VIDEO_EXTS)
                                        .add_filter("Imagem e GIF", IMAGE_EXTS)
                                        .pick_file()
                                    {
                                        match media::probe(&path) {
                                            Ok(info) if matches!(info.kind, MediaKind::Video | MediaKind::Image | MediaKind::Gif) => {
                                                self.snapshot();
                                                // stream/cache do fundo velho sai
                                                let key = self.project.clips[sel].id | (1u64 << 63);
                                                if let Some(p) = self.overlay_previews.remove(&key) {
                                                    let _ = p.cmd_tx.send(PreviewCmd::Stop);
                                                }
                                                self.overlay_cache.remove(&key);
                                                let clip = &mut self.project.clips[sel];
                                                clip.chroma_bg_path = path.clone();
                                                clip.chroma_bg_kind = info.kind;
                                                clip.chroma_bg_duration = info.duration;
                                                clip.chroma_bg_mode = ChromaBgMode::Media;
                                                self.status = format!(
                                                    "fundo do chroma: {}",
                                                    path.file_name()
                                                        .map(|n| n.to_string_lossy().into_owned())
                                                        .unwrap_or_default()
                                                );
                                                self.start_preview();
                                            }
                                            Ok(_) => {
                                                self.status = "fundo do chroma tem que ser vídeo, imagem ou GIF".into();
                                            }
                                            Err(e) => {
                                                self.status = e;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // ---------- COPY COLOR GRADING: paleta de referência
                    ui.separator();
                    section(ui, "COPY COLOR GRADING");
                    {
                        let pal_idx = self.project.clips[sel]
                            .effects
                            .iter()
                            .position(|e| e.kind == EffectKind::PaletteCopyFx);
                        match pal_idx {
                            None => {
                                ui.label("copia a coloração de qualquer imagem (print de filme, foto, capa) pro vídeo: a paleta dele vira a paleta da referência");
                                if ui.button("Adicionar Copy Color Grading").clicked() {
                                    self.snapshot();
                                    self.project.clips[sel].add_effect(EffectKind::PaletteCopyFx);
                                    self.status = "Copy Color Grading na pilha — escolhe a imagem de referência aqui em cima".into();
                                }
                            }
                            Some(pi) => {
                                let mut pick_ref = false;
                                let mut remove_ref = false;
                                // miniatura (cache por nome+tamanho)
                                let thumb_info = self.project.clips[sel].effects[pi]
                                    .palette
                                    .as_ref()
                                    .map(|p| {
                                        (
                                            format!("{}:{}x{}:{}", p.name, p.thumb_w, p.thumb_h, p.thumb_b64.len()),
                                            p.thumb_w,
                                            p.thumb_h,
                                            p.thumb_b64.clone(),
                                        )
                                    });
                                if let Some((key, tw, th, b64)) = thumb_info {
                                    if self.palette_tex.as_ref().map(|(k, _)| k != &key).unwrap_or(true)
                                        && tw > 0
                                        && th > 0
                                    {
                                        let rgb = model::b64_decode(&b64);
                                        if rgb.len() >= (tw * th * 3) as usize {
                                            let mut rgba = Vec::with_capacity((tw * th * 4) as usize);
                                            for px in rgb[..(tw * th * 3) as usize].chunks_exact(3) {
                                                rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
                                            }
                                            let img = egui::ColorImage::from_rgba_unmultiplied(
                                                [tw as usize, th as usize],
                                                &rgba,
                                            );
                                            let tex = ui.ctx().load_texture(
                                                "palette-ref-thumb",
                                                img,
                                                egui::TextureOptions::LINEAR,
                                            );
                                            self.palette_tex = Some((key, tex));
                                        }
                                    }
                                }
                                {
                                    let clip = &mut self.project.clips[sel];
                                    if !clip.effects[pi].enabled {
                                        ui.label(egui::RichText::new("efeito desligado na pilha — liga o checkbox dele aqui embaixo").small().color(muted()));
                                    }
                                    match &clip.effects[pi].palette {
                                        None => {
                                            ui.label("nenhuma referência ainda — sem imagem o efeito não faz nada");
                                        }
                                        Some(p) => {
                                            ui.horizontal(|ui| {
                                                if let Some((_, tex)) = &self.palette_tex {
                                                    let size = egui::vec2(72.0, 72.0 * p.thumb_h.max(1) as f32 / p.thumb_w.max(1) as f32);
                                                    ui.add(egui::Image::new((tex.id(), size)).corner_radius(egui::CornerRadius::ZERO));
                                                }
                                                ui.vertical(|ui| {
                                                    ui.label(format!("referência: {}", p.name));
                                                    // paleta dominante extraída
                                                    ui.horizontal_wrapped(|ui| {
                                                        for c in &p.palette {
                                                            let (rect, _) = ui.allocate_exact_size(
                                                                egui::vec2(16.0, 16.0),
                                                                egui::Sense::hover(),
                                                            );
                                                            ui.painter().rect_filled(
                                                                rect,
                                                                egui::CornerRadius::ZERO,
                                                                egui::Color32::from_rgb(c[0], c[1], c[2]),
                                                            );
                                                        }
                                                    });
                                                });
                                            });
                                            ui.label(egui::RichText::new("a paleta fica guardada no projeto — o arquivo original pode sumir").small().color(muted()));
                                        }
                                    }
                                    ui.horizontal_wrapped(|ui| {
                                        let label = if clip.effects[pi].palette.is_none() {
                                            "Escolher imagem de referência..."
                                        } else {
                                            "Trocar referência..."
                                        };
                                        if ui.button(label).clicked() {
                                            pick_ref = true;
                                        }
                                        if clip.effects[pi].palette.is_some()
                                            && ui.button("Remover referência").clicked()
                                        {
                                            remove_ref = true;
                                        }
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label("Intensidade da cópia");
                                        ui.add(egui::Slider::new(&mut clip.effects[pi].intensity, 0.0..=100.0).suffix("%"));
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label("Força da paleta");
                                        ui.add(egui::Slider::new(&mut clip.effects[pi].params[0], 0.0..=100.0).suffix("%"));
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label("Brilho da referência");
                                        ui.add(egui::Slider::new(&mut clip.effects[pi].params[1], 0.0..=100.0).suffix("%"));
                                    });
                                }
                                if remove_ref {
                                    self.snapshot();
                                    self.project.clips[sel].effects[pi].palette = None;
                                    self.palette_tex = None;
                                    self.status = "referência removida — Copy Color Grading sem efeito".into();
                                }
                                if pick_ref {
                                    if let Some(path) = rfd::FileDialog::new()
                                        .add_filter("Imagem de referência", IMAGE_EXTS)
                                        .pick_file()
                                    {
                                        match media::probe(&path) {
                                            Ok(info) if matches!(info.kind, MediaKind::Image | MediaKind::Gif) => {
                                                // decodifica a imagem (máx. 320 de largura,
                                                // proporção mantida) e extrai a paleta
                                                let w = 320u32;
                                                let h = ((info.height.max(1) as f32 * w as f32
                                                    / info.width.max(1) as f32)
                                                    .round() as u32)
                                                    .clamp(16, 320);
                                                let mut ref_clip = Clip::new(
                                                    u64::MAX - 7,
                                                    path.clone(),
                                                    info.kind,
                                                    info.duration,
                                                    info.width,
                                                    info.height,
                                                    false,
                                                );
                                                ref_clip.fit = FitMode::Fill;
                                                match media::extract_frame(&ref_clip, 0.0, w, h) {
                                                    Some(frame) => {
                                                        self.snapshot();
                                                        let name = path
                                                            .file_name()
                                                            .map(|n| n.to_string_lossy().into_owned())
                                                            .unwrap_or_default();
                                                        let extracted = effects::palette_from_frame(
                                                            &frame,
                                                            name.clone(),
                                                            path.to_string_lossy().into_owned(),
                                                        );
                                                        self.project.clips[sel].effects[pi].palette =
                                                            Some(extracted);
                                                        self.palette_tex = None;
                                                        self.status = format!(
                                                            "coloração copiada de {name}"
                                                        );
                                                    }
                                                    None => {
                                                        self.status =
                                                            "não consegui ler essa imagem de referência".into();
                                                    }
                                                }
                                            }
                                            Ok(_) => {
                                                self.status =
                                                    "referência tem que ser uma imagem".into();
                                            }
                                            Err(e) => {
                                                self.status = e;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    // ---------- pilha de efeitos
                    ui.separator();
                    section(ui, "EFEITOS ATIVOS");
                    ui.label("arrasta pelo \"arrastar\" ou usa subir/descer — a ordem importa");
                    let mut action: Option<(usize, i32)> = None;
                    let mut new_rects: Vec<egui::Rect> = Vec::new();
                    {
                        let clip = &mut self.project.clips[sel];
                        if clip.effects.is_empty() {
                            ui.label("nenhum — adiciona aí embaixo ↓");
                        }
                        for i in 0..clip.effects.len() {
                            let row = egui::Frame::default()
                                .fill(if self.effect_drag == Some(i) { panel2() } else { bg() })
                                .corner_radius(egui::CornerRadius::ZERO)
                                .inner_margin(egui::Margin::same(6))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let handle = ui.add(
                                            egui::Label::new(
                                                egui::RichText::new("arrastar").small().color(muted()),
                                            )
                                            .sense(egui::Sense::drag()),
                                        );
                                        if handle.drag_started() {
                                            self.effect_drag = Some(i);
                                        }
                                        if handle.dragged() {
                                            if let Some(pos) = handle.interact_pointer_pos() {
                                                // troca com o vizinho quando passa do centro dele
                                                if i > 0
                                                    && self.effect_row_rects.get(i - 1).map(|r| pos.y < r.center().y).unwrap_or(false)
                                                {
                                                    clip.effects.swap(i, i - 1);
                                                    self.effect_drag = Some(i - 1);
                                                } else if i + 1 < clip.effects.len()
                                                    && self.effect_row_rects.get(i + 1).map(|r| pos.y > r.center().y).unwrap_or(false)
                                                {
                                                    clip.effects.swap(i, i + 1);
                                                    self.effect_drag = Some(i + 1);
                                                }
                                            }
                                        }
                                        if handle.drag_stopped() {
                                            self.effect_drag = None;
                                        }
                                        ui.checkbox(&mut clip.effects[i].enabled, "");
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{}. {}",
                                                i + 1,
                                                clip.effects[i].kind.name()
                                            ))
                                            .strong(),
                                        );
                                    });
                                    // botões em texto, na própria linha:
                                    // nada de ícone quadradinho nem vazando
                                    ui.horizontal(|ui| {
                                        if ui.small_button("subir").clicked() {
                                            action = Some((i, -1));
                                        }
                                        if ui.small_button("descer").clicked() {
                                            action = Some((i, 1));
                                        }
                                        if ui.small_button("duplicar").clicked() {
                                            action = Some((i, 2));
                                        }
                                        let del = egui::Button::new(
                                            egui::RichText::new("apagar")
                                                .small()
                                                .color(egui::Color32::WHITE),
                                        )
                                        .fill(egui::Color32::from_rgb(0x7A, 0x1F, 0x2B));
                                        if ui.add(del).clicked() {
                                            action = Some((i, 0));
                                        }
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label("Intensidade");
                                        ui.add(
                                            egui::Slider::new(&mut clip.effects[i].intensity, 0.0..=100.0)
                                                .suffix("%"),
                                        );
                                    });
                                    if clip.effects[i].kind == EffectKind::GrossBeatFx {
                                        ui.label(egui::RichText::new("PRESETS (50)").small().strong().color(muted()));
                                        // grade rolável: 50 presets sem estourar o painel
                                        let gb_scroll = egui::ScrollArea::vertical()
                                            .id_salt(format!("gross-beat-presets-{sel}-{i}"))
                                            .max_height(150.0)
                                            .auto_shrink([false, false])
                                            .show(ui, |ui| {
                                                ui.horizontal_wrapped(|ui| {
                                                    for (pi, name) in effects::GROSS_BEAT_PRESETS.iter().enumerate() {
                                                        if pi == 30 {
                                                            ui.label(egui::RichText::new("EXTREMOS:").small().strong().color(muted()));
                                                        }
                                                        let active = effects::gross_beat_index(clip.effects[i].params[0]) == pi;
                                                        if ui.selectable_label(active, *name).clicked() {
                                                            clip.effects[i].params[0] = effects::gross_beat_param(pi);
                                                        }
                                                    }
                                                });
                                            });
                                        capture_nested_scroll(ui, gb_scroll.inner_rect);
                                    }
                                    if clip.effects[i].kind == EffectKind::RecolorFx
                                        || clip.effects[i].kind == EffectKind::ChromaKey
                                    {
                                        color_wheel(ui, &mut clip.effects[i].params);
                                        if clip.effects[i].kind == EffectKind::ChromaKey {
                                            ui.label(egui::RichText::new("clica na cor que some (verde da tela, azul...)").small().color(muted()));
                                            if ui.button("Conta-gotas: pegar cor na prévia").clicked() {
                                                self.chroma_pick = true;
                                                self.status = "clica na cor que some, direto na prévia".into();
                                            }
                                        }
                                    }
                                    // ajustes próprios do efeito
                                    let names = clip.effects[i].kind.param_names();
                                    for p in 0..3 {
                                        ui.horizontal(|ui| {
                                            ui.label(names[p]);
                                            // preset do Gross Beat vai até 200
                                            // (extremos); resto continua 0..100
                                            let max = if clip.effects[i].kind == EffectKind::GrossBeatFx && p == 0 {
                                                200.0
                                            } else {
                                                100.0
                                            };
                                            ui.add(
                                                egui::Slider::new(&mut clip.effects[i].params[p], 0.0..=max)
                                                    .suffix("%"),
                                            );
                                        });
                                    }
                                    // mesclagem dentro do efeito, com
                                    // preview no hover igual à do clipe
                                    ui.horizontal(|ui| {
                                        ui.label("Mesclagem");
                                        let mut hovered: Option<BlendMode> = None;
                                        let mut clicked: Option<BlendMode> = None;
                                        egui::ComboBox::from_id_salt(format!("fx-blend-{sel}-{i}"))
                                            .selected_text(clip.effects[i].blend.label())
                                            .show_ui(ui, |ui| {
                                                for &b in BlendMode::all() {
                                                    let resp = ui.selectable_label(
                                                        clip.effects[i].blend == b,
                                                        b.label(),
                                                    );
                                                    if resp.hovered() {
                                                        hovered = Some(b);
                                                    }
                                                    if resp.clicked() {
                                                        clicked = Some(b);
                                                    }
                                                }
                                            });
                                        if let Some(b) = clicked {
                                            clip.effects[i].blend = b;
                                            self.fx_blend_preview = None;
                                        } else if let Some(b) = hovered {
                                            self.fx_blend_preview = Some((sel, i, b));
                                        } else if matches!(self.fx_blend_preview, Some((ci, ei, _)) if ci == sel && ei == i) {
                                            self.fx_blend_preview = None;
                                        }
                                    });
                                });
                            new_rects.push(row.response.rect);
                            ui.add_space(3.0);
                        }
                    }
                    self.effect_row_rects = new_rects;
                    if let Some((i, dir)) = action {
                        let clip = &mut self.project.clips[sel];
                        match dir {
                            0 => {
                                clip.effects.remove(i);
                            }
                            -1 if i > 0 => clip.effects.swap(i, i - 1),
                            1 if i + 1 < clip.effects.len() => clip.effects.swap(i, i + 1),
                            2 => {
                                let e = clip.effects[i].clone();
                                clip.effects.insert(i + 1, e);
                            }
                            _ => {}
                        }
                    }
                    if self.project.clips.len() > 1
                        && ui.button("Aplicar esta pilha em todos os clipes").clicked()
                    {
                        let stack = self.project.clips[sel].effects.clone();
                        self.snapshot();
                        for c in &mut self.project.clips {
                            c.effects = stack.clone();
                        }
                        self.status = "pilha de efeitos aplicada em todos os clipes".into();
                    }

                    // ---------- adicionar efeito (lista organizada)
                    ui.separator();
                    section(ui, "ADICIONAR EFEITO");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.effect_search).hint_text("buscar efeito… (vhs, grão, limiar)")
                            .hint_text("buscar efeito (ex.: aberração, cor, vhs)…")
                            .desired_width(f32::INFINITY),
                    );
                    ui.label("clica pra colocar no fim da pilha (pode repetir) · ou arrasta pro clipe na timeline");
                    let query = self.effect_search.trim().to_lowercase();
                    for category in ["Distorção", "Só vídeo", "Cor e ajustes", "Textura grunge"] {
                        let kinds: Vec<EffectKind> = EffectKind::all()
                            .iter()
                            .copied()
                            .filter(|k| k.category() == category)
                            .filter(|k| {
                                query.is_empty()
                                    || k.name().to_lowercase().contains(&query)
                                    || category.to_lowercase().contains(&query)
                            })
                            .collect();
                        if kinds.is_empty() {
                            continue;
                        }
                        egui::CollapsingHeader::new(format!("{category} ({})", kinds.len()))
                            .default_open(!query.is_empty() || category == "Cor e ajustes")
                            .show(ui, |ui| {
                                for kind in kinds {
                                    let active = self.project.clips[sel].has_effect(kind);
                                    let btn = egui::Button::new(
                                        egui::RichText::new(format!(
                                            "{} {}",
                                            if active { "●" } else { "+" },
                                            kind.name()
                                        ))
                                        .color(if active { on_accent() } else { text() }),
                                    )
                                    .fill(if active { accent() } else { panel2() })
                                    .min_size(egui::vec2(ui.available_width(), 26.0));
                                    let resp = ui.add(btn);
                                    resp.dnd_set_drag_payload(kind);
                                    if resp.clicked() {
                                        self.project.clips[sel].add_effect(kind);
                                        self.status = format!(
                                            "{} colocado na pilha ({} no total)",
                                            kind.name(),
                                            self.project.clips[sel].effects.len()
                                        );
                                    }
                                }
                            });
                    }
                });
            });
        if settled && !self.right_collapsed {
            self.right_panel_w = resp.response.rect.width().clamp(RIGHT_PANEL_MIN, 600.0);
            self.right_current_w = self.right_panel_w;
        }
    }

    fn center(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().frame(panel_frame(bg())).show(ctx, |ui| {
            let avail = ui.available_size();
            let transport_h = 74.0;
            let preview_area = egui::vec2(avail.x, (avail.y - transport_h).max(120.0));
            let (pw, ph) = self.project.canvas_preview_size();
            let aspect = pw as f32 / ph as f32;
            let mut size = preview_area;
            if size.x / size.y > aspect {
                size.x = size.y * aspect;
            } else {
                size.y = size.x / aspect;
            }
            ui.vertical_centered(|ui| {
                let sense = if self.transform_mode || self.track_pick || self.chroma_pick {
                    egui::Sense::click_and_drag()
                } else {
                    egui::Sense::hover()
                };
                let (rect, resp) = ui.allocate_exact_size(size, sense);
                let painter = ui.painter();
                painter.rect_filled(rect, 0.0, egui::Color32::BLACK);
                if let Some(tex) = &self.texture {
                    painter.image(
                        tex.id(),
                        rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                }
                painter.rect_stroke(
                    rect,
                    0.0,
                    egui::Stroke::new(1.0_f32, border()),
                    egui::StrokeKind::Inside,
                );
                if (self.track_pick || self.chroma_pick) && resp.clicked() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let u = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
                        let v = ((pos.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
                        if self.track_pick {
                            self.track_pick = false;
                            if let Some(sel) = self.track_clip.or(self.selected).filter(|&i| i < self.project.clips.len()) {
                                self.start_tracking(sel, (u, v));
                            }
                        } else {
                            self.chroma_pick = false;
                            self.pick_chroma_color(u, v);
                        }
                    }
                }
                if self.track_pick || self.chroma_pick {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                    painter.text(
                        rect.center_top() + egui::vec2(0.0, 18.0),
                        egui::Align2::CENTER_CENTER,
                        if self.track_pick { "clica no objeto pra rastrear" } else { "clica na cor que some (chroma key)" },
                        egui::FontId::proportional(15.0),
                        egui::Color32::WHITE,
                    );
                }
                if self.transform_mode {
                    if let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) {
                        let (scale, tx, ty) = {
                            let c = &self.project.clips[sel];
                            (c.transform_scale, c.transform_x, c.transform_y)
                        };
                        let center = rect.center() + egui::vec2(tx * rect.width(), ty * rect.height());
                        let media = egui::Rect::from_center_size(center, rect.size() * scale);
                        let handles = [
                            media.left_top(),
                            media.center_top(),
                            media.right_top(),
                            media.right_center(),
                            media.right_bottom(),
                            media.center_bottom(),
                            media.left_bottom(),
                            media.left_center(),
                        ];
                        // interação: alça redimensiona (em torno do centro),
                        // arrastar dentro move
                        if resp.drag_started() {
                            if let Some(pos) = resp.interact_pointer_pos() {
                                let on_handle = handles.iter().any(|h| h.distance(pos) <= 12.0);
                                if on_handle || media.contains(pos) {
                                    self.transform_drag =
                                        Some((on_handle, pos, scale, tx, ty, center));
                                }
                            }
                        }
                        if resp.dragged() {
                            if let (Some((on_handle, start_pos, start_scale, start_x, start_y, drag_center)), Some(pos)) =
                                (self.transform_drag, resp.interact_pointer_pos())
                            {
                                let clip = &mut self.project.clips[sel];
                                if on_handle {
                                    let d0 = start_pos.distance(drag_center).max(4.0);
                                    let d1 = pos.distance(drag_center);
                                    clip.transform_scale =
                                        (start_scale * d1 / d0).clamp(0.1, 4.0);
                                } else {
                                    let delta = pos - start_pos;
                                    clip.transform_x =
                                        (start_x + delta.x / rect.width()).clamp(-1.0, 1.0);
                                    clip.transform_y =
                                        (start_y + delta.y / rect.height()).clamp(-1.0, 1.0);
                                }
                            }
                        }
                        if resp.drag_stopped() {
                            self.transform_drag = None;
                        }
                        // desenho: moldura, alças e centro
                        painter.rect_stroke(
                            media,
                            0.0,
                            egui::Stroke::new(1.5_f32, accent()),
                            egui::StrokeKind::Middle,
                        );
                        for h in handles {
                            let hr = egui::Rect::from_center_size(h, egui::vec2(11.0, 11.0));
                            painter.rect_filled(hr, 1.0, egui::Color32::WHITE);
                            painter.rect_stroke(
                                hr,
                                1.0,
                                egui::Stroke::new(1.0_f32, accent()),
                                egui::StrokeKind::Middle,
                            );
                        }
                        painter.circle_stroke(
                            center,
                            5.0,
                            egui::Stroke::new(1.5_f32, lavender()),
                        );
                        painter.text(
                            media.center_top() - egui::vec2(0.0, 8.0),
                            egui::Align2::CENTER_BOTTOM,
                            format!("{:.0}%", scale * 100.0),
                            egui::FontId::proportional(14.0),
                            accent(),
                        );
                    }
                }
                if self.project.clips.is_empty() {
                    painter.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "cybergrunge video",
                        egui::FontId::proportional(34.0),
                        text(),
                    );
                    painter.text(
                        rect.center() + egui::vec2(0.0, 34.0),
                        egui::Align2::CENTER_CENTER,
                        "arrasta vídeo, imagem, GIF ou música pra começar",
                        egui::FontId::proportional(14.0),
                        muted(),
                    );
                }
            });

            // transporte centralizado em relação à prévia
            ui.horizontal(|ui| {
                let group_w = 34.0 * 3.0 + ui.spacing().item_spacing.x * 2.0;
                ui.add_space(((ui.available_width() - group_w) / 2.0).max(0.0));
                // transporte com os ícones do Victor, todos do mesmo tamanho
                if icon_button(ui, 34.0, Icon::BackStart, "voltar pro início", false).clicked() {
                    self.seek(0.0);
                }
                let playing =
                    self.playing || (self.project.clips.is_empty() && self.demo_playing);
                let play_icon = if playing { Icon::Pause } else { Icon::Play };
                if icon_button(
                    ui,
                    34.0,
                    play_icon,
                    if playing { "pausar" } else { "tocar" },
                    true,
                )
                .clicked()
                {
                    self.toggle_play();
                }
                if icon_button(ui, 34.0, Icon::ToEnd, "ir pro fim", false).clicked() {
                    let total = self.project.total_duration();
                    self.seek((total - 0.05).max(0.0));
                }
            });
            ui.horizontal(|ui| {
                let total = self.project.total_duration();
                ui.label(
                    egui::RichText::new(format!(
                        "{} / {}",
                        fmt_time(self.playhead),
                        fmt_time(total)
                    ))
                    .monospace(),
                );
                if total > 0.0 {
                    let mut t = self.playhead;
                    ui.spacing_mut().slider_width = (ui.available_width() - 16.0).max(80.0);
                    let r = ui.add(egui::Slider::new(&mut t, 0.0..=total).show_value(false));
                    if r.changed() {
                        self.playhead = t;
                        self.pending_seek = Some(t);
                    }
                    if r.drag_stopped() {
                        self.pending_seek = None;
                        self.seek(t);
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("●").small().color(accent()));
                ui.label(egui::RichText::new(&self.status).small().color(muted()));
            });
        });
    }

    /// Botão de ferramenta estilo FL (toolbar da timeline e
    /// seção Ferramentas usam o mesmo).
    fn tool_button(&mut self, ui: &mut egui::Ui, tool: u8, label: &str, hover: &str) {
        let icon = match tool {
            1 => LIcon::Scissors,
            6 => LIcon::VolumeX,
            7 => LIcon::MoveHorizontal,
            8 => LIcon::Pencil,
            9 => LIcon::Eraser,
            10 => LIcon::Search,
            11 => LIcon::Axe,
            12 => LIcon::Paintbrush,
            13 => LIcon::Play,
            _ => LIcon::MousePointer2,
        };
        if lucide_button(ui, icon, label, self.tool == tool, true)
            .on_hover_text(hover)
            .clicked()
        {
            self.set_tool(tool);
        }
    }

    fn set_tool(&mut self, tool: u8) {
        self.tool = if self.tool == tool && tool != 0 { 0 } else { tool };
        self.status = match self.tool {
            1 => "cortar (C): clica no clipe pra cortar ali (Esc volta)".into(),
            6 => "mute (T): clica num clipe pra mutar/desmutar".into(),
            7 => "slip (S): arrasta o clipe pra deslizar o conteúdo dentro dele".into(),
            8 => "desenhar (P): clica na timeline pra colocar uma cópia do clipe selecionado".into(),
            9 => "apagar (D): clica num clipe pra apagar (Ctrl+Z desfaz)".into(),
            10 => "zoom (Z): clica pra aproximar, Alt+clique afasta".into(),
            11 => "chop: clica/arrasta sobre um clipe pra fatiar nas batidas detectadas".into(),
            12 => "pintar (B): arrasta na timeline pra pintar cópias do clipe selecionado".into(),
            13 => "playback (Y): clica na timeline pra tocar a partir dali".into(),
            _ => "selecionar (E)".into(),
        };
    }

    /// Conta-gotas: pega a cor do frame cru no ponto clicado e
    /// joga o matiz dela no Chroma Key do clipe selecionado.
    fn pick_chroma_color(&mut self, u: f32, v: f32) {
        let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) else { return };
        let clip_id = self.project.clips[sel].id;
        let frame = self
            .overlay_cache
            .get(&clip_id)
            .map(|(_, f)| f.clone())
            .or_else(|| self.raw_frame.as_ref().map(|(_, _, _, f)| f.clone()));
        let Some(frame) = frame else {
            self.status = "sem frame na prévia pra pegar a cor".into();
            return;
        };
        let x = ((u * frame.w as f32) as u32).min(frame.w - 1);
        let y = ((v * frame.h as f32) as u32).min(frame.h - 1);
        let px = frame.px(x as i32, y as i32);
        let hue = effects::hue_of_rgb(px[0], px[1], px[2]);
        let clip = &mut self.project.clips[sel];
        if !clip.has_effect(EffectKind::ChromaKey) {
            clip.add_effect(EffectKind::ChromaKey);
        }
        for e in &mut clip.effects {
            if e.kind == EffectKind::ChromaKey {
                e.params[0] = hue * 100.0;
                e.enabled = true;
                e.intensity = 100.0;
            }
        }
        self.last_sig.clear();
        self.status = format!("cor-chave pega da prévia (matiz {:.0}°) — ajusta tolerância/suavidade no efeito", hue * 360.0);
    }

    fn start_tracking(&mut self, sel: usize, point_uv: (f32, f32)) {
        let clip = self.project.clips[sel].clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.track_cancel.store(false, Ordering::Relaxed);
        self.track_progress.store(0, Ordering::Relaxed);
        self.track_clip = Some(sel);
        media::spawn_track(clip, point_uv, tx, self.track_cancel.clone(), self.track_progress.clone());
        self.track_rx = Some(rx);
        self.status = "rastreando o objeto...".into();
    }

    /// Recebe o resultado da varredura de dispositivos (thread
    /// separada) e guarda no cache com o horário.
    fn poll_device_scan(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.device_rx else { return };
        match rx.try_recv() {
            Ok(scan) => {
                self.device_inputs = scan.inputs;
                self.device_outputs = scan.outputs;
                self.device_input_error = scan.input_error;
                self.device_output_error = scan.output_error;
                self.device_fetched_at = Some(Instant::now());
                self.device_loading = false;
                self.device_rx = None;
                ctx.request_repaint();
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                // menu/aba abertos mostram "carregando..." e
                // precisam redesenhar quando a lista chegar
                ctx.request_repaint_after(Duration::from_millis(120));
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.device_loading = false;
                self.device_rx = None;
                if self.device_fetched_at.is_none() {
                    self.device_input_error =
                        Some("a busca de dispositivos falhou".into());
                    self.device_output_error =
                        Some("a busca de dispositivos falhou".into());
                    self.device_fetched_at = Some(Instant::now());
                }
            }
        }
    }

    /// Garante uma varredura em segundo plano se nunca listou
    /// ou se o cache passou de 60s (ou se forçou). Nunca espera:
    /// quem chama desenha com o cache atual na mesma hora.
    fn ensure_device_scan(&mut self, force: bool) {
        if self.device_loading {
            return;
        }
        let stale = self
            .device_fetched_at
            .map(|t| t.elapsed() > Duration::from_secs(60))
            .unwrap_or(true);
        if !force && !stale {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        media::spawn_audio_device_scan(tx);
        self.device_rx = Some(rx);
        self.device_loading = true;
    }

    /// Itens de gravar/escolher microfone e saída, reutilizados
    /// no menu Áudio do topo, no botão direito da timeline e na
    /// aba Áudio das Configurações. Abre na hora: a lista vem
    /// do cache e a busca roda em segundo plano.
    fn audio_device_items(&mut self, ui: &mut egui::Ui) {
        self.poll_device_scan(ui.ctx());
        self.ensure_device_scan(false);
        let mic_label = if self.mic_rec.is_some() {
            "● Parar gravação"
        } else {
            "Gravar (microfone)"
        };
        if ui.button(mic_label).clicked() {
            self.toggle_mic();
            ui.close();
        }
        // foto do cache pra desenhar sem segurar empréstimo
        let inputs = self.device_inputs.clone();
        let outputs = self.device_outputs.clone();
        let input_error = self.device_input_error.clone();
        let output_error = self.device_output_error.clone();
        let loading = self.device_loading;
        let mut refresh = false;
        let current_mic = mic_device();
        ui.menu_button("Escolher microfone", |ui| {
            ui.set_min_width(220.0);
            let label = if current_mic.is_empty() {
                "● Microfone padrão do sistema".to_string()
            } else {
                "○ Microfone padrão do sistema".to_string()
            };
            if ui.button(label).clicked() {
                set_mic_device("");
                self.status = "microfone: padrão do sistema".into();
                ui.close();
            }
            if loading {
                ui.label(
                    egui::RichText::new("carregando dispositivos...")
                        .small()
                        .color(muted()),
                );
            } else if inputs.is_empty() {
                ui.label(
                    egui::RichText::new(
                        input_error.as_deref().unwrap_or(
                            "não consegui listar os microfones — fica o padrão do sistema",
                        ),
                    )
                    .small()
                    .color(muted()),
                );
            }
            for name in &inputs {
                let label = if *name == current_mic {
                    format!("● {name}")
                } else {
                    format!("○ {name}")
                };
                if ui.button(label).clicked() {
                    set_mic_device(name);
                    self.status = format!("microfone: {name}");
                    ui.close();
                }
            }
            ui.separator();
            if ui.button("Atualizar lista").clicked() {
                // sem fechar o menu: mostra "carregando..." e a
                // lista troca quando a thread responder
                refresh = true;
            }
        });
        let current_out = media::audio_output();
        ui.menu_button("Saída de áudio", |ui| {
            ui.set_min_width(220.0);
            let label = if current_out.is_empty() {
                "● Saída padrão do sistema".to_string()
            } else {
                "○ Saída padrão do sistema".to_string()
            };
            if ui.button(label).clicked() {
                set_audio_output_pref("");
                self.status = "saída de áudio: padrão do sistema".into();
                ui.close();
            }
            if loading {
                ui.label(
                    egui::RichText::new("carregando dispositivos...")
                        .small()
                        .color(muted()),
                );
            } else if outputs.is_empty() {
                ui.label(
                    egui::RichText::new(
                        output_error.as_deref().unwrap_or(
                            "não consegui listar as saídas — fica a padrão do sistema",
                        ),
                    )
                    .small()
                    .color(muted()),
                );
            }
            for name in &outputs {
                let label = if *name == current_out {
                    format!("● {name}")
                } else {
                    format!("○ {name}")
                };
                if ui.button(label).clicked() {
                    set_audio_output_pref(name);
                    self.status = if cfg!(windows) {
                        format!(
                            "saída salva: {name} (no Windows a prévia continua na padrão do sistema)"
                        )
                    } else {
                        format!("saída de áudio: {name}")
                    };
                    ui.close();
                }
            }
            if cfg!(windows) && !outputs.is_empty() {
                ui.label(
                    egui::RichText::new(
                        "no Windows a prévia toca na saída padrão do sistema; a lista é pra conferência e a escolha fica salva",
                    )
                    .small()
                    .color(muted()),
                );
            }
            ui.separator();
            if ui.button("Atualizar lista").clicked() {
                refresh = true;
            }
        });
        if refresh {
            self.ensure_device_scan(true);
        }
        if self.device_loading {
            ui.ctx().request_repaint_after(Duration::from_millis(120));
        }
    }

    /// Microfone: começa/para a gravação direto na timeline.
    fn toggle_mic(&mut self) {
        if let Some(rec) = self.mic_rec.take() {
            let at = self.mic_at;
            match rec.stop() {
                Ok(path) => {
                    // primeira trilha de áudio livre no trecho (A2..A5)
                    let track = self.project.free_audio_track(at, 1.0);
                    self.add_files_at(vec![path], Some((at, track)));
                    self.status = "gravação do microfone na timeline".into();
                }
                Err(e) => self.status = e,
            }
            return;
        }
        let dir = appdata::data_dir();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let path = dir.join(format!("gravacao-mic-{stamp}.wav"));
        match media::MicRecorder::start(path, Some(&mic_device())) {
            Ok(rec) => {
                self.mic_at = self.playhead;
                self.mic_rec = Some(rec);
                self.status = "gravando do microfone — clica no mic de novo pra parar".into();
            }
            Err(e) => self.status = e,
        }
    }

    /// Desenhar (paint FL): pinta uma cópia do clipe selecionado
    /// no tempo/trilha clicados, sem empilhar no mesmo lugar.
    fn paint_at(&mut self, t: f64, track: u8) {
        let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) else {
            self.status = "seleciona um clipe pra pintar cópias dele".into();
            return;
        };
        let t = t.max(0.0);
        if let Some((lt, ltr)) = self.last_paint {
            if ltr == track && (lt - t).abs() < self.project.clips[sel].duration() * 0.9 {
                return;
            }
        }
        self.snapshot();
        let mut clip = self.project.clips[sel].clone();
        clip.id = self.next_id;
        self.next_id += 1;
        clip.group = 0;
        clip.link_id = 0;
        if track == 0 {
            // V1: entra no fim da base (sequência)
            self.project.clips.push(clip);
        } else {
            clip.track = track;
            clip.start_time = t;
            self.project.clips.push(clip);
        }
        let idx = self.project.clips.len() - 1;
        let c = self.project.clips[idx].clone();
        self.spawn_thumb(&c);
        self.last_paint = Some((t, track));
        self.status = format!("cópia pintada na {}", track_name(track));
    }

    /// Chop FL: fatia o clipe `idx` em todas as batidas
    /// detectadas dentro dele.
    fn chop_clip(&mut self, idx: usize) -> bool {
        if self.beat_markers.is_empty() {
            self.status = "sem batidas detectadas — detecta na aba Áudio primeiro".into();
            return false;
        }
        let start = self.project.clip_start(idx);
        let end = start + self.project.clips[idx].duration();
        let mut beats: Vec<f64> = self
            .beat_markers
            .iter()
            .copied()
            .filter(|b| *b > start + 0.05 && *b < end - 0.05)
            .collect();
        if beats.is_empty() {
            self.status = "nenhuma batida dentro desse clipe".into();
            return false;
        }
        beats.sort_by(|a, b| b.partial_cmp(a).unwrap());
        self.snapshot();
        let mut cut = 0;
        for b in beats {
            if self.blade_cut(idx, b) {
                cut += 1;
            }
        }
        if cut == 0 {
            self.undo.pop();
            false
        } else {
            self.status = format!("chop: clipe fatiado em {cut} batida(s)");
            true
        }
    }


    fn grid_snap(&self) -> Option<(f64, u8)> {
        if self.grid_on { Some((self.grid_bpm, self.grid_div)) } else { None }
    }
    fn save_grid_prefs(&self) {
        GRID_BPM_BITS.store(self.grid_bpm.clamp(20.0, 400.0).to_bits(), Ordering::Relaxed);
        GRID_ON.store(self.grid_on, Ordering::Relaxed);
        GRID_DIV.store(self.grid_div.min(3), Ordering::Relaxed);
        save_prefs(ui_zoom());
    }

    /// Largura visível da timeline (último frame) pra zoom/centro.
    fn tl_viewport_w(&self) -> f32 {
        self.tl_viewport.map(|r| r.width()).unwrap_or(900.0)
    }
    /// Zoom total: tudo cabe na área útil (Shift+4 / ajustar).
    fn tl_fit_all(&mut self) {
        let total = self.project.total_duration().max(1.0);
        self.zoom = tl_fit_zoom(self.tl_viewport_w(), 68.0, total);
        self.tl_offset.x = 0.0;
    }
    /// Centraliza o playhead na área útil, mantendo o zoom (Shift+0).
    fn tl_center_playhead(&mut self) {
        let w = self.tl_viewport_w();
        self.tl_offset.x =
            (68.0 + self.playhead as f32 * self.zoom - w / 2.0).max(0.0);
    }
    /// Nível de zoom fixo (Shift+1/2/3), centrado no playhead.
    fn tl_zoom_level(&mut self, zoom: f32) {
        self.zoom = zoom.clamp(TL_ZOOM_MIN, TL_ZOOM_MAX);
        self.tl_center_playhead();
    }
    /// Zoom num trecho de tempo (seleção/clipe), com respiro.
    fn tl_zoom_range(&mut self, t1: f64, t2: f64) {
        let span = (t2 - t1).abs().max(0.05);
        let margin = span * 0.08;
        let (zoom, offset) =
            tl_zoom_selection(self.tl_viewport_w(), 68.0, t1 - margin, t2 + margin);
        self.zoom = zoom;
        self.tl_offset.x = offset;
    }
    /// Corta o clipe no tempo t (Insert = no cursor do mouse,
    /// Shift+clique direito). `track` restringe à trilha clicada.
    fn cut_at_time(&mut self, t: f64, track: Option<u8>) -> bool {
        let idx = self.project.clips.iter().enumerate().find(|(i, c)| {
            if let Some(tr) = track {
                // A1 é o áudio da V1: cortar ali corta a base
                let want = if tr == 3 { 0 } else { tr };
                if c.track != want {
                    return false;
                }
            }
            let start = self.project.clip_start(*i);
            t > start + 0.03 && t < start + c.duration() - 0.03
        }).map(|(i, _)| i);
        match idx {
            Some(i) => {
                self.snapshot();
                if self.blade_cut(i, t) {
                    self.seek(self.playhead.min(self.project.total_duration()));
                    true
                } else {
                    self.undo.pop();
                    false
                }
            }
            None => {
                self.status = "nada pra cortar aqui — põe o mouse sobre um clipe".into();
                false
            }
        }
    }
    /// O atalho remapeável desse comando foi apertado agora?
    /// Modificadores têm que bater exatamente (Ctrl+B ≠ B).
    fn bind_pressed(&self, ctx: &egui::Context, id: &str) -> bool {
        let Some(bind) = keybind_for(id) else { return false };
        let Some(key) = bind.egui_key() else { return false };
        ctx.input(|i| {
            i.key_pressed(key)
                && i.modifiers.ctrl == bind.ctrl
                && i.modifiers.shift == bind.shift
                && i.modifiers.alt == bind.alt
        })
    }

    fn timeline(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("timeline")
            .resizable(true)
            .default_height(300.0)
            .height_range(190.0..=560.0)
            .frame(panel_frame(panel()))
            .show(ctx, |ui| {
                // barra quebra pra segunda linha em janela estreita/
                // zoom alto: nada desenha por cima de botão/seletor
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new("TIMELINE").strong().color(accent_light()))
                        .on_hover_text("navegação FL: roda rola trilhas · Shift+roda rola o tempo · Alt+roda ou Ctrl+roda zoom no cursor · Ctrl+Alt+roda zoom vertical · botão do meio arrastar = pan · Alt segurado desliga o ímã");
                    ui.separator();
                    if lucide_icon_button(ui, LIcon::Scissors, self.tool == 1, true, "cortar")
                        .on_hover_text("cortar (C): clica no clipe pra cortar ali · Shift+C corta no playhead · Insert corta no cursor")
                        .clicked()
                    {
                        self.tool = if self.tool == 1 { 0 } else { 1 };
                        self.status = if self.tool == 1 {
                            "cortar (C): clica no clipe pra cortar ali (Esc volta)".into()
                        } else {
                            "selecionar (E)".into()
                        };
                    }
                    if lucide_icon_button(ui, LIcon::Copy, false, true, "duplicar")
                        .on_hover_text("duplicar clipe (Ctrl+D) · Ctrl+clique: duplicar vinculado (editar uma cópia edita todas)")
                        .clicked()
                    {
                        let linked = ui.input(|i| i.modifiers.ctrl);
                        self.duplicate_selected(linked);
                    }
                    if lucide_icon_button(ui, LIcon::Trash, false, true, "apagar")
                        .on_hover_text("apagar clipe selecionado (Delete)")
                        .clicked()
                    {
                        self.delete_selected();
                    }
                    ui.separator();
                    if lucide_icon_button(ui, LIcon::Repeat, self.loop_playback, true, "loop")
                        .on_hover_text("LOOP: quando o vídeo acabar, volta pro início e continua")
                        .clicked()
                    {
                        self.loop_playback = !self.loop_playback;
                        self.status = if self.loop_playback {
                            "loop ligado".into()
                        } else {
                            "loop desligado".into()
                        };
                    }
                    ui.separator();
                    self.overlap_mode_selector(ui, true);
                    ui.separator();
                    // grade de BPM estilo playlist do FL Studio
                    let mut grid_changed = false;
                    if lucide_icon_button(ui, LIcon::Grid3x3, self.grid_on, true, "grade")
                        .on_hover_text("grade de BPM estilo FL (compassos/batidas na régua)")
                        .clicked()
                    {
                        self.grid_on = !self.grid_on;
                        grid_changed = true;
                    }
                    ui.label("BPM");
                    grid_changed |= ui
                        .add(egui::DragValue::new(&mut self.grid_bpm).range(40.0..=240.0).speed(0.5))
                        .changed();
                    let div_labels = ["compasso", "beat", "1/2 beat", "1/4 beat"];
                    egui::ComboBox::from_id_salt("grid-div")
                        .selected_text(div_labels[self.grid_div.min(3) as usize])
                        .show_ui(ui, |ui| {
                            for (i, label) in div_labels.iter().enumerate() {
                                if ui.selectable_value(&mut self.grid_div, i as u8, *label).changed() {
                                    grid_changed = true;
                                }
                            }
                        });
                    if grid_changed {
                        self.save_grid_prefs();
                    }
                    ui.separator();
                    lucide_label(ui, LIcon::ZoomIn);
                    ui.add(egui::Slider::new(&mut self.zoom, TL_ZOOM_MIN..=TL_ZOOM_MAX).logarithmic(true).show_value(false))
                        .on_hover_text("zoom da timeline");
                    if lucide_icon_button(ui, LIcon::Maximize2, false, true, "ajustar").on_hover_text("ajustar: mostrar tudo (Shift+4) · Alt+roda ou Ctrl+roda zoom no cursor").clicked() {
                        self.tl_fit_all();
                    }
                    ui.separator();
                    // formato do canvas (veio da segunda linha do topo)
                    lucide_label(ui, LIcon::Film);
                    let mut format = self.project.format;
                    egui::ComboBox::from_id_salt("format")
                        .selected_text(self.project.canvas_label())
                        .show_ui(ui, |ui| {
                            for f in CanvasFormat::all() {
                                ui.selectable_value(&mut format, f, f.label());
                            }
                        });
                    if format != self.project.format {
                        // entrando no personalizado: começa do tamanho
                        // do formato anterior, não de um número solto
                        if format == CanvasFormat::Custom {
                            let (w, h) = self.project.canvas_export_size(true);
                            self.project.custom_width = w;
                            self.project.custom_height = h;
                        }
                        self.project.format = format;
                        self.texture = None;
                        self.last_sig.clear();
                        self.start_preview();
                    }
                    // tamanho personalizado: largura x altura digitadas,
                    // valem pra prévia e exportação (salvo no projeto)
                    if self.project.format == CanvasFormat::Custom {
                        let rw = ui
                            .add(
                                egui::DragValue::new(&mut self.project.custom_width)
                                    .range(16..=7680)
                                    .speed(1.0),
                            )
                            .on_hover_text("largura do vídeo (px) — ímpar arredonda pra par na exportação");
                        ui.label("×");
                        let rh = ui
                            .add(
                                egui::DragValue::new(&mut self.project.custom_height)
                                    .range(16..=7680)
                                    .speed(1.0),
                            )
                            .on_hover_text("altura do vídeo (px) — ímpar arredonda pra par na exportação");
                        if rw.drag_stopped() || rh.drag_stopped() || rw.lost_focus() || rh.lost_focus() {
                            self.texture = None;
                            self.last_sig.clear();
                            self.start_preview();
                        }
                    }
                    // EXPORT inline na barra que quebra de linha: sem
                    // texto de ajuda nem layout right_to_left, nada
                    // desenha por cima de botão/seletor em zoom nenhum
                    // (a ajuda virou tooltip do TIMELINE/ajustar)
                    if lucide_button(ui, LIcon::Download, "EXPORT", true, !self.project.clips.is_empty())
                        .on_hover_text("exportar vídeo")
                        .clicked()
                    {
                        self.export_open = true;
                    }
                });
                self.timeline_canvas(ui);
            });
    }

    fn timeline_canvas(&mut self, ui: &mut egui::Ui) {
        let total = self.project.total_duration();
        let pad = 68.0f32; // coluna dos cabeçalhos de trilha
        // faixas V3/V2/V1/A1/A2/A3 com altura ajustável (borda inferior)
        let lane_labels = ["V5", "V4", "V3", "V2", "V1", "A1", "A2", "A3", "A4", "A5"];
        let mut lanes: Vec<(&str, f32, f32)> = Vec::new(); // nome, y rel, altura
        let mut ly = 26.0f32;
        for (n, label) in lane_labels.iter().enumerate() {
            let h = self.track_heights[n];
            lanes.push((label, ly, h));
            ly += h + 2.0;
        }
        let _ = ly;
        // Navegação FL Studio: a roda é nossa (ScrollArea sem
        // mouse_wheel), o offset é nosso e a barra de rolagem
        // continua funcionando pela sincronização no fim.
        let viewport = self
            .tl_viewport
            .unwrap_or_else(|| ui.available_rect_before_wrap());
        let (mods, wheel, zoom_delta, pointer_pos, middle_down, middle_pressed) =
            ui.input(|i| {
                (
                    i.modifiers,
                    i.smooth_scroll_delta,
                    i.zoom_delta(),
                    i.pointer.latest_pos(),
                    i.pointer.button_down(egui::PointerButton::Middle),
                    i.pointer.button_pressed(egui::PointerButton::Middle),
                )
            });
        let over_tl = pointer_pos.map_or(false, |p| viewport.contains(p));
        if wheel == egui::Vec2::ZERO && (zoom_delta - 1.0).abs() < 0.0001 {
            self.tl_wheel_latch = None;
        }
        if over_tl && (wheel != egui::Vec2::ZERO || (zoom_delta - 1.0).abs() > 0.0001) {
            let pos = pointer_pos.unwrap();
            // Ctrl+roda chega como zoom_delta (sem smooth delta);
            // pinch idem. O modo trava durante o deslize pra soltar
            // o Alt no meio não virar rolagem de trilhas.
            let raw = if (zoom_delta - 1.0).abs() > 0.0001 && wheel == egui::Vec2::ZERO {
                if mods.ctrl && (mods.alt || mods.shift) {
                    TlWheel::ZoomVertical
                } else {
                    TlWheel::ZoomHorizontal
                }
            } else {
                tl_wheel_action(mods.ctrl, mods.alt, mods.shift)
            };
            if self.tl_wheel_latch.is_none()
                && matches!(raw, TlWheel::ZoomHorizontal | TlWheel::ZoomVertical)
            {
                self.tl_wheel_latch = Some(raw);
            }
            let action = self.tl_wheel_latch.unwrap_or(raw);
            match action {
                TlWheel::ScrollVertical => {
                    self.tl_offset.y -= wheel.y;
                    self.tl_offset.x -= wheel.x;
                }
                TlWheel::ScrollHorizontal => {
                    self.tl_offset.x -= wheel.x + wheel.y;
                }
                TlWheel::ZoomHorizontal => {
                    let factor = if (zoom_delta - 1.0).abs() > 0.0001 {
                        zoom_delta
                    } else {
                        ((wheel.x + wheel.y) / 200.0).exp()
                    };
                    let (zoom, offset_x) = tl_zoom_at_cursor(
                        self.zoom,
                        factor,
                        self.tl_offset.x,
                        pos.x - viewport.min.x,
                        pad,
                    );
                    self.zoom = zoom;
                    self.tl_offset.x = offset_x;
                }
                TlWheel::ZoomVertical => {
                    let factor = if (zoom_delta - 1.0).abs() > 0.0001 {
                        zoom_delta
                    } else {
                        ((wheel.x + wheel.y) / 200.0).exp()
                    };
                    let (heights, ratio) =
                        tl_scale_track_heights(self.track_heights, factor);
                    self.track_heights = heights;
                    // ponto sob o cursor fica no lugar (régua fixa)
                    let rel_y = pos.y - viewport.min.y;
                    let content_y = self.tl_offset.y + rel_y;
                    self.tl_offset.y =
                        (26.0 + (content_y - 26.0) * ratio - rel_y).max(0.0);
                }
            }
            ui.ctx().input_mut(|input| {
                input.smooth_scroll_delta = egui::Vec2::ZERO;
            });
            ui.ctx().request_repaint();
        }
        // Pan com botão do meio (mão FL): apertou dentro da
        // timeline, arrastar move tempo e trilhas juntos.
        if middle_pressed && over_tl {
            if let Some(pos) = pointer_pos {
                self.tl_pan = Some((pos, self.tl_offset));
            }
        }
        if middle_down {
            if let (Some((start_pos, start_offset)), Some(pos)) =
                (self.tl_pan, pointer_pos)
            {
                self.tl_offset = tl_pan_offset(start_offset, start_pos, pos);
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                ui.ctx().request_repaint();
            }
        } else if self.tl_pan.is_some()
            && !ui.input(|i| i.pointer.button_down(egui::PointerButton::Secondary))
        {
            self.tl_pan = None;
        }
        // conteúdo pode ter encolhido (zoom out): prende o offset.
        // content_w/height recalculados com o zoom novo da roda.
        let content_w = (total as f32 * self.zoom + pad * 2.0 + 60.0)
            .max(ui.available_width());
        let height = 26.0
            + self.track_heights.iter().map(|h| h + 2.0).sum::<f32>()
            + 2.0;
        self.tl_offset = tl_clamp_offset(
            self.tl_offset,
            egui::vec2(content_w, height),
            viewport.size(),
        );
        // zoom vertical mudou as alturas: refaz as faixas já
        lanes.clear();
        let mut ly = 26.0f32;
        for (n, label) in lane_labels.iter().enumerate() {
            let h = self.track_heights[n];
            lanes.push((label, ly, h));
            ly += h + 2.0;
        }
        let lane_of_track = |track: u8| -> (f32, f32) {
            let n = match track {
                6 => 0,
                5 => 1,
                2 => 2,
                1 => 3,
                3 => 6,
                4 => 7,
                7 => 8,
                8 => 9,
                _ => 4,
            };
            (lanes[n].1, lanes[n].2)
        };
        let track_at_y = |rel_y: f32| -> u8 {
            for (n, (_, y, h)) in lanes.iter().enumerate() {
                if rel_y < y + h + 1.0 {
                    return [6u8, 5, 2, 1, 0, 3, 3, 4, 7, 8][n];
                }
            }
            4
        };
        let scroll_out = egui::ScrollArea::both()
            .id_salt("tl-scroll")
            .auto_shrink([false, false])
            .scroll_source(egui::containers::scroll_area::ScrollSource {
                scroll_bar: true,
                drag: false,
                mouse_wheel: false,
            })
            .scroll_offset(self.tl_offset)
            .show(ui, |ui| {
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(content_w, height), egui::Sense::click_and_drag());
            // geometria pro drop externo: arquivo solto em cima
            // da timeline cai na trilha/tempo onde o mouse soltou
            self.timeline_geom = Some(TimelineGeom {
                visible: ui.clip_rect().intersect(rect),
                origin: rect.min,
                pad,
                zoom: self.zoom,
                lanes: lanes
                    .iter()
                    .enumerate()
                    .map(|(n, (_, y, h))| (*y, *h, [6u8, 5, 2, 1, 0, 3, 3, 4, 7, 8][n]))
                    .collect(),
            });
            let painter = ui.painter_at(rect);
            let origin = rect.min;
            let zoom = self.zoom;
            let x_of = |t: f64| origin.x + pad + t as f32 * zoom;
            let t_of = |x: f32| ((x - origin.x - pad) / zoom) as f64;

            // fundo + régua
            painter.rect_filled(rect, 0.0, bg());
            let ruler = egui::Rect::from_min_size(origin, egui::vec2(content_w, 24.0));
            painter.rect_filled(ruler, 0.0, panel());
            // régua: ou segundos ou compassos do BPM, nunca os dois
            // (grade ligada esconde a marcação de segundos)
            let step = [0.5f64, 1.0, 2.0, 5.0, 10.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0, 3600.0]
                .into_iter()
                .find(|s| *s as f32 * self.zoom >= 56.0)
                .unwrap_or(3600.0);
            let mut tt = 0.0;
            while !self.grid_on && tt <= total + step {
                let x = x_of(tt);
                painter.line_segment(
                    [egui::pos2(x, origin.y + 14.0), egui::pos2(x, origin.y + 24.0)],
                    egui::Stroke::new(1.0_f32, border()),
                );
                painter.text(
                    egui::pos2(x + 3.0, origin.y + 4.0),
                    egui::Align2::LEFT_TOP,
                    fmt_time(tt),
                    egui::FontId::monospace(10.0),
                    muted(),
                );
                tt += step;
            }

            // marcadores de batida (beat sync)
            for &bt in &self.beat_markers {
                let x = x_of(bt);
                painter.line_segment(
                    [egui::pos2(x, origin.y), egui::pos2(x, origin.y + 24.0)],
                    egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(0x4A, 0xFF, 0x8C)),
                );
                painter.circle_filled(
                    egui::pos2(x, origin.y + 24.0),
                    2.5,
                    egui::Color32::from_rgb(0x4A, 0xFF, 0x8C),
                );
            }

            // grade de BPM estilo FL: compassos numerados na
            // régua, linhas de beat/compasso atravessando as faixas
            if self.grid_on {
                let beat = 60.0 / self.grid_bpm.clamp(20.0, 400.0);
                let step = grid_step(self.grid_bpm, self.grid_div);
                let lanes_bottom = origin.y + height;
                let mut n = 0i64;
                loop {
                    let t = n as f64 * step;
                    if t > total + step || n > 4000 { break; }
                    let x = x_of(t);
                    let beats = t / beat;
                    let is_bar = (beats / 4.0).fract().abs() < 0.001;
                    let is_beat = beats.fract().abs() < 0.001;
                    let (w, col) = if is_bar {
                        (1.6_f32, accent())
                    } else if is_beat {
                        (1.0_f32, muted())
                    } else {
                        (0.7_f32, border())
                    };
                    painter.line_segment(
                        [egui::pos2(x, origin.y + 24.0), egui::pos2(x, lanes_bottom)],
                        egui::Stroke::new(w, col),
                    );
                    if is_bar {
                        painter.text(
                            egui::pos2(x + 3.0, origin.y + 4.0),
                            egui::Align2::LEFT_TOP,
                            format!("{}", (beats / 4.0).round() as i64 + 1),
                            egui::FontId::monospace(11.0),
                            accent_light(),
                        );
                    }
                    n += 1;
                }
            }

            // trilhas V3/V2/V1/A1/A2/A3
            for (label, ty, th) in lanes.iter().copied() {
                let row = egui::Rect::from_min_size(
                    egui::pos2(origin.x, origin.y + ty),
                    egui::vec2(content_w, th),
                );
                painter.rect_filled(row, 0.0, if label == "V1" { panel() } else { bg() });
                painter.line_segment(
                    [egui::pos2(origin.x, origin.y + ty + th), egui::pos2(origin.x + content_w, origin.y + ty + th)],
                    egui::Stroke::new(1.0_f32, border()),
                );
                // cabeçalho: olho, cadeado, nome
                painter.text(egui::pos2(origin.x + 8.0, origin.y + ty + th / 2.0), egui::Align2::LEFT_CENTER, "", egui::FontId::proportional(11.0), muted());
                painter.text(egui::pos2(origin.x + 28.0, origin.y + ty + th / 2.0), egui::Align2::LEFT_CENTER, "", egui::FontId::proportional(10.0), muted());
                // alça da borda inferior (arrasta pra mudar a grossura)
                painter.line_segment(
                    [
                        egui::pos2(origin.x + 6.0, origin.y + ty + th),
                        egui::pos2(origin.x + pad - 8.0, origin.y + ty + th),
                    ],
                    egui::Stroke::new(2.0_f32, border()),
                );
                painter.text(
                    egui::pos2(origin.x + 48.0, origin.y + ty + th / 2.0),
                    egui::Align2::LEFT_CENTER,
                    label,
                    egui::FontId::monospace(12.0),
                    if label == "V1" { accent() } else { muted() },
                );
            }

            // clipes nas trilhas: V1 sequencial, resto no start_time
            let mut clip_rects: Vec<egui::Rect> = Vec::new();
            let mut mute_rects: Vec<Option<egui::Rect>> = Vec::new();
            for (i, clip) in self.project.clips.iter().enumerate() {
                let (lane_rel, lane_h) = lane_of_track(clip.track);
                let lane_y = origin.y + lane_rel;
                // V1 sequencial com overlap: quem entra recua pra
                // dentro do anterior (crossfade estilo FL)
                let clip_start = self.project.clip_start(i);
                let x0 = x_of(clip_start);
                let x1 = x_of(clip_start + clip.duration()).max(x0 + 26.0);
                let crect = egui::Rect::from_min_max(
                    egui::pos2(x0 + 1.0, lane_y),
                    egui::pos2(x1 - 1.0, lane_y + lane_h),
                );
                clip_rects.push(crect);
                let selected = self.selected == Some(i);
                let marked = selected || self.extra_selected.contains(&i);
                painter.rect_filled(
                    crect,
                    0.0,
                    if clip.muted {
                        egui::Color32::from_rgb(0x2A, 0x2A, 0x30)
                    } else {
                        egui::Color32::from_rgb(0x3B, 0x1D, 0x5E)
                    },
                );
                // filmstrip
                if let Some(tex) = self.thumbs.get(&clip.id) {
                    let clip_painter = painter.with_clip_rect(crect);
                    let tile_w = lane_h * 16.0 / 9.0;
                    let mut tx = crect.min.x;
                    while tx < crect.max.x {
                        let tile = egui::Rect::from_min_size(
                            egui::pos2(tx, crect.min.y),
                            egui::vec2(tile_w, lane_h),
                        );
                        clip_painter.image(
                            tex.id(),
                            tile,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            egui::Color32::from_white_alpha(if clip.muted { 60 } else { 150 }),
                        );
                        tx += tile_w;
                    }
                }
                // faixa do nome
                let name_h = lane_h.min(30.0);
                let name_rect = egui::Rect::from_min_max(
                    egui::pos2(crect.min.x, crect.max.y - name_h),
                    crect.max,
                );
                painter.rect_filled(name_rect, 0.0, egui::Color32::from_black_alpha(180));
                let fx = clip.effects.iter().filter(|e| e.enabled).count();
                let mut label = if fx > 0 {
                    format!("{} {}  ·  {:.1}s  ·  {fx} efeito(s)", clip.kind.badge(), clip.name, clip.duration())
                } else {
                    format!("{} {}  ·  {:.1}s", clip.kind.badge(), clip.name, clip.duration())
                };
                if clip.muted {
                    label = format!("mutado · {label}");
                }
                if clip.link_id != 0 {
                    label = format!("vinculado · {label}");
                }
                // marquinhas onde cada repetição do loop começa
                if clip.is_looping() {
                    for b in clip.loop_boundaries() {
                        let bx = x_of(clip_start + b);
                        if bx > crect.min.x + 2.0 && bx < crect.max.x - 2.0 {
                            painter.line_segment(
                                [
                                    egui::pos2(bx, crect.min.y),
                                    egui::pos2(bx, crect.max.y),
                                ],
                                egui::Stroke::new(
                                    1.5_f32,
                                    egui::Color32::from_white_alpha(170),
                                ),
                            );
                        }
                    }
                }
                // região da transição no começo do clipe (junção
                // ou entrada no início da timeline)
                let entry_dur = if clip.join_transition != Transition::None {
                    Some(clip.join_transition_dur)
                } else if clip.transition != Transition::None {
                    Some(clip.transition_dur)
                } else {
                    None
                };
                if let Some(entry_dur) = entry_dur.filter(|_| clip.track == 0) {
                    let tw = (entry_dur as f32 * self.zoom)
                        .min(crect.width());
                    if tw > 3.0 {
                        let trect = egui::Rect::from_min_size(
                            crect.min,
                            egui::vec2(tw, crect.height()),
                        );
                        painter.rect_filled(
                            trect,
                            0.0,
                            egui::Color32::from_rgba_unmultiplied(168, 85, 247, 90),
                        );
                        painter.line_segment(
                            [
                                egui::pos2(crect.min.x + tw, crect.min.y),
                                egui::pos2(crect.min.x + tw, crect.max.y),
                            ],
                            egui::Stroke::new(1.5_f32, accent_light()),
                        );
                    }
                }
                painter.with_clip_rect(crect).text(
                    egui::pos2(crect.min.x + 7.0, (crect.max.y - 22.0).max(crect.min.y + 3.0)),
                    egui::Align2::LEFT_TOP,
                    label,
                    egui::FontId::proportional(12.5),
                    if clip.muted { muted() } else { egui::Color32::WHITE },
                );
                // botão mutar/desmutar no canto do clipe com áudio
                if clip.has_audio && crect.width() > 44.0 {
                    let mrect = egui::Rect::from_min_size(
                        egui::pos2(crect.max.x - 24.0, crect.min.y + 3.0),
                        egui::vec2(20.0, 16.0),
                    );
                    painter.rect_filled(
                        mrect,
                        0.0,
                        if clip.muted { accent() } else { egui::Color32::from_black_alpha(170) },
                    );
                    painter.text(
                        mrect.center(),
                        egui::Align2::CENTER_CENTER,
                        "M",
                        egui::FontId::proportional(11.0),
                        egui::Color32::WHITE,
                    );
                    mute_rects.push(Some(mrect));
                } else {
                    mute_rects.push(None);
                }
                if !clip.text.trim().is_empty() {
                    painter.text(
                        egui::pos2(crect.min.x + 7.0, crect.min.y + 5.0),
                        egui::Align2::LEFT_TOP,
                        "T",
                        egui::FontId::proportional(13.0),
                        lavender(),
                    );
                }
                painter.rect_stroke(
                    crect,
                    0.0,
                    egui::Stroke::new(
                        if marked { 2.0_f32 } else { 1.0_f32 },
                        if marked {
                            accent()
                        } else if clip.link_id != 0 {
                            accent_light()
                        } else {
                            border()
                        },
                    ),
                    egui::StrokeKind::Inside,
                );
                if selected {
                    for edge_x in [crect.min.x + 5.0, crect.max.x - 5.0] {
                        painter.line_segment(
                            [
                                egui::pos2(edge_x, crect.center().y - 16.0),
                                egui::pos2(edge_x, crect.center().y + 16.0),
                            ],
                            egui::Stroke::new(3.0_f32, egui::Color32::WHITE),
                        );
                    }
                }
            }
            // OVERLAP estilo FL Studio: região sobreposta mostra
            // as curvas de crossfade em X (quem sai descendo em
            // rosa, quem entra subindo em verde-água), igual ao
            // print — na V1, nas trilhas sobrepostas e também na
            // A1 quando é overlap da base
            for (track, ov_start, ov_end) in self.project.overlap_regions() {
                let lanes_to_draw: &[u8] = if track == 0 { &[0, 3] } else { &[track] };
                for &lane_track in lanes_to_draw {
                    // A1 é a faixa 3 das lanes (áudio da base)
                    let (lane_rel, lane_h) = if lane_track == 3 && track == 0 {
                        (lanes[5].1, lanes[5].2)
                    } else {
                        lane_of_track(lane_track)
                    };
                    let x0 = x_of(ov_start);
                    let x1 = x_of(ov_end);
                    if x1 - x0 < 4.0 {
                        continue;
                    }
                    let top = origin.y + lane_rel + 3.0;
                    let bottom = origin.y + lane_rel + lane_h - 3.0;
                    let region = egui::Rect::from_min_max(
                        egui::pos2(x0, origin.y + lane_rel),
                        egui::pos2(x1, origin.y + lane_rel + lane_h),
                    );
                    painter.rect_filled(
                        region,
                        0.0,
                        egui::Color32::from_rgba_unmultiplied(0, 0, 0, 70),
                    );
                    // curvas suaves (gain 1->0 e 0->1, soma 1)
                    let steps = 24;
                    let mut out_pts = Vec::new();
                    let mut in_pts = Vec::new();
                    for n in 0..=steps {
                        let k = n as f64 / steps as f64;
                        let (g_out, g_in) = crate::model::crossfade_gains(k);
                        // suaviza a ponta igual à curva do FL
                        let smooth = |g: f64| g * g * (3.0 - 2.0 * g);
                        let x = x0 + (x1 - x0) * k as f32;
                        out_pts.push(egui::pos2(
                            x,
                            top + (bottom - top) * (1.0 - smooth(g_out)) as f32,
                        ));
                        in_pts.push(egui::pos2(
                            x,
                            top + (bottom - top) * (1.0 - smooth(g_in)) as f32,
                        ));
                    }
                    painter.add(egui::Shape::line(
                        out_pts,
                        egui::Stroke::new(2.0_f32, egui::Color32::from_rgb(0xFF, 0x6E, 0xB4)),
                    ));
                    painter.add(egui::Shape::line(
                        in_pts,
                        egui::Stroke::new(2.0_f32, egui::Color32::from_rgb(0x50, 0xDC, 0xC8)),
                    ));
                    painter.line_segment(
                        [egui::pos2(x0, region.min.y), egui::pos2(x0, region.max.y)],
                        egui::Stroke::new(1.5_f32, egui::Color32::from_white_alpha(160)),
                    );
                    painter.line_segment(
                        [egui::pos2(x1, region.min.y), egui::pos2(x1, region.max.y)],
                        egui::Stroke::new(1.5_f32, egui::Color32::from_white_alpha(160)),
                    );
                }
            }
            // marcadores de transição nas junções da V1: bloco com
            // o nome da transição entre os dois clipes, clicável
            let mut join_marker_rects: Vec<(usize, egui::Rect)> = Vec::new();
            {
                let (v1_y, v1_h) = (origin.y + lanes[4].1, lanes[4].2);
                let mut seen_base = false;
                for (i, clip) in self.project.clips.iter().enumerate() {
                    if clip.track != 0 {
                        continue;
                    }
                    let marker_kind = if clip.join_transition != Transition::None {
                        Some(clip.join_transition)
                    } else if !seen_base && clip.transition != Transition::None {
                        Some(clip.transition)
                    } else {
                        None
                    };
                    if let Some(marker_kind) = marker_kind {
                        let jx = x_of(self.project.clip_start(i));
                        let label = marker_kind.label();
                        let w = (label.chars().count() as f32 * 6.8 + 16.0).clamp(52.0, 150.0);
                        let mrect = egui::Rect::from_center_size(
                            egui::pos2(jx, v1_y + 11.0),
                            egui::vec2(w, 18.0),
                        );
                        join_marker_rects.push((i, mrect));
                        painter.rect_filled(mrect, 0.0, accent());
                        painter.rect_stroke(
                            mrect,
                            0.0,
                            egui::Stroke::new(1.0_f32, accent_light()),
                            egui::StrokeKind::Inside,
                        );
                        // linha da junção descendo pela faixa V1
                        painter.line_segment(
                            [
                                egui::pos2(jx, v1_y + 20.0),
                                egui::pos2(jx, v1_y + v1_h),
                            ],
                            egui::Stroke::new(2.0_f32, accent_light()),
                        );
                        painter.with_clip_rect(mrect).text(
                            mrect.center(),
                            egui::Align2::CENTER_CENTER,
                            label,
                            egui::FontId::proportional(11.0),
                            on_accent(),
                        );
                    }
                    seen_base = true;
                }
            }
            // forma de onda na trilha A1
            {
                for (ci, clip) in self.project.clips.iter().enumerate() {
                    if clip.track != 0 {
                        continue;
                    }
                    let start = self.project.clip_start(ci);
                    if clip.has_audio {
                        let x0 = x_of(start);
                        let x1 = x_of(start + clip.duration());
                        let cy = origin.y + lanes[5].1 + lanes[5].2 / 2.0;
                        let mut x = x0 + 2.0;
                        let mut k = clip.id as f32 * 7.0;
                        while x < x1 - 2.0 {
                            k += 1.0;
                            let amp = (2.0 + (lanes[5].2 / 2.0 - 3.0).max(2.0) * (k * 0.37).sin().abs() * (k * 0.11).cos().abs())
                                * if clip.muted { 0.25 } else { 1.0 };
                            painter.line_segment(
                                [egui::pos2(x, cy - amp), egui::pos2(x, cy + amp)],
                                egui::Stroke::new(1.5_f32, muted()),
                            );
                            x += 3.0;
                        }
                    }
                }
            }
            if self.project.clips.is_empty() {
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "timeline vazia — arrasta vídeo, imagem, GIF ou música pra cá",
                    egui::FontId::proportional(15.0),
                    egui::Color32::GRAY,
                );
            }

            // guia inteligente do ímã (corte grudado)
            if let Some(gx) = self.snap_guide {
                painter.line_segment(
                    [egui::pos2(gx, origin.y), egui::pos2(gx, origin.y + height)],
                    egui::Stroke::new(2.0_f32, egui::Color32::from_rgb(0x22, 0xD3, 0xEE)),
                );
            }
            // playhead
            let px = x_of(self.playhead);
            painter.line_segment(
                [egui::pos2(px, origin.y), egui::pos2(px, origin.y + height)],
                egui::Stroke::new(1.5_f32, accent()),
            );
            painter.rect_filled(
                egui::Rect::from_center_size(egui::pos2(px, origin.y + 8.0), egui::vec2(9.0, 12.0)),
                1.0,
                accent(),
            );

            // Alt segurado = bypass do ímã (FL): snap desligado
            // enquanto segura, sem mexer no toggle
            let snap_eff = self.snap_on && !ui.input(|i| i.modifiers.alt);
            // lâmina (C): cursor do sistema some, guia no ponto de
            // corte e ícone da lâmina seguindo o mouse
            let a1_rect = egui::Rect::from_min_size(
                egui::pos2(origin.x + pad, origin.y + lanes[5].1),
                egui::vec2(content_w, lanes[5].2),
            );
            if matches!(self.tool, 6 | 7 | 8 | 9 | 10 | 11 | 12 | 13) {
                if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
                    if rect.contains(pos) {
                        ui.ctx().set_cursor_icon(match self.tool {
                            7 => egui::CursorIcon::ResizeHorizontal,
                            8 | 12 => egui::CursorIcon::Crosshair,
                            10 => egui::CursorIcon::ZoomIn,
                            _ => egui::CursorIcon::PointingHand,
                        });
                    }
                }
            }
            if self.tool == 1 {
                if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
                    if rect.contains(pos) {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::None);
                        // ímã: gruda em playhead/batidas/bordas/zero
                        let (cut_t, snapped) = snap_blade_time_on(
                            &self.project,
                            self.playhead,
                            &self.beat_markers,
                            t_of(pos.x),
                            zoom,
                            snap_eff,
                            self.grid_snap(),
                        );
                        let cut_pos = egui::pos2(x_of(cut_t), pos.y);
                        let hit = blade_hit(
                            &self.project,
                            &clip_rects,
                            a1_rect,
                            cut_pos,
                            cut_t,
                        );
                        if let Some(i) = hit {
                            let r = clip_rects[i];
                            painter.line_segment(
                                [
                                    egui::pos2(cut_pos.x, r.min.y),
                                    egui::pos2(cut_pos.x, r.max.y),
                                ],
                                egui::Stroke::new(
                                    if snapped { 2.5_f32 } else { 2.0_f32 },
                                    if snapped {
                                        // ciano = grudou, igual ao trim
                                        egui::Color32::from_rgb(0x22, 0xD3, 0xEE)
                                    } else {
                                        egui::Color32::from_rgb(0x38, 0xBD, 0xF8)
                                    },
                                ),
                            );
                        }
                        draw_blade(&painter, cut_pos);
                    }
                }
            }

            // arrastando uma transição sobre a timeline (ou com
            // ela armada pelo clique): destaca o alvo onde ela
            // vai cair — início ou junção mais próxima, sem
            // tolerância apertada, em qualquer altura da timeline
            let drag_kind = response
                .dnd_hover_payload::<Transition>()
                .map(|k| *k)
                .or(self.armed_transition);
            if let Some(kind) = drag_kind {
                if let Some(pos) = ui.input(|i| i.pointer.latest_pos()) {
                    if rect.contains(pos) {
                        if let Some(idx) =
                            self.project.nearest_transition_target(t_of(pos.x))
                        {
                            let jx = x_of(self.project.clip_start(idx));
                            let (v1_y, v1_h) = (origin.y + lanes[4].1, lanes[4].2);
                            painter.line_segment(
                                [
                                    egui::pos2(jx, origin.y + 24.0),
                                    egui::pos2(jx, v1_y + v1_h),
                                ],
                                egui::Stroke::new(3.0_f32, accent_light()),
                            );
                            let label = kind.label();
                            let w = (label.chars().count() as f32 * 6.8 + 16.0)
                                .clamp(52.0, 150.0);
                            let grect = egui::Rect::from_center_size(
                                egui::pos2(jx, v1_y + 11.0),
                                egui::vec2(w, 18.0),
                            );
                            painter.rect_filled(grect, 0.0, accent());
                            painter.rect_stroke(
                                grect,
                                0.0,
                                egui::Stroke::new(2.0_f32, egui::Color32::WHITE),
                                egui::StrokeKind::Inside,
                            );
                            painter.with_clip_rect(grect).text(
                                grect.center(),
                                egui::Align2::CENTER_CENTER,
                                label,
                                egui::FontId::proportional(11.0),
                                on_accent(),
                            );
                        }
                    }
                }
            }

            // arrastando efeito da lista: destaca o clipe alvo
            if response.dnd_hover_payload::<EffectKind>().is_some() {
                if let Some(pos) = ui.input(|i| i.pointer.latest_pos()) {
                    if let Some(i) = clip_rects.iter().position(|r| r.contains(pos)) {
                        painter.rect_stroke(
                            clip_rects[i],
                            0.0,
                            egui::Stroke::new(3.0_f32, accent_light()),
                            egui::StrokeKind::Inside,
                        );
                    }
                }
            }
            // interação
            let pointer = response.interact_pointer_pos();
            if response.drag_started() {
                if let Some(pos) = pointer {
                    let ctrl = ui.input(|i| i.modifiers.ctrl);
                    if matches!(self.tool, 7 | 8 | 11 | 12) && !ctrl {
                        // slip / desenhar / chop (FL)
                        match self.tool {
                            7 => {
                                let hit = clip_rects.iter().position(|r| r.contains(pos));
                                match hit {
                                    Some(i) => {
                                        self.snapshot();
                                        self.selected = Some(i);
                                        let c = &self.project.clips[i];
                                        self.drag = Some(DragKind::Slip(i, pos.x, c.in_sec, c.out_sec));
                                    }
                                    None => self.drag = Some(DragKind::Playhead),
                                }
                            }
                            8 | 12 => {
                                self.last_paint = None;
                                let track = track_at_y(pos.y - origin.y);
                                self.paint_at(t_of(pos.x), track);
                                self.drag = Some(DragKind::Paint);
                            }
                            _ => {
                                if let Some(i) = clip_rects.iter().position(|r| r.contains(pos)) {
                                    self.chop_clip(i);
                                } else if self.beat_markers.is_empty() {
                                    self.status = "sem batidas detectadas — detecta na aba Áudio primeiro".into();
                                }
                                self.drag = Some(DragKind::Chop);
                            }
                        }
                    } else if self.tool == 1 && !ctrl {
                        // lâmina: corta já e segue cortando no arrasto;
                        // um snapshot pro arrasto inteiro
                        self.snapshot();
                        let (cut_t, _) = snap_blade_time_on(
                            &self.project,
                            self.playhead,
                            &self.beat_markers,
                            t_of(pos.x),
                            zoom,
                            snap_eff,
                            self.grid_snap(),
                        );
                        let cut_pos = egui::pos2(x_of(cut_t), pos.y);
                        let cut = blade_hit(
                            &self.project,
                            &clip_rects,
                            a1_rect,
                            cut_pos,
                            cut_t,
                        )
                        .map(|i| self.blade_cut(i, cut_t))
                        .unwrap_or(false);
                        self.drag = Some(DragKind::Blade(cut));
                    } else {
                    // borda inferior da faixa (na coluna do cabeçalho):
                    // arrastar muda a grossura da trilha
                    let resize_lane = if !ctrl && pos.x < origin.x + pad {
                        lanes.iter().position(|(_, y, h)| {
                            (pos.y - (origin.y + y + h)).abs() <= 5.0
                        })
                    } else {
                        None
                    };
                    let mut kind = if ctrl {
                        // Ctrl+arrastar: selecionar vários clipes
                        DragKind::RubberBand(pos)
                    } else if let Some(n) = resize_lane {
                        DragKind::TrackResize(n, pos.y, self.track_heights[n])
                    } else {
                        DragKind::Playhead
                    };
                    // marcador de transição: arrastar dali só move
                    // o playhead, não corta nem move o clipe
                    let on_marker = !ctrl
                        && join_marker_rects.iter().any(|(_, r)| r.contains(pos));
                    for (i, crect) in clip_rects.iter().enumerate() {
                        if on_marker || !matches!(kind, DragKind::Playhead) {
                            break;
                        }
                        if crect.contains(pos) {
                            self.selected = Some(i);
                            kind = if pos.x - crect.min.x < 14.0 {
                                DragKind::TrimL(
                                    i,
                                    pos.x,
                                    self.project.clips[i].in_sec,
                                    self.project.overlap_of(i),
                                    self.project.clip_start(i),
                                )
                            } else if crect.max.x - pos.x < 14.0 {
                                let next_ov = self
                                    .project
                                    .clips
                                    .iter()
                                    .enumerate()
                                    .skip(i + 1)
                                    .find(|(_, c)| c.track == 0)
                                    .map(|(n, _)| self.project.overlap_of(n))
                                    .unwrap_or(0.0);
                                DragKind::TrimR(i, pos.x, self.project.clips[i].out_sec, next_ov, self.project.clip_start(i) + self.project.clips[i].duration())
                            } else {
                                DragKind::Move(i, pos.x, self.project.overlap_of(i))
                            };
                            break;
                        }
                    }
                    if matches!(kind, DragKind::Move(..) | DragKind::TrimL(..) | DragKind::TrimR(..)) {
                        self.snapshot();
                    }
                    self.drag = Some(kind);
                    if kind == DragKind::Playhead {
                        self.playhead = t_of(pos.x).clamp(0.0, total);
                        self.pending_seek = Some(self.playhead);
                    }
                    }
                }
            }
            if response.dragged() {
                if let (Some(pos), Some(kind)) = (pointer, self.drag) {
                    match kind {
                        DragKind::Playhead => {
                            self.playhead = t_of(pos.x).clamp(0.0, total);
                            self.pending_seek = Some(self.playhead);
                        }
                        DragKind::Blade(cut_any) => {
                            let (cut_t, _) = snap_blade_time_on(
                                &self.project,
                                self.playhead,
                                &self.beat_markers,
                                t_of(pos.x),
                                zoom,
                                snap_eff,
                                self.grid_snap(),
                            );
                            let cut_pos = egui::pos2(x_of(cut_t), pos.y);
                            let cut = blade_hit(
                                &self.project,
                                &clip_rects,
                                a1_rect,
                                cut_pos,
                                cut_t,
                            )
                            .map(|i| self.blade_cut(i, cut_t))
                            .unwrap_or(false);
                            if cut && !cut_any {
                                self.drag = Some(DragKind::Blade(true));
                            }
                        }
                        DragKind::Slip(i, origin_x, orig_in, orig_out) => {
                            let d = (pos.x - origin_x) / zoom;
                            let clip = &mut self.project.clips[i];
                            let len = orig_out - orig_in;
                            let max_in = (clip.source_duration - len).max(0.0);
                            let new_in = (orig_in - d as f64 * clip.speed).clamp(0.0, max_in);
                            clip.in_sec = new_in;
                            clip.out_sec = new_in + len;
                            clip.loop_phase = 0.0;
                        }
                        DragKind::Paint => {
                            if self.tool == 12 {
                                let track = track_at_y(pos.y - origin.y);
                                self.paint_at(t_of(pos.x), track);
                            }
                        }
                        DragKind::Chop => {}
                        DragKind::TrimL(i, origin_x, orig_in, orig_ov, orig_start) => {
                            // posição absoluta desde o início do arrasto
                            // + ímã. Na V1, arrastar a borda esquerda
                            // pra dentro do clipe anterior cria/aumenta
                            // o overlap (crossfade em X estilo FL);
                            // arrastar de volta diminui até o corte seco
                            let d = (pos.x - origin_x) / zoom;
                            let speed = self.project.clips[i].speed;
                            let mut d_sec = d as f64;
                            let edge_t = orig_start + d_sec;
                            let mut snapped = None;
                            if snap_eff {
                                let mut targets = vec![self.playhead, 0.0];
                                if self.grid_on { targets.push(snap_to_grid(edge_t, self.grid_bpm, self.grid_div)); }
                                for (j, c) in self.project.clips.iter().enumerate() {
                                    if j != i {
                                        let st = self.project.clip_start(j);
                                        targets.push(st);
                                        targets.push(st + c.duration());
                                    }
                                }
                                for t in targets {
                                    if (edge_t - t).abs() * zoom as f64 <= 9.0 {
                                        d_sec = t - orig_start;
                                        snapped = Some(x_of(t));
                                        break;
                                    }
                                }
                            }
                            self.snap_guide = snapped;
                            let is_base = self.project.clips[i].track == 0;
                            {
                                let clip = &mut self.project.clips[i];
                                let max_in = (clip.out_sec - 0.2)
                                    .min(clip.source_duration - 0.2)
                                    .max(0.0);
                                let clamped = (orig_in + d_sec * speed).clamp(0.0, max_in);
                                if (clamped - clip.in_sec).abs() > 0.0001 {
                                    clip.loop_phase = 0.0;
                                }
                                clip.in_sec = clamped;
                            }
                            if is_base {
                                let eff = self.project.set_overlap_prev(i, overlap_allowed(self.overlap_mode, orig_ov, orig_ov - d_sec));
                                if eff > 0.001 {
                                    self.status = format!(
                                        "overlap de {eff:.2}s — crossfade em X com o anterior"
                                    );
                                }
                            }
                        }
                        DragKind::TrimR(i, origin_x, orig_out, orig_next_ov, orig_end) => {
                            // Na V1, esticar a borda direita pra dentro
                            // do próximo clipe cria/aumenta o overlap
                            // dele (crossfade em X estilo FL)
                            let d = (pos.x - origin_x) / zoom;
                            let speed = self.project.clips[i].speed;
                            let mut d_sec = d as f64;
                            let edge_t = orig_end + d_sec;
                            let mut snapped = None;
                            if snap_eff {
                                let mut targets = vec![self.playhead];
                                if self.grid_on { targets.push(snap_to_grid(edge_t, self.grid_bpm, self.grid_div)); }
                                for (j, c) in self.project.clips.iter().enumerate() {
                                    if j != i {
                                        let st = self.project.clip_start(j);
                                        targets.push(st);
                                        targets.push(st + c.duration());
                                    }
                                }
                                for t in targets {
                                    if (edge_t - t).abs() * zoom as f64 <= 9.0 {
                                        d_sec = t - orig_end;
                                        snapped = Some(x_of(t));
                                        break;
                                    }
                                }
                            }
                            self.snap_guide = snapped;
                            let is_base = self.project.clips[i].track == 0;
                            {
                                let clip = &mut self.project.clips[i];
                                // esticar além da fonte: o trecho repete (loop)
                                let max_out = clip.max_out_sec();
                                clip.out_sec =
                                    (orig_out + d_sec * speed).clamp(clip.in_sec + 0.2, max_out);
                            }
                            if is_base {
                                if let Some(next) = self
                                    .project
                                    .clips
                                    .iter()
                                    .enumerate()
                                    .skip(i + 1)
                                    .find(|(_, c)| c.track == 0)
                                    .map(|(n, _)| n)
                                {
                                    let eff = self
                                        .project
                                        .set_overlap_prev(next, overlap_allowed(self.overlap_mode, orig_next_ov, orig_next_ov + d_sec));
                                    if eff > 0.001 {
                                        self.status = format!(
                                            "overlap de {eff:.2}s — crossfade em X com o próximo"
                                        );
                                    }
                                }
                            }
                        }
                        DragKind::RubberBand(from) => {
                            let sel_rect = egui::Rect::from_two_pos(from, pos);
                            let hits: Vec<usize> = clip_rects
                                .iter()
                                .enumerate()
                                .filter(|(_, r)| r.intersects(sel_rect))
                                .map(|(i, _)| i)
                                .collect();
                            self.selected = hits.first().copied();
                            self.extra_selected = hits.iter().skip(1).copied().collect();
                        }
                        DragKind::TrackResize(n, origin_y, orig_h) => {
                            self.track_heights[n] =
                                (orig_h + (pos.y - origin_y)).clamp(16.0, 160.0);
                        }
                        DragKind::Move(i, origin_x, orig_ov) => {
                            // arrastar pra cima/baixo troca de trilha
                            let target_track = track_at_y(pos.y - origin.y);
                            if self.project.clips[i].track != target_track {
                                let start = self.project.clip_start(i);
                                let clip = &mut self.project.clips[i];
                                if target_track > 0 && clip.track == 0 {
                                    clip.start_time = start;
                                    clip.overlap_prev = 0.0;
                                }
                                clip.track = target_track;
                                self.status =
                                    format!("clipe na trilha {}", track_name(target_track));
                            }
                            if self.project.clips[i].track > 0 {
                                // sobreposto: arrastar na horizontal move o início.
                                // Encaixar: encosta nos vizinhos da mesma
                                // trilha sem sobrepor; Overlapar: livre
                                let d = response.drag_delta().x / zoom;
                                let track = self.project.clips[i].track;
                                let dur = self.project.clips[i].duration();
                                let mut start =
                                    (self.project.clips[i].start_time + d as f64).max(0.0);
                                if !self.overlap_mode {
                                    for (j, c) in self.project.clips.iter().enumerate() {
                                        if j == i || c.track != track {
                                            continue;
                                        }
                                        let (cs, ce) = (c.start_time, c.start_time + c.duration());
                                        if start < ce && start + dur > cs {
                                            // encosta no lado mais perto
                                            let left = (cs - dur).max(0.0);
                                            start = if (start - left).abs() <= (start - ce).abs() {
                                                left
                                            } else {
                                                ce
                                            };
                                        }
                                    }
                                }
                                if self.grid_on && snap_eff {
                                    let g = snap_to_grid(start, self.grid_bpm, self.grid_div);
                                    if (g - start).abs() * zoom as f64 <= 9.0 {
                                        start = g.max(0.0);
                                        self.snap_guide = Some(x_of(start));
                                    }
                                }
                                self.project.clips[i].start_time = start;
                            } else {
                                // base: arrastar sobre o anterior cria
                                // overlap/crossfade em X (FL); passar do
                                // centro do vizinho troca de lugar
                                let centers: Vec<f32> =
                                    clip_rects.iter().map(|r| r.center().x).collect();
                                if i + 1 < centers.len()
                                    && self.project.clips[i + 1].track == 0
                                    && pos.x > centers[i + 1]
                                {
                                    self.project.clips.swap(i, i + 1);
                                    self.project.set_overlap_prev(i, 0.0);
                                    self.project.set_overlap_prev(i + 1, 0.0);
                                    self.selected = Some(i + 1);
                                    self.drag =
                                        Some(DragKind::Move(i + 1, pos.x, 0.0));
                                } else if i > 0
                                    && self.project.clips[i - 1].track == 0
                                    && pos.x < centers[i - 1]
                                {
                                    self.project.clips.swap(i, i - 1);
                                    self.project.set_overlap_prev(i, 0.0);
                                    self.project.set_overlap_prev(i - 1, 0.0);
                                    self.selected = Some(i - 1);
                                    self.drag =
                                        Some(DragKind::Move(i - 1, pos.x, 0.0));
                                } else {
                                    let d_sec = (pos.x - origin_x) as f64 / zoom as f64;
                                    let eff = self.project.set_overlap_prev(
                                        i,
                                        overlap_allowed(self.overlap_mode, orig_ov, orig_ov - d_sec),
                                    );
                                    if eff > 0.001 {
                                        self.status = format!(
                                            "overlap de {eff:.2}s — crossfade em X com o anterior"
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let (Some(DragKind::RubberBand(from)), Some(pos)) = (self.drag, pointer) {
                let sel_rect = egui::Rect::from_two_pos(from, pos);
                painter.rect_filled(sel_rect, 0.0, accent().gamma_multiply(0.18));
                painter.rect_stroke(
                    sel_rect,
                    0.0,
                    egui::Stroke::new(1.5_f32, accent()),
                    egui::StrokeKind::Inside,
                );
            }
            if response.drag_stopped() {
                self.snap_guide = None;
                let was = self.drag.take();
                match was {
                    Some(DragKind::Playhead) => {
                        self.pending_seek = None;
                        self.seek(self.playhead);
                    }
                    Some(DragKind::RubberBand(_)) => {
                        let n = self.extra_selected.len()
                            + usize::from(self.selected.is_some());
                        self.status = format!("{n} clipe(s) selecionados — Ctrl+G agrupa");
                    }
                    Some(DragKind::TrackResize(..)) => {}
                    Some(DragKind::Blade(cut_any)) => {
                        if cut_any {
                            self.seek(self.playhead.min(self.project.total_duration()));
                        } else {
                            self.undo.pop();
                        }
                    }
                    Some(_) => {
                        self.seek(self.playhead.min(self.project.total_duration()));
                    }
                    None => {}
                }
            }
            if response.clicked() {
                if let Some(pos) = pointer {
                    if matches!(self.tool, 6 | 8 | 9 | 10 | 11 | 12 | 13) {
                        match self.tool {
                            6 => {
                                if let Some(i) = clip_rects.iter().position(|r| r.contains(pos)) {
                                    self.selected = Some(i);
                                    self.project.clips[i].muted = !self.project.clips[i].muted;
                                    self.status = if self.project.clips[i].muted { "clipe mutado".into() } else { "clipe desmutado".into() };
                                    if self.playing { self.start_audio(); }
                                }
                            }
                            9 => {
                                if let Some(i) = clip_rects.iter().position(|r| r.contains(pos)) {
                                    self.selected = Some(i);
                                    self.delete_selected();
                                }
                            }
                            8 | 12 => {
                                // desenhar/pintar: clique simples
                                // também coloca a cópia
                                self.last_paint = None;
                                let track = track_at_y(pos.y - origin.y);
                                self.paint_at(t_of(pos.x), track);
                            }
                            11 => {
                                if let Some(i) = clip_rects.iter().position(|r| r.contains(pos)) {
                                    self.chop_clip(i);
                                } else if self.beat_markers.is_empty() {
                                    self.status = "sem batidas detectadas — detecta na aba Áudio primeiro".into();
                                }
                            }
                            13 => {
                                // playback (Y): toca a partir do clique
                                let t = t_of(pos.x).clamp(0.0, total);
                                self.play_start = t;
                                self.seek(t);
                                if !self.playing {
                                    self.toggle_play();
                                }
                            }
                            _ => {
                                let alt = ui.input(|i| i.modifiers.alt);
                                let (zoom, offset_x) = tl_zoom_at_cursor(
                                    self.zoom,
                                    if alt { 0.6 } else { 1.6 },
                                    self.tl_offset.x,
                                    pos.x - viewport.min.x,
                                    pad,
                                );
                                self.zoom = zoom;
                                self.tl_offset.x = offset_x;
                            }
                        }
                    } else if let Some(kind) = self.armed_transition.take() {
                        // transição armada: aplica no início ou na
                        // junção mais próxima do clique
                        match self.project.nearest_transition_target(t_of(pos.x)) {
                            Some(idx) => {
                                self.apply_join_transition(idx, kind);
                            }
                            None => {
                                self.status =
                                    "sem clipe na V1 pra aplicar a transição".into();
                            }
                        }
                    } else if self.tool == 1 {
                        self.snapshot();
                        let (cut_t, _) = snap_blade_time_on(
                            &self.project,
                            self.playhead,
                            &self.beat_markers,
                            t_of(pos.x),
                            zoom,
                            snap_eff,
                            self.grid_snap(),
                        );
                        let cut_pos = egui::pos2(x_of(cut_t), pos.y);
                        let cut = blade_hit(
                            &self.project,
                            &clip_rects,
                            a1_rect,
                            cut_pos,
                            cut_t,
                        )
                        .map(|i| self.blade_cut(i, cut_t))
                        .unwrap_or(false);
                        if cut {
                            self.seek(self.playhead.min(self.project.total_duration()));
                        } else {
                            self.undo.pop();
                        }
                    } else {
                    // marcador de transição: seleciona o clipe que
                    // entra, abre o painel TRANSIÇÕES e mostra o
                    // meio da transição na prévia
                    let marker_hit = join_marker_rects
                        .iter()
                        .find(|(_, r)| r.contains(pos))
                        .map(|(i, _)| *i);
                    // botão M do clipe: muta/desmuta sem buscar
                    let mute_hit = mute_rects
                        .iter()
                        .position(|r| r.map_or(false, |r| r.contains(pos)));
                    if let Some(i) = marker_hit {
                        self.selected = Some(i);
                        self.extra_selected.clear();
                        self.left_mode = 4;
                        let c = &self.project.clips[i];
                        let (kind, dur) = if c.join_transition != Transition::None {
                            (c.join_transition, c.join_transition_dur)
                        } else {
                            (c.transition, c.transition_dur)
                        };
                        self.join_dur = dur;
                        let start = self.project.clip_start(i);
                        self.seek(start + self.join_dur * 0.5);
                        self.status = format!(
                            "transição {} de {:.1}s — ajusta a duração no painel TRANSIÇÕES; botão direito no marcador tira",
                            kind.label(),
                            self.join_dur
                        );
                    } else if let Some(i) = mute_hit {
                        self.selected = Some(i);
                        self.project.clips[i].muted = !self.project.clips[i].muted;
                        self.status = if self.project.clips[i].muted {
                            "clipe mutado".into()
                        } else {
                            "clipe desmutado".into()
                        };
                        if self.playing {
                            self.start_audio();
                        }
                    } else if ui.input(|i| i.modifiers.ctrl) {
                        // Ctrl+clique: marca/desmarca pra seleção múltipla
                        for (i, crect) in clip_rects.iter().enumerate() {
                            if crect.contains(pos) {
                                if self.selected == Some(i) {
                                    if let Some(first) = self.extra_selected.first().copied() {
                                        self.selected = Some(first);
                                        self.extra_selected.remove(0);
                                        self.extra_selected.push(i);
                                    }
                                } else if let Some(p) =
                                    self.extra_selected.iter().position(|&x| x == i)
                                {
                                    self.extra_selected.remove(p);
                                } else if self.selected.is_none() {
                                    self.selected = Some(i);
                                } else {
                                    self.extra_selected.push(i);
                                }
                                break;
                            }
                        }
                    } else {
                    let mut on_clip = None;
                    for (i, crect) in clip_rects.iter().enumerate() {
                        if crect.contains(pos) {
                            on_clip = Some(i);
                            break;
                        }
                    }
                    match on_clip {
                        Some(i) => {
                            self.selected = Some(i);
                            self.extra_selected.clear();
                            self.seek(t_of(pos.x).clamp(0.0, total));
                        }
                        None => self.seek(t_of(pos.x).clamp(0.0, total)),
                    }
                    }
                }
            }
                    }
            // Botão direito estilo FL: Shift+arrastar = pan;
            // Ctrl+arrastar ou arrastar na régua = zoom por
            // seleção; Shift+clique corta; Ctrl+clique em área
            // vazia = zoom total/voltar; Ctrl+Shift+clique no
            // clipe = zoom no clipe. Sem modificador: menu.
            let mut suppress_context = false;
            if response.drag_started_by(egui::PointerButton::Secondary) {
                if let Some(pos) = pointer {
                    let mods = ui.input(|i| i.modifiers);
                    if mods.shift && !mods.ctrl {
                        self.tl_pan = Some((pos, self.tl_offset));
                    } else if mods.ctrl || pos.y < origin.y + 24.0 {
                        self.tl_zoom_sel = Some((pos, pos));
                    }
                }
            }
            if response.dragged_by(egui::PointerButton::Secondary) {
                if let Some(pos) = pointer {
                    if let Some((start_pos, start_offset)) = self.tl_pan {
                        self.tl_offset =
                            tl_pan_offset(start_offset, start_pos, pos);
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                        ui.ctx().request_repaint();
                    }
                    if let Some((start, _)) = self.tl_zoom_sel {
                        self.tl_zoom_sel = Some((start, pos));
                    }
                }
            }
            if response.drag_stopped_by(egui::PointerButton::Secondary) {
                if let Some((start, end)) = self.tl_zoom_sel.take() {
                    if (end.x - start.x).abs() > 12.0 {
                        let (zoom, offset_x) = tl_zoom_selection(
                            viewport.width(),
                            pad,
                            t_of(start.x.min(end.x)),
                            t_of(start.x.max(end.x)),
                        );
                        self.zoom = zoom;
                        self.tl_offset.x = offset_x;
                        self.status = "zoom na seleção arrastada".into();
                    }
                    suppress_context = true;
                }
                if self.tl_pan.take().is_some() {
                    suppress_context = true;
                }
            }
            if let Some((start, end)) = self.tl_zoom_sel {
                let sel = egui::Rect::from_min_max(
                    egui::pos2(start.x.min(end.x), origin.y),
                    egui::pos2(start.x.max(end.x), origin.y + height),
                );
                painter.rect_filled(sel, 0.0, accent().gamma_multiply(0.18));
                painter.rect_stroke(
                    sel,
                    0.0,
                    egui::Stroke::new(1.5_f32, accent()),
                    egui::StrokeKind::Inside,
                );
            }
            if response.secondary_clicked() {
                let mods = ui.input(|i| i.modifiers);
                if let Some(pos) = pointer {
                    let clip_hit =
                        clip_rects.iter().position(|r| r.contains(pos));
                    if mods.ctrl && mods.shift {
                        if let Some(i) = clip_hit {
                            let start = self.project.clip_start(i);
                            let dur = self.project.clips[i].duration();
                            self.selected = Some(i);
                            self.tl_zoom_range(start, start + dur);
                            self.status = "zoom no clipe".into();
                            suppress_context = true;
                        }
                    } else if mods.shift {
                        let (cut_t, _) = snap_blade_time_on(
                            &self.project,
                            self.playhead,
                            &self.beat_markers,
                            t_of(pos.x),
                            zoom,
                            snap_eff,
                            self.grid_snap(),
                        );
                        self.cut_at_time(
                            cut_t,
                            Some(track_at_y(pos.y - origin.y)),
                        );
                        suppress_context = true;
                    } else if mods.ctrl && clip_hit.is_none() {
                        if let Some((zoom, offset)) = self.tl_zoom_back.take() {
                            self.zoom = zoom;
                            self.tl_offset = offset;
                            self.status = "zoom de volta onde estava".into();
                        } else {
                            self.tl_zoom_back =
                                Some((self.zoom, self.tl_offset));
                            self.tl_fit_all();
                            self.status = "zoom total".into();
                        }
                        suppress_context = true;
                    }
                }
            }
            // botão direito no clipe: menu de contexto.
            // O clipe é fixado no clique direito — antes ele era
            // recalculado pela posição do mouse a cada frame, então
            // ao mover o mouse pras opções (fora do clipe) o menu
            // esvaziava/sumia e não dava pra clicar em nada.
            if response.secondary_clicked() && !suppress_context {
                // botão direito no marcador de transição abre o
                // menu da transição (duração/tirar) pro clipe que entra
                let marker_hit = pointer.and_then(|pos| {
                    join_marker_rects
                        .iter()
                        .find(|(_, r)| r.contains(pos))
                        .map(|(i, _)| *i)
                });
                self.context_join = marker_hit.is_some();
                self.context_clip = marker_hit.or_else(|| {
                    pointer.and_then(|pos| {
                        clip_rects.iter().position(|r| r.contains(pos))
                    })
                });
                self.context_pos = pointer.map(|pos| {
                    (t_of(pos.x).max(0.0), track_at_y(pos.y - origin.y))
                });
                if let Some(i) = self.context_clip {
                    self.selected = Some(i);
                }
            }
            let mut context_action: Option<&str> = None;
            let mut context_idx: Option<usize> = None;
            let mut timeline_action: Option<&str> = None;
            response.context_menu(|ui| {
                if suppress_context {
                    ui.close();
                    return;
                }
                context_idx = self
                    .context_clip
                    .filter(|&i| i < self.project.clips.len());
                if let Some(i) = context_idx {
                    let join_kind = {
                        let c = &self.project.clips[i];
                        if c.join_transition != Transition::None {
                            c.join_transition
                        } else {
                            c.transition
                        }
                    };
                    if self.context_join && join_kind != Transition::None {
                        ui.label(
                            egui::RichText::new(format!(
                                "Transição: {}",
                                join_kind.label()
                            ))
                            .strong(),
                        );
                        ui.horizontal(|ui| {
                            ui.label("Duração");
                            let is_join =
                                self.project.clips[i].join_transition != Transition::None;
                            let dur_ref = if is_join {
                                &mut self.project.clips[i].join_transition_dur
                            } else {
                                &mut self.project.clips[i].transition_dur
                            };
                            let resp = ui.add(
                                egui::Slider::new(dur_ref, 0.1..=3.0).suffix("s"),
                            );
                            if resp.changed() {
                                self.join_dur = *dur_ref;
                                self.last_sig.clear();
                            }
                        });
                        if ui.button("Trocar no painel TRANSIÇÕES").clicked() {
                            context_action = Some("join_panel");
                            ui.close();
                        }
                        if ui.button("Tirar transição").clicked() {
                            context_action = Some("join_remove");
                            ui.close();
                        }
                        ui.separator();
                    }
                    ui.label(egui::RichText::new(&self.project.clips[i].name).strong());
                    if self.project.clips[i].has_audio
                        && ui.button("Desvincular áudio").clicked()
                    {
                        context_action = Some("unlink");
                        ui.close();
                    }
                    if ui.button("Cortar no playhead").clicked() {
                        context_action = Some("split");
                        ui.close();
                    }
                    if ui.button("Duplicar clipe").clicked() {
                        context_action = Some("dup");
                        ui.close();
                    }
                    if ui
                        .button("Duplicar vinculado")
                        .on_hover_text("cópia do mesmo clipe: qualquer edição vale pra todas")
                        .clicked()
                    {
                        context_action = Some("dup_link");
                        ui.close();
                    }
                    if self.project.clips[i].link_id != 0
                        && ui.button("Desvincular esta cópia").clicked()
                    {
                        context_action = Some("unlink_copy");
                        ui.close();
                    }
                    if ui
                        .button("Cobrir toda a timeline")
                        .on_hover_text("estica este clipe até o fim do último conteúdo da timeline")
                        .clicked()
                    {
                        context_action = Some("cover");
                        ui.close();
                    }
                    if ui.button("Adicionar mídia").clicked() {
                        timeline_action = Some("add_media");
                        ui.close();
                    }
                    self.audio_device_items(ui);
                    if ui.button("Congelar frame").clicked() {
                        context_action = Some("freeze");
                        ui.close();
                    }
                    if self.project.clips[i].has_audio {
                        let label = if self.project.clips[i].muted {
                            "Desmutar clipe"
                        } else {
                            "Mutar clipe"
                        };
                        if ui.button(label).clicked() {
                            context_action = Some("mute");
                            ui.close();
                        }
                    }
                    ui.separator();
                    for (track, label) in [(0u8, "Mover pra V1"), (1, "Mover pra V2"), (2, "Mover pra V3"), (5, "Mover pra V4"), (6, "Mover pra V5"), (3, "Mover pra A2"), (4, "Mover pra A3"), (7, "Mover pra A4"), (8, "Mover pra A5")] {
                        if ui.button(label).clicked() {
                            self.snapshot();
                            let start = self.project.clip_start(i);
                            let clip = &mut self.project.clips[i];
                            if track > 0 && clip.track == 0 {
                                clip.start_time = start;
                            }
                            clip.track = track;
                            ui.close();
                        }
                    }
                    ui.separator();
                    if ui.button("Apagar clipe").clicked() {
                        context_action = Some("del");
                        ui.close();
                    }
                } else {
                    // botão direito em espaço vazio da timeline
                    if ui.button("Adicionar mídia").clicked() {
                        timeline_action = Some("add_media");
                        ui.close();
                    }
                    self.audio_device_items(ui);
                    if ui.button("Colar (Ctrl+V)").clicked() {
                        timeline_action = Some("paste");
                        ui.close();
                    }
                    if ui.button("Mover playhead pra cá").clicked() {
                        timeline_action = Some("playhead_here");
                        ui.close();
                    }
                    if self.selected.map_or(false, |i| i < self.project.clips.len())
                        && ui.button("Cobrir toda a timeline (clipe selecionado)").clicked()
                    {
                        timeline_action = Some("cover_selected");
                        ui.close();
                    }
                    if ui.button("Cortar no playhead").clicked() {
                        timeline_action = Some("split");
                        ui.close();
                    }
                }
            });
            if let (Some(action), Some(i)) = (context_action, context_idx) {
                self.selected = Some(i);
                self.context_clip = None;
                match action {
                    "unlink" => self.unlink_audio(i),
                    "split" => self.split_at_playhead(),
                    "dup" => self.duplicate_selected(false),
                    "dup_link" => self.duplicate_selected(true),
                    "unlink_copy" => {
                        self.snapshot();
                        self.project.clips[i].link_id = 0;
                        self.status = "cópia desvinculada — agora edita sozinha".into();
                    }
                    "cover" => {
                        self.snapshot();
                        if self.project.cover_timeline(i) {
                            self.last_sig.clear();
                            self.status =
                                "clipe esticado cobrindo toda a timeline".into();
                        } else {
                            self.undo.pop();
                            self.status =
                                "esse clipe já cobre até o fim do conteúdo".into();
                        }
                    }
                    "freeze" => self.freeze_frame(),
                    "mute" => {
                        self.project.clips[i].muted = !self.project.clips[i].muted;
                        self.status = if self.project.clips[i].muted {
                            "clipe mutado".into()
                        } else {
                            "clipe desmutado".into()
                        };
                        if self.playing {
                            self.start_audio();
                        }
                    }
                    "del" => self.delete_selected(),
                    "join_panel" => {
                        self.left_mode = 4;
                        let c = &self.project.clips[i];
                        self.join_dur = if c.join_transition != Transition::None {
                            c.join_transition_dur
                        } else {
                            c.transition_dur
                        };
                        self.status =
                            "escolhe outra transição no painel TRANSIÇÕES".into();
                    }
                    "join_remove" => {
                        self.apply_join_transition(i, Transition::None);
                    }
                    _ => {}
                }
            }
            if let Some(action) = timeline_action {
                match action {
                    "add_media" => {
                        let at = self.context_pos.unwrap_or((self.playhead, 0));
                        self.pick_media_at(at);
                    }
                    "paste" => self.paste_from_clipboard(),
                    "playhead_here" => {
                        if let Some((t, _)) = self.context_pos {
                            self.seek(t.min(total));
                        }
                    }
                    "cover_selected" => {
                        if let Some(i) =
                            self.selected.filter(|&i| i < self.project.clips.len())
                        {
                            self.snapshot();
                            if self.project.cover_timeline(i) {
                                self.last_sig.clear();
                                self.status =
                                    "clipe esticado cobrindo toda a timeline".into();
                            } else {
                                self.undo.pop();
                                self.status =
                                    "esse clipe já cobre até o fim do conteúdo".into();
                            }
                        }
                    }
                    "split" => self.split_at_playhead(),
                    _ => {}
                }
            }
            // soltar transição arrastada do painel: aplica no
            // início ou na junção mais próxima, em qualquer
            // altura da timeline. latest_pos porque na soltura o
            // interact_pointer_pos pode vir vazio e a transição
            // "não ficava".
            if let Some(kind) = response.dnd_release_payload::<Transition>() {
                let kind = *kind;
                let pos = ui.input(|i| i.pointer.latest_pos()).or(pointer);
                let target = pos.and_then(|pos| {
                    self.project.nearest_transition_target(t_of(pos.x))
                });
                match target {
                    Some(idx) => {
                        self.armed_transition = None;
                        self.apply_join_transition(idx, kind);
                    }
                    None => {
                        self.status =
                            "sem clipe na V1 pra aplicar a transição".into();
                    }
                }
            }
            // soltar efeito arrastado da lista: aplica naquele clipe
            if let Some(kind) = response.dnd_release_payload::<EffectKind>() {
                let kind = *kind;
                let pos = ui.input(|i| i.pointer.latest_pos()).or(pointer);
                match pos.and_then(|pos| clip_rects.iter().position(|r| r.contains(pos))) {
                    Some(idx) => {
                        self.snapshot();
                        self.project.clips[idx].add_effect(kind);
                        self.selected = Some(idx);
                        self.status = format!(
                            "{} aplicado no clipe {}",
                            kind.name(),
                            self.project.clips[idx].name
                        );
                    }
                    None => {
                        self.status = "solta o efeito em cima de um clipe da timeline".into();
                    }
                }
            }
            // soltar mídia da biblioteca na timeline
            if let Some(payload) = response.dnd_release_payload::<usize>() {
                let src_idx = *payload;
                if let Some(src) = self.project.clips.get(src_idx).cloned() {
                    self.snapshot();
                    let mut clip = src.clone();
                    clip.id = self.next_id;
                    self.next_id += 1;
                    // arrastar da biblioteca nasce independente;
                    // vinculado é só pelo Duplicar vinculado
                    clip.link_id = 0;
                    if let Some(pos) = pointer {
                        clip.track = track_at_y(pos.y - origin.y);
                        if clip.track > 0 {
                            clip.start_time = t_of(pos.x).max(0.0);
                        }
                    }
                    let track = clip.track;
                    self.spawn_thumb(&clip);
                    self.project.clips.push(clip);
                    self.selected = Some(self.project.clips.len() - 1);
                    self.status =
                        format!("mídia adicionada na trilha {}", track_name(track));
                }
            }
            if response.hovered() {
                if let Some(pos) = pointer {
                    let on_lane_edge = pos.x < origin.x + pad
                        && lanes
                            .iter()
                            .any(|(_, y, h)| (pos.y - (origin.y + y + h)).abs() <= 5.0);
                    let on_edge = clip_rects.iter().any(|r| {
                        r.contains(pos) && (pos.x - r.min.x < 14.0 || r.max.x - pos.x < 14.0)
                    });
                    ui.ctx().set_cursor_icon(if on_lane_edge {
                        egui::CursorIcon::ResizeVertical
                    } else if on_edge {
                        egui::CursorIcon::ResizeHorizontal
                    } else {
                        egui::CursorIcon::Grab
                    });
                }
            }
            });
        // barra de rolagem arrastada manda no offset; área visível
        // guardada pra roda/zoom do próximo frame e pro gate do
        // Ctrl+roda (dentro da timeline é zoom dela, não da UI)
        self.tl_offset = scroll_out.state.offset;
        self.tl_viewport = Some(scroll_out.inner_rect);
    }

    /// Começa uma exportação agora (botão EXPORT e Fast Export).
    fn begin_export(&mut self, project: Project, opts: ExportOpts) {
        let (tx, rx) = std::sync::mpsc::channel();
        self.export_cancel = Arc::new(AtomicBool::new(false));
        render::spawn_export(project, opts, tx, self.export_cancel.clone());
        self.export_rx = Some(rx);
        self.exporting = true;
        self.export_started = Some(Instant::now());
        self.export_progress = (0, 0);
        self.playing = false;
        self.stop_all_audio();
    }

    /// Fast Export de um clique: preset pronto (formato,
    /// resolução, qualidade), só escolhe onde salvar.
    fn fast_export(&mut self, kind: &str) {
        let Some((label, format, resolution, quality, fps, suffix)) =
            fast_export_preset(kind)
        else {
            return;
        };
        let Some(mut path) = rfd::FileDialog::new()
            .add_filter("MP4", &["mp4"])
            .set_file_name(format!("cybergrunge-video-{suffix}.mp4"))
            .save_file()
        else {
            return;
        };
        path.set_extension("mp4");
        let mut project = self.project.clone();
        if let Some(f) = format {
            project.format = f;
        }
        self.status = format!("Fast Export {label}...");
        self.begin_export(
            project,
            ExportOpts {
                output: path,
                format: ExportFormat::Mp4,
                resolution,
                fps,
                crf: export_crf(quality),
                quality,
            },
        );
    }

    fn export_window(&mut self, ctx: &egui::Context) {
        let t = window_anim(ctx, "export", self.export_open);
        if !self.export_open {
            return;
        }
        let mut open = true;
        egui::Window::new("EXPORT VIDEO")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, (1.0 - t) * 14.0))
            .show(ctx, |ui| {
                ui.set_opacity(t.clamp(0.0, 1.0));
                let profiled =
                    matches!(self.export_format, ExportFormat::Mp4 | ExportFormat::WebM);
                let (w, h) = if profiled {
                    render::export_dimensions(
                        &self.project,
                        self.export_resolution,
                        self.export_quality,
                    )
                } else {
                    self.project.canvas_resolution_size(self.export_resolution)
                };
                ui.set_min_width(430.0);
                ui.label(format!(
                    "{} · {}x{} · {} clipe(s) · {}",
                    self.project.canvas_label(),
                    w,
                    h,
                    self.project.clips.len(),
                    fmt_time(self.project.total_duration())
                ));
                section(ui, "FORMATO");
                ui.horizontal_wrapped(|ui| {
                    for f in [ExportFormat::Mp4, ExportFormat::WebM, ExportFormat::Gif, ExportFormat::Mp3] {
                        ui.selectable_value(&mut self.export_format, f, f.label());
                    }
                });
                section(ui, "RESOLUÇÃO");
                if self.project.format == CanvasFormat::Custom {
                    // personalizado manda no tamanho
                    ui.label(self.project.canvas_label());
                } else {
                    ui.horizontal_wrapped(|ui| {
                        for (i, name) in render::RESOLUTION_NAMES.iter().enumerate() {
                            if ui
                                .selectable_label(self.export_resolution == i, *name)
                                .clicked()
                            {
                                self.export_resolution = i;
                                set_export_resolution(i);
                            }
                        }
                    });
                }
                section(ui, "QUALIDADE");
                ui.horizontal_wrapped(|ui| {
                    for (name, i, _) in EXPORT_QUALITY_OPTIONS {
                        if ui.selectable_label(self.export_quality == i, name).clicked() {
                            self.export_quality = i;
                            set_export_quality(i);
                        }
                    }
                });
                ui.label(
                    egui::RichText::new(export_quality_desc(self.export_quality))
                        .small()
                        .color(muted()),
                );
                section(ui, "FRAME RATE");
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.export_fps60, false, "30");
                    ui.selectable_value(&mut self.export_fps60, true, "60");
                });
                section(ui, "FAST EXPORT");
                ui.horizontal_wrapped(|ui| {
                    for (kind, label) in [
                        ("whatsapp", "WhatsApp"),
                        ("x", "X"),
                        ("stories", "Stories"),
                        ("tiktok", "TikTok"),
                    ] {
                        if ui
                            .add_enabled(!self.exporting, egui::Button::new(label))
                            .on_hover_text(match kind {
                                "whatsapp" => "arquivo pequeno pra mandar no zap",
                                "x" => "720p, qualidade média",
                                "stories" => "9:16, 1080x1920, qualidade alta",
                                _ => "9:16, 1080x1920, qualidade média",
                            })
                            .clicked()
                        {
                            self.fast_export(kind);
                        }
                    }
                });
                ui.add_space(6.0);
                if self.exporting {
                    let (done, total) = self.export_progress;
                    let frac = if total > 0 { done as f32 / total as f32 } else { 0.0 };
                    ui.label(
                        egui::RichText::new(format!("RENDERING...  {:.0}%", frac * 100.0))
                            .strong()
                            .color(text()),
                    );
                    ui.add(egui::ProgressBar::new(frac).fill(accent()));
                    let elapsed = self.export_started.map(|t| t.elapsed().as_secs()).unwrap_or(0);
                    let remaining = if frac > 0.02 {
                        ((elapsed as f32 / frac) - elapsed as f32).max(0.0) as u64
                    } else {
                        0
                    };
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Time Elapsed").color(muted()));
                        ui.label(egui::RichText::new(fmt_time(elapsed as f64)).monospace());
                        ui.label(egui::RichText::new("Time Remaining").color(muted()));
                        ui.label(egui::RichText::new(fmt_time(remaining as f64)).monospace());
                    });
                    ui.label(egui::RichText::new(format!("frame {done}/{total}")).small().color(muted()));
                    if ui.button("CANCEL").clicked() {
                        self.export_cancel.store(true, Ordering::Relaxed);
                    }
                    ctx.request_repaint_after(Duration::from_millis(120));
                } else {
                    if let Some(path) = &self.last_export {
                        ui.label(format!("último: {}", path.display()));
                        if ui.button("Abrir pasta").clicked() {
                            open_folder(path);
                        }
                    }
                    if ui
                        .button("Fila: 9:16 + 1:1 + Spotify Canvas")
                        .on_hover_text("roda as três exportações em sequência, na mesma pasta")
                        .clicked()
                    {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("MP4", &["mp4"])
                            .set_file_name("cybergrunge-video.mp4")
                            .save_file()
                        {
                            let crf = export_crf(self.export_quality);
                            for (format, suffix) in [
                                (CanvasFormat::Vertical, "9x16"),
                                (CanvasFormat::Square, "1x1"),
                                (CanvasFormat::SpotifyCanvas, "canvas"),
                            ] {
                                let mut project = self.project.clone();
                                project.format = format;
                                let stem = path
                                    .file_stem()
                                    .map(|s| s.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| "cybergrunge-video".into());
                                let output = path.with_file_name(format!("{stem}-{suffix}.mp4"));
                                self.export_queue.push((
                                    project,
                                    ExportOpts {
                                        output,
                                        format: ExportFormat::Mp4,
                                        resolution: self.export_resolution,
                                        fps: if self.export_fps60 { 60 } else { 30 },
                                        crf,
                                        quality: self.export_quality,
                                    },
                                ));
                            }
                            self.playing = false;
                            self.stop_all_audio();
                            self.start_next_queued_export();
                        }
                    }
                    let btn = egui::Button::new(
                        egui::RichText::new("EXPORT").strong().color(on_accent()),
                    )
                    .fill(accent())
                    .min_size(egui::vec2(ui.available_width(), 36.0));
                    if ui.add(btn).clicked() {
                        let ext = self.export_format.ext();
                        if let Some(mut path) = rfd::FileDialog::new()
                            .add_filter(self.export_format.label(), &[ext])
                            .set_file_name(format!("cybergrunge-video.{ext}"))
                            .save_file()
                        {
                            path.set_extension(ext);
                            let opts = ExportOpts {
                                output: path,
                                format: self.export_format,
                                resolution: self.export_resolution,
                                fps: if self.export_fps60 { 60 } else { 30 },
                                crf: export_crf(self.export_quality),
                                quality: self.export_quality,
                            };
                            let project = self.project.clone();
                            self.begin_export(project, opts);
                        }
                    }
                }
            });
        self.export_open = open;
    }

    fn brat_window(&mut self, ctx: &egui::Context) {
        if !self.brat_open {
            return;
        }
        let editing = self.brat_edit;
        let mut open = true;
        let mut action: Option<bool> = None; // Some(true)=gerar/aplicar
        egui::Window::new(if editing.is_some() {
            "BRAT — editar clipe"
        } else {
            "BRAT — palavra por palavra"
        })
        .open(&mut open)
        .resizable(false)
        .collapsible(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.set_min_width(440.0);
            ui.label("Verde brat, minúsculo e borradinho — as palavras surgem no ritmo da curva e o texto vai descendo.");
            ui.add_space(6.0);
            ui.label(egui::RichText::new("Texto").strong());
            ui.add(
                egui::TextEdit::multiline(&mut self.gen_brat_text)
                    .hint_text("texto do brat, palavra por palavra...")
                    .desired_rows(2)
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Modo");
                egui::ComboBox::from_id_salt("brat-window-mode")
                    .selected_text(self.gen_brat_mode.label())
                    .show_ui(ui, |ui| {
                        for m in [BratMode::WordByWord, BratMode::Joining] {
                            ui.selectable_value(&mut self.gen_brat_mode, m, m.label());
                        }
                    });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.gen_brat_dur_auto, "duração automática");
                let words = self.gen_brat_text.split_whitespace().count().max(1);
                let auto = (words as f64 * 0.5).clamp(2.0, 15.0);
                if self.gen_brat_dur_auto {
                    ui.label(egui::RichText::new(format!("{auto:.1}s pelo nº de palavras")).color(muted()));
                } else {
                    ui.add(egui::Slider::new(&mut self.gen_brat_duration, 1.0..=30.0).suffix("s"));
                }
            });
            ui.add_space(6.0);
            ui.label(egui::RichText::new("Velocidade das palavras").strong());
            ui.label(egui::RichText::new("clica pra adicionar ponto, arrasta pra mover, botão direito apaga").small().color(muted()));
            brat_automation_editor(ui, &mut self.gen_brat_curve);
            if !self.gen_brat_curve.is_empty()
                && ui.button("Limpar curva (ritmo reto)").clicked()
            {
                self.gen_brat_curve.clear();
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let btn = egui::Button::new(
                    egui::RichText::new(if editing.is_some() { "Aplicar" } else { "Gerar Brat" })
                        .strong()
                        .color(egui::Color32::BLACK),
                )
                .fill(egui::Color32::from_rgb(138, 206, 0))
                .min_size(egui::vec2(200.0, 36.0));
                if ui.add(btn).clicked() {
                    action = Some(true);
                }
                if ui.button("Cancelar").clicked() {
                    action = Some(false);
                }
            });
        });
        if !open {
            action = Some(false);
        }
        if let Some(go) = action {
            self.brat_open = false;
            if go {
                match editing {
                    Some(i) => self.apply_brat_edit(i),
                    None => self.create_brat_clip(),
                }
            }
            self.brat_edit = None;
        }
    }

    fn cover_window(&mut self, ctx: &egui::Context) {
        if !self.cover_open {
            return;
        }
        let mut open = true;
        egui::Window::new("CAPA 3D — frente e verso girando")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_min_width(380.0);
                ui.label("Escolhe a frente e o verso da capa; o clipe girando cai na timeline.");
                ui.add_space(6.0);
                for (label, slot) in [
                    ("Frente", &mut self.cover_front),
                    ("Verso", &mut self.cover_back),
                    ("Lombada (opcional)", &mut self.cover_spine),
                ] {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(label).strong());
                        let name = slot
                            .as_ref()
                            .and_then(|p| p.file_name())
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| "nenhuma imagem".into());
                        ui.label(egui::RichText::new(name).color(muted()));
                        if ui.button("Escolher...").clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("Imagem", IMAGE_EXTS)
                                .pick_file()
                            {
                                *slot = Some(path);
                            }
                        }
                    });
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Duração");
                    ui.add(egui::Slider::new(&mut self.cover_duration, 2.0..=30.0).suffix("s"));
                });
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.cover_ping_pong, false, "Dar voltas");
                    ui.selectable_value(&mut self.cover_ping_pong, true, "Ir e voltar");
                });
                ui.horizontal(|ui| {
                    ui.label(if self.cover_ping_pong { "Idas e voltas" } else { "Voltas" });
                    ui.add(
                        egui::Slider::new(&mut self.cover_spins, 1.0..=20.0)
                            .step_by(1.0)
                            .fixed_decimals(0),
                    );
                });
                if self.cover_ping_pong {
                    ui.horizontal(|ui| {
                        ui.label("Ângulo da ida");
                        ui.add(egui::Slider::new(&mut self.cover_swing_deg, 10.0..=170.0).suffix("°"));
                    });
                }
                ui.label(
                    egui::RichText::new(if self.cover_ping_pong {
                        "sem dar volta: gira até o ângulo e volta; loop perfeito"
                    } else {
                        "loop perfeito: voltas inteiras, o fim emenda no início"
                    })
                    .small()
                    .color(muted()),
                );
                ui.horizontal(|ui| {
                    ui.label("Tamanho da capa");
                    let mut pct = self.cover_frac * 100.0;
                    if ui.add(egui::Slider::new(&mut pct, 30.0..=95.0).suffix("%")).changed() {
                        self.cover_frac = pct / 100.0;
                    }
                });
                ui.add_space(8.0);
                if self.cover_rx.is_some() {
                    let (done, total) = self.cover_progress;
                    let frac = if total > 0 { done as f32 / total as f32 } else { 0.0 };
                    ui.add(
                        egui::ProgressBar::new(frac)
                            .fill(accent())
                            .text(format!("gerando capa 3D... {done}/{total} frames")),
                    );
                    ctx.request_repaint_after(Duration::from_millis(120));
                } else {
                    let ready = self.cover_front.is_some() && self.cover_back.is_some();
                    let btn = egui::Button::new(
                        egui::RichText::new("Gerar capa girando")
                            .strong()
                            .color(on_accent()),
                    )
                    .fill(accent())
                    .min_size(egui::vec2(ui.available_width(), 36.0));
                    if ui.add_enabled(ready, btn).clicked() {
                        let (tx, rx) = std::sync::mpsc::channel();
                        media::spawn_cover3d(
                            Cover3dOpts {
                                front: self.cover_front.clone().unwrap(),
                                back: self.cover_back.clone().unwrap(),
                                spine: self.cover_spine.clone(),
                                duration: self.cover_duration,
                                spins: self.cover_spins,
                                ping_pong: self.cover_ping_pong,
                                swing_deg: self.cover_swing_deg,
                                cover_frac: self.cover_frac,
                            },
                            tx,
                        );
                        self.cover_rx = Some(rx);
                        self.cover_progress = (0, 0);
                    }
                    if !ready {
                        ui.label(egui::RichText::new("escolhe as duas imagens pra gerar").small().color(muted()));
                    }
                }
            });
        self.cover_open = open;
    }

    fn poll_cover(&mut self) {
        let Some(rx) = &self.cover_rx else { return };
        loop {
            match rx.try_recv() {
                Ok(CoverMsg::Progress(done, total)) => {
                    self.cover_progress = (done, total);
                }
                Ok(CoverMsg::Done(result)) => {
                    self.cover_rx = None;
                    match result {
                        Ok(path) => {
                            self.cover_open = false;
                            self.add_files(vec![path]);
                            self.status = "capa 3D gerada e colocada na timeline ".into();
                        }
                        Err(e) => {
                            self.status = e;
                        }
                    }
                    break;
                }
                Err(_) => break,
            }
        }
    }

fn cd_window(&mut self, ctx: &egui::Context) {
        if !self.cd_open {
            return;
        }
        let mut open = true;
        egui::Window::new("CD 3D — caixa de CD girando inclinada")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_min_width(380.0);
                ui.label("Escolhe a capa do CD; a caixa girando inclinada cai na timeline.");
                ui.add_space(6.0);
                for (label, slot) in [
                    ("Capa (frente)", &mut self.cd_front),
                    ("Verso (opcional)", &mut self.cd_back),
                    ("Lombada (opcional)", &mut self.cd_spine),
                ] {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(label).strong());
                        let name = slot
                            .as_ref()
                            .and_then(|p| p.file_name())
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| "nenhuma imagem".into());
                        ui.label(egui::RichText::new(name).color(muted()));
                        if ui.button("Escolher...").clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("Imagem", IMAGE_EXTS)
                                .pick_file()
                            {
                                *slot = Some(path);
                            }
                        }
                    });
                }
                ui.label(
                    egui::RichText::new("sem verso, atrás vai a bandeja com o disco do CD")
                        .small()
                        .color(muted()),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Duração");
                    ui.add(egui::Slider::new(&mut self.cd_duration, 2.0..=30.0).suffix("s"));
                });
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.cd_ping_pong, false, "Dar voltas");
                    ui.selectable_value(&mut self.cd_ping_pong, true, "Ir e voltar");
                });
                ui.horizontal(|ui| {
                    ui.label(if self.cd_ping_pong { "Idas e voltas" } else { "Voltas" });
                    ui.add(
                        egui::Slider::new(&mut self.cd_spins, 1.0..=20.0)
                            .step_by(1.0)
                            .fixed_decimals(0),
                    );
                });
                if self.cd_ping_pong {
                    ui.horizontal(|ui| {
                        ui.label("Ângulo da ida");
                        ui.add(egui::Slider::new(&mut self.cd_swing_deg, 10.0..=170.0).suffix("°"));
                    });
                }
                ui.label(
                    egui::RichText::new(if self.cd_ping_pong {
                        "sem dar volta: gira até o ângulo e volta; loop perfeito"
                    } else {
                        "loop perfeito: voltas inteiras, o fim emenda no início"
                    })
                    .small()
                    .color(muted()),
                );
                ui.horizontal(|ui| {
                    ui.label("Tamanho da caixa");
                    let mut pct = self.cd_frac * 100.0;
                    if ui.add(egui::Slider::new(&mut pct, 30.0..=95.0).suffix("%")).changed() {
                        self.cd_frac = pct / 100.0;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Inclinação vertical");
                    ui.add(egui::Slider::new(&mut self.cd_tilt_v, -45.0..=45.0).suffix("°"));
                });
                ui.horizontal(|ui| {
                    ui.label("Inclinação horizontal");
                    ui.add(egui::Slider::new(&mut self.cd_tilt_h, -45.0..=45.0).suffix("°"));
                });
                ui.label(
                    egui::RichText::new("vertical tomba pra trás, horizontal tomba de lado; 0°/0° gira reto")
                        .small()
                        .color(muted()),
                );
                ui.checkbox(&mut self.cd_transparent, "Sem fundo (transparente, WebM com alpha)");
                if !self.cd_transparent {
                    ui.label(
                        egui::RichText::new("com fundo roxo/magenta e estrelas (opcional)")
                            .small()
                            .color(muted()),
                    );
                }
                ui.add_space(8.0);
                if self.cd_rx.is_some() {
                    let (done, total) = self.cd_progress;
                    let frac = if total > 0 { done as f32 / total as f32 } else { 0.0 };
                    ui.add(
                        egui::ProgressBar::new(frac)
                            .fill(accent())
                            .text(format!("gerando CD 3D... {done}/{total} frames")),
                    );
                    ctx.request_repaint_after(Duration::from_millis(120));
                } else {
                    let ready = self.cd_front.is_some();
                    let btn = egui::Button::new(
                        egui::RichText::new("Gerar CD girando")
                            .strong()
                            .color(on_accent()),
                    )
                    .fill(accent())
                    .min_size(egui::vec2(ui.available_width(), 36.0));
                    if ui.add_enabled(ready, btn).clicked() {
                        let (tx, rx) = std::sync::mpsc::channel();
                        media::spawn_cd3d(
                            Cd3dOpts {
                                front: self.cd_front.clone().unwrap(),
                                back: self.cd_back.clone(),
                                spine: self.cd_spine.clone(),
                                duration: self.cd_duration,
                                spins: self.cd_spins,
                                ping_pong: self.cd_ping_pong,
                                swing_deg: self.cd_swing_deg,
                                cover_frac: self.cd_frac,
                                tilt_v_deg: self.cd_tilt_v,
                                tilt_h_deg: self.cd_tilt_h,
                                transparent_bg: self.cd_transparent,
                            },
                            tx,
                        );
                        self.cd_rx = Some(rx);
                        self.cd_progress = (0, 0);
                    }
                    if !ready {
                        ui.label(egui::RichText::new("escolhe a capa pra gerar").small().color(muted()));
                    }
                }
            });
        self.cd_open = open;
    }

    fn poll_cd(&mut self) {
        let Some(rx) = &self.cd_rx else { return };
        loop {
            match rx.try_recv() {
                Ok(CoverMsg::Progress(done, total)) => {
                    self.cd_progress = (done, total);
                }
                Ok(CoverMsg::Done(result)) => {
                    self.cd_rx = None;
                    match result {
                        Ok(path) => {
                            self.cd_open = false;
                            self.add_files(vec![path]);
                            self.status = "CD 3D gerado e colocado na timeline".into();
                        }
                        Err(e) => {
                            self.status = e;
                        }
                    }
                    break;
                }
                Err(_) => break,
            }
        }
    }

    fn disc_window(&mut self, ctx: &egui::Context) {
        if !self.disc_open {
            return;
        }
        let mut open = true;
        egui::Window::new("DISCO NA CAPA — disco saindo pela direita")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_min_width(380.0);
                ui.label("Escolhe a capa; o disco sai pela direita girando, metade escondida atrás dela.");
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Capa").strong());
                    let name = self
                        .disc_cover
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "nenhuma imagem".into());
                    ui.label(egui::RichText::new(name).color(muted()));
                    if ui.button("Escolher...").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Imagem", IMAGE_EXTS)
                            .pick_file()
                        {
                            self.disc_cover = Some(path);
                        }
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Disco");
                    ui.selectable_value(&mut self.disc_kind, effects::DiscKind::Vinyl, "Vinil");
                    ui.selectable_value(&mut self.disc_kind, effects::DiscKind::Cd, "CD");
                });
                ui.horizontal(|ui| {
                    ui.label("Rótulo");
                    ui.selectable_value(&mut self.disc_label_cover, true, "Imagem da capa");
                    ui.selectable_value(&mut self.disc_label_cover, false, "Cor");
                    if !self.disc_label_cover {
                        ui.color_edit_button_srgb(&mut self.disc_label_color);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Fundo");
                    ui.selectable_value(&mut self.disc_chroma, false, "Sem fundo (transparente)");
                    ui.selectable_value(&mut self.disc_chroma, true, "Chroma verde");
                });
                ui.horizontal(|ui| {
                    ui.label("Duração");
                    ui.add(egui::Slider::new(&mut self.disc_duration, 2.0..=30.0).suffix("s"));
                });
                ui.horizontal(|ui| {
                    ui.label("Voltas");
                    ui.add(
                        egui::Slider::new(&mut self.disc_spins, 1.0..=20.0)
                            .step_by(1.0)
                            .fixed_decimals(0),
                    );
                });
                ui.label(
                    egui::RichText::new("loop perfeito: voltas inteiras, o fim emenda no início")
                        .small()
                        .color(muted()),
                );
                ui.horizontal(|ui| {
                    ui.label("Tamanho da capa");
                    let mut pct = self.disc_frac * 100.0;
                    if ui.add(egui::Slider::new(&mut pct, 35.0..=65.0).suffix("%")).changed() {
                        self.disc_frac = pct / 100.0;
                    }
                });
                ui.add_space(8.0);
                if self.disc_rx.is_some() {
                    let (done, total) = self.disc_progress;
                    let frac = if total > 0 { done as f32 / total as f32 } else { 0.0 };
                    ui.add(
                        egui::ProgressBar::new(frac)
                            .fill(accent())
                            .text(format!("gerando disco... {done}/{total} frames")),
                    );
                    ctx.request_repaint_after(Duration::from_millis(120));
                } else {
                    let ready = self.disc_cover.is_some();
                    let btn = egui::Button::new(
                        egui::RichText::new("Gerar disco na capa")
                            .strong()
                            .color(on_accent()),
                    )
                    .fill(accent())
                    .min_size(egui::vec2(ui.available_width(), 36.0));
                    if ui.add_enabled(ready, btn).clicked() {
                        let (tx, rx) = std::sync::mpsc::channel();
                        media::spawn_disc(
                            DiscOpts {
                                cover: self.disc_cover.clone().unwrap(),
                                duration: self.disc_duration,
                                spins: self.disc_spins,
                                cover_frac: self.disc_frac,
                                kind: self.disc_kind,
                                label_use_cover: self.disc_label_cover,
                                label_color: self.disc_label_color,
                                chroma_green: self.disc_chroma,
                            },
                            tx,
                        );
                        self.disc_rx = Some(rx);
                        self.disc_progress = (0, 0);
                    }
                    if !ready {
                        ui.label(egui::RichText::new("escolhe a capa pra gerar").small().color(muted()));
                    }
                }
            });
        self.disc_open = open;
    }

    fn poll_disc(&mut self) {
        let Some(rx) = &self.disc_rx else { return };
        loop {
            match rx.try_recv() {
                Ok(CoverMsg::Progress(done, total)) => {
                    self.disc_progress = (done, total);
                }
                Ok(CoverMsg::Done(result)) => {
                    self.disc_rx = None;
                    match result {
                        Ok(path) => {
                            self.disc_open = false;
                            self.add_files(vec![path]);
                            self.status = "disco na capa gerado e colocado na timeline".into();
                        }
                        Err(e) => {
                            self.status = e;
                        }
                    }
                    break;
                }
                Err(_) => break,
            }
        }
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        let t = window_anim(ctx, "settings", self.settings_open);
        if !self.settings_open {
            self.settings_backup = None;
            return;
        }
        // foto do estado ao abrir: Cancelar reverte, OK/Aplicar mantém
        if self.settings_backup.is_none() {
            self.settings_backup = Some(SettingsBackup {
                theme: theme(),
                accent_rgb: ACCENT_RGB.load(Ordering::Relaxed),
                zoom: ui_zoom(),
                audio_on: self.audio_on,
                loop_playback: self.loop_playback,
                export_resolution: self.export_resolution,
                export_fps60: self.export_fps60,
                export_quality: self.export_quality,
                export_sound: EXPORT_SOUND.load(Ordering::Relaxed),
                animations: animations_on(),
                anim_window: ANIM_WINDOW.load(Ordering::Relaxed),
                anim_click: ANIM_CLICK.load(Ordering::Relaxed),
                anim_sidebar: ANIM_SIDEBAR.load(Ordering::Relaxed),
                anim_tabs: ANIM_TABS.load(Ordering::Relaxed),
                autosave_auto_open: AUTOSAVE_AUTO_OPEN.load(Ordering::Relaxed),
                notifications: NOTIFICATIONS.load(Ordering::Relaxed),
                mic_device: mic_device(),
                audio_output: media::audio_output(),
                keybinds: keybinds_snapshot(),
            });
        }
        const CATS: [&str; 8] = [
            "Geral",
            "Interface",
            "Temas",
            "Áudio",
            "Animações",
            "Prévia e Exportação",
            "Atalhos",
            "Idioma",
        ];
        let screen = ctx.screen_rect();
        // tamanho fixo que sempre cabe na tela com margem: a janela
        // não cresce além da área útil e o rodapé fica visível
        let size = fit_window_size(screen.size(), egui::vec2(880.0, 620.0));
        let (w, h) = (size.x, size.y);
        let mut open = true;
        let mut action: Option<&str> = None;
        egui::Window::new("Configurações")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .fixed_size([w, h])
            .anchor(egui::Align2::CENTER_CENTER, [0.0, (1.0 - t) * 14.0])
            .show(ctx, |ui| {
                ui.set_opacity(t.clamp(0.0, 1.0));
                // busca filtra as categorias (vibe Illustrator)
                ui.add(
                    egui::TextEdit::singleline(&mut self.settings_search)
                        .hint_text("Preferências de pesquisa")
                        .desired_width(240.0_f32.min(w - 32.0)),
                );
                ui.add_space(8.0);
                // corpo calculado do tamanho fixo: busca em cima e
                // rodapé OK/Cancelar/Aplicar embaixo sempre visíveis,
                // fora da área rolável
                let body_h = (h - 148.0).max(96.0);
                let cat_w = if w < 560.0 { 150.0 } else { 200.0 };
                ui.horizontal_top(|ui| {
                    // lista de categorias à esquerda
                    ui.vertical(|ui| {
                        ui.set_width(cat_w);
                        ui.set_height(body_h);
                        egui::ScrollArea::vertical()
                            .id_salt("settings-cats-scroll")
                            .max_height(body_h)
                            .show(ui, |ui| {
                        let query = self.settings_search.trim().to_lowercase();
                        for (i, name) in CATS.iter().enumerate() {
                            if !query.is_empty()
                                && !name.to_lowercase().contains(&query)
                            {
                                continue;
                            }
                            let selected = self.settings_cat == i;
                            let btn = egui::Button::new(
                                egui::RichText::new(*name).color(
                                    if selected { on_accent() } else { text() },
                                ),
                            )
                            .fill(if selected { accent() } else { panel2() })
                            .min_size(egui::vec2(cat_w - 4.0, 30.0));
                            if ui.add(btn).clicked() {
                                self.settings_cat = i;
                            }
                            ui.add_space(3.0);
                        }
                            });
                    });
                    ui.separator();
                    // painel da categoria, com rolagem própria:
                    // nada fica cortado fora da janela
                    ui.vertical(|ui| {
                        ui.set_width((w - cat_w - 48.0).max(160.0));
                        ui.set_height(body_h);
                        egui::ScrollArea::vertical()
                            .id_salt("settings-scroll")
                            .max_height(body_h)
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(CATS[self.settings_cat])
                                        .size(17.0)
                                        .strong()
                                        .color(text()),
                                );
                                ui.add_space(8.0);
                                match self.settings_cat {
                                    0 => {
                                        ui.label("cybergrunge video — editor de vídeo estilo CapCut/Clipchamp, cheio de distorção.");
                                        ui.add_space(6.0);
                                        ui.label(format!(
                                            "Versão: {} v{}",
                                            RELEASE_NAME,
                                            update::fmt_version(update::APP_VERSION)
                                        ));
                                        ui.label(egui::RichText::new("DARK. RAW. PRECISE.").color(muted()));
                                        ui.add_space(10.0);
                                        ui.horizontal_wrapped(|ui| {
                                            if ui.button("Ver novidades desta versão").clicked() {
                                                self.release_notes_line = false;
                                                self.show_release_notes = true;
                                            }
                                            if ui
                                                .button(format!(
                                                    "Ver novidades da atualização grande ({RELEASE_NAME})"
                                                ))
                                                .clicked()
                                            {
                                                self.release_notes_line = true;
                                                self.show_release_notes = true;
                                            }
                                        });
                                        ui.label(egui::RichText::new("Tema fica só na categoria Temas aqui das Configurações.").small().color(muted()));
                                        section(ui, "AUTOSAVE");
                                        let mut auto_open =
                                            AUTOSAVE_AUTO_OPEN.load(Ordering::Relaxed);
                                        if ui
                                            .checkbox(
                                                &mut auto_open,
                                                "Abrir no Autosave (Recuperado) automaticamente em caso de fechamento abrupto",
                                            )
                                            .changed()
                                        {
                                            AUTOSAVE_AUTO_OPEN
                                                .store(auto_open, Ordering::Relaxed);
                                            save_prefs(ui_zoom());
                                        }
                                        ui.label(egui::RichText::new("ligado: ao abrir com autosave recuperado, entra direto nele, sem perguntar. desligado: janela Restaurar/Descartar, como hoje.").small().color(muted()));
                                        section(ui, "NOTIFICAÇÕES");
                                        let mut notif = notifications_on();
                                        if ui
                                            .checkbox(
                                                &mut notif,
                                                "notificações do Windows (atualização e exportação)",
                                            )
                                            .changed()
                                        {
                                            NOTIFICATIONS.store(notif, Ordering::Relaxed);
                                            save_prefs(ui_zoom());
                                        }
                                        ui.label(egui::RichText::new("toast no canto inferior direito, igual ao Hydra: versão nova disponível, atualização instalada e exportação concluída/falhou. clicar abre o app.").small().color(muted()));
                                        if ui.button("Testar notificação").clicked() {
                                            let (title, body) =
                                                notify::update_available_text(&update::fmt_version(
                                                    update::APP_VERSION,
                                                ));
                                            notify::toast(&title, &body);
                                        }
                                    }
                                    1 => {
                                        section(ui, "COR DE DESTAQUE");
                                        ui.horizontal(|ui| {
                                            for (name, rgb) in [
                                                ("#A855F7", 0xA855F7u32),
                                                ("#FF2EA6", 0xFF2EA6),
                                                ("#22D3EE", 0x22D3EE),
                                                ("#4AFF8C", 0x4AFF8C),
                                                ("#FACC15", 0xFACC15),
                                            ] {
                                                let c = egui::Color32::from_rgb(
                                                    (rgb >> 16) as u8,
                                                    (rgb >> 8) as u8,
                                                    rgb as u8,
                                                );
                                                let btn = egui::Button::new("■")
                                                    .fill(c)
                                                    .min_size(egui::vec2(38.0, 28.0));
                                                if ui.add(btn).on_hover_text(name).clicked() {
                                                    ACCENT_RGB.store(rgb, Ordering::Relaxed);
                                                    style(ctx);
                                                    save_prefs(ui_zoom());
                                                }
                                            }
                                        });
                                        section(ui, "INTERFACE");
                                        ui.horizontal(|ui| {
                                            ui.label("Zoom da interface");
                                            let mut z = ui_zoom();
                                            if ui
                                                .add(
                                                    egui::Slider::new(&mut z, 0.6..=1.8)
                                                        .suffix("x")
                                                        .step_by(0.05),
                                                )
                                                .changed()
                                            {
                                                set_ui_zoom(ctx, z);
                                            }
                                        });
                                        ui.label(egui::RichText::new("atalho: Ctrl + roda fora da timeline (dentro dela é zoom da timeline)").small().color(muted()));
                                        ui.label(egui::RichText::new("animações ficam na categoria Animações.").small().color(muted()));
                                    }
                                    2 => {
                                        // Temas só aqui nas Configurações
                                        // (saíram do menu Misc)
                                        section(ui, "TEMA");
                                        for (i, name) in THEME_NAMES.iter().enumerate() {
                                            let selected = theme() as usize == i;
                                            let btn = egui::Button::new(
                                                egui::RichText::new(if selected {
                                                    format!("● {name}")
                                                } else {
                                                    format!("○ {name}")
                                                })
                                                .color(if selected {
                                                    on_accent()
                                                } else {
                                                    text()
                                                }),
                                            )
                                            .fill(if selected {
                                                accent()
                                            } else {
                                                panel2()
                                            })
                                            .min_size(egui::vec2(280.0, 30.0));
                                            if ui.add(btn).clicked() {
                                                THEME.store(i as u8, Ordering::Relaxed);
                                                ACCENT_RGB.store(
                                                    THEME_ACCENTS[i],
                                                    Ordering::Relaxed,
                                                );
                                                style(ctx);
                                                save_prefs(ui_zoom());
                                            }
                                            ui.add_space(3.0);
                                        }
                                        ui.label(egui::RichText::new("nomes referenciam a era de cada tema: Eyesync, Violetcut, Interlude, Keylight e Cozygrade. Cancelar reverte.").small().color(muted()));
                                    }
                                    3 => {
                                        section(ui, "GRAVAÇÃO E REPRODUÇÃO");
                                        self.audio_device_items(ui);
                                        ui.add_space(8.0);
                                        let mic = mic_device();
                                        ui.label(format!(
                                            "Microfone atual: {}",
                                            if mic.is_empty() {
                                                "padrão do sistema".to_string()
                                            } else {
                                                mic
                                            }
                                        ));
                                        let out = media::audio_output();
                                        ui.label(format!(
                                            "Saída atual: {}",
                                            if out.is_empty() {
                                                "padrão do sistema".to_string()
                                            } else {
                                                out
                                            }
                                        ));
                                        ui.label(egui::RichText::new("a escolha fica salva nas preferências e a lista carrega em segundo plano, sem travar a janela. A gravação usa o microfone escolhido; a reprodução da prévia usa a saída escolhida onde dá (Linux/PulseAudio) — no Windows a lista de saídas vem do registro do sistema, mas o ffplay toca na saída padrão.").small().color(muted()));
                                        ui.checkbox(&mut self.audio_on, "áudio da prévia ligado");
                                    }
                                    4 => {
                                        // mestre + toggles por tipo: desligar
                                        // um tipo desliga só ele
                                        let mut master = animations_on();
                                        if ui
                                            .checkbox(&mut master, "animações da interface")
                                            .changed()
                                        {
                                            ANIMATIONS.store(master, Ordering::Relaxed);
                                            style(ctx);
                                            save_prefs(ui_zoom());
                                        }
                                        ui.add_space(6.0);
                                        for (label, store) in [
                                            ("abrir janela", &ANIM_WINDOW),
                                            ("clique", &ANIM_CLICK),
                                            ("barra lateral (recolher/expandir e trocar painel)", &ANIM_SIDEBAR),
                                            ("transições de painel e abas", &ANIM_TABS),
                                        ] {
                                            let mut on = store.load(Ordering::Relaxed);
                                            let resp = ui.add_enabled(
                                                master,
                                                egui::Checkbox::new(&mut on, label),
                                            );
                                            if resp.changed() {
                                                store.store(on, Ordering::Relaxed);
                                                style(ctx);
                                                save_prefs(ui_zoom());
                                            }
                                        }
                                        if !master {
                                            ui.label(egui::RichText::new("com o mestre desligado, nenhum tipo anima.").small().color(muted()));
                                        }
                                    }
                                    5 => {
                                        ui.checkbox(&mut self.audio_on, "áudio da prévia ligado");
                                        ui.checkbox(&mut self.loop_playback, "loop na timeline");
                                        ui.checkbox(&mut self.export_fps60, "exportar em 60 fps");
                                        let mut som_export =
                                            EXPORT_SOUND.load(Ordering::Relaxed);
                                        if ui
                                            .checkbox(&mut som_export, "som ao terminar de exportar")
                                            .changed()
                                        {
                                            EXPORT_SOUND.store(som_export, Ordering::Relaxed);
                                            save_prefs(ui_zoom());
                                        }
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label("Resolução");
                                            for (i, name) in
                                                render::RESOLUTION_NAMES.iter().enumerate()
                                            {
                                                if ui
                                                    .selectable_label(
                                                        self.export_resolution == i,
                                                        *name,
                                                    )
                                                    .clicked()
                                                {
                                                    self.export_resolution = i;
                                                    set_export_resolution(i);
                                                }
                                            }
                                        });
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label("Qualidade");
                                            for (name, i, _) in EXPORT_QUALITY_OPTIONS {
                                                if ui
                                                    .selectable_label(
                                                        self.export_quality == i,
                                                        name,
                                                    )
                                                    .clicked()
                                                {
                                                    self.export_quality = i;
                                                    set_export_quality(i);
                                                }
                                            }
                                        });
                                        ui.label(
                                            egui::RichText::new(export_quality_desc(
                                                self.export_quality,
                                            ))
                                            .small()
                                            .color(muted()),
                                        );
                                    }
                                    6 => {
                                        // Atalhos remapeáveis: clica no
                                        // atalho e aperta a nova tecla
                                        // (com Ctrl/Shift/Alt se quiser).
                                        // Esc cancela; conflito avisa e
                                        // não troca.
                                        if self.rebind_target.is_some() {
                                            let captured = ctx.input(|i| {
                                                i.events.iter().find_map(|e| match e {
                                                    egui::Event::Key {
                                                        key,
                                                        pressed: true,
                                                        modifiers,
                                                        ..
                                                    } => Some((*key, *modifiers)),
                                                    _ => None,
                                                })
                                            });
                                            if let Some((key, modifiers)) = captured {
                                                let target =
                                                    self.rebind_target.take().unwrap();
                                                if key == egui::Key::Escape {
                                                    self.rebind_msg =
                                                        Some("troca cancelada".into());
                                                } else {
                                                    let bind = KeyBind::new(
                                                        modifiers.ctrl,
                                                        modifiers.shift,
                                                        modifiers.alt,
                                                        key.name(),
                                                    );
                                                    let binds = keybinds_snapshot();
                                                    match keybind_conflict(
                                                        &binds, &target, &bind,
                                                    ) {
                                                        Some(other) => {
                                                            self.rebind_msg = Some(format!(
                                                                "conflito: {} já é \"{}\" — não troquei",
                                                                bind.label(),
                                                                other
                                                            ));
                                                        }
                                                        None => {
                                                            let mut binds = binds;
                                                            binds.retain(|(id, _)| id != &target);
                                                            binds.push((target, bind.clone()));
                                                            set_keybinds(binds);
                                                            save_prefs(ui_zoom());
                                                            self.rebind_msg = Some(format!(
                                                                "atalho trocado pra {}",
                                                                bind.label()
                                                            ));
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        ui.label("Clica num atalho e aperta a nova tecla (pode segurar Ctrl/Shift/Alt). Esc cancela.");
                                        if let Some(msg) = &self.rebind_msg {
                                            ui.label(
                                                egui::RichText::new(msg)
                                                    .color(accent_light()),
                                            );
                                        }
                                        ui.add_space(4.0);
                                        if ui.button("Restaurar padrões FL Studio").clicked() {
                                            set_keybinds(Vec::new());
                                            save_prefs(ui_zoom());
                                            self.rebind_target = None;
                                            self.rebind_msg =
                                                Some("atalhos restaurados pro padrão FL".into());
                                        }
                                        ui.add_space(6.0);
                                        for (id, label, ..) in KEY_COMMANDS {
                                            ui.horizontal(|ui| {
                                                ui.label(*label);
                                                let waiting =
                                                    self.rebind_target.as_deref() == Some(id);
                                                let bind_text = if waiting {
                                                    "aperte uma tecla...".to_string()
                                                } else {
                                                    keybind_for(id)
                                                        .map(|b| b.label())
                                                        .unwrap_or_default()
                                                };
                                                let btn = egui::Button::new(
                                                    egui::RichText::new(bind_text).color(
                                                        if waiting {
                                                            on_accent()
                                                        } else {
                                                            text()
                                                        },
                                                    ),
                                                )
                                                .fill(if waiting {
                                                    accent()
                                                } else {
                                                    panel2()
                                                })
                                                .min_size(egui::vec2(150.0, 26.0));
                                                if ui.add(btn).clicked() {
                                                    self.rebind_target =
                                                        Some(id.to_string());
                                                    self.rebind_msg = None;
                                                }
                                            });
                                            ui.add_space(2.0);
                                        }
                                        ui.separator();
                                        section(ui, "NAVEGAÇÃO DA TIMELINE (FL STUDIO)");
                                        for line in [
                                            "Roda do mouse — rola as trilhas",
                                            "Shift+roda — rola o tempo",
                                            "Alt+roda ou Ctrl+roda — zoom no cursor",
                                            "Ctrl+Alt+roda ou Ctrl+Shift+roda — zoom vertical (altura das trilhas)",
                                            "Botão do meio arrastar — pan (mão)",
                                            "Shift+botão direito arrastar — pan",
                                            "Ctrl+botão direito arrastar / arrastar na régua — zoom por seleção",
                                            "Ctrl+clique direito em área vazia — zoom total / voltar",
                                            "Ctrl+Shift+clique direito no clipe — zoom no clipe",
                                            "Shift+clique direito no clipe — corta ali",
                                            "Alt segurado — desliga o ímã enquanto segura",
                                            "Ctrl+clique — marca clipes · Ctrl+arrastar — seleção retangular",
                                            "Esc ou V — voltar pra selecionar",
                                            "Setas — navegar 1s (Shift = 5s)",
                                            "Ctrl+roda fora da timeline — zoom da interface",
                                        ] {
                                            ui.label(line);
                                            ui.add_space(3.0);
                                        }
                                    }
                                    _ => {
                                        ui.label("Português (BR)");
                                        ui.label(egui::RichText::new("outros idiomas ainda não — a interface é em português.").small().color(muted()));
                                    }
                                }
                            });
                    });
                });
                ui.separator();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(egui::Button::new("OK").min_size(egui::vec2(96.0, 32.0)))
                        .clicked()
                    {
                        action = Some("ok");
                    }
                    if ui
                        .add(egui::Button::new("Cancelar").min_size(egui::vec2(96.0, 32.0)))
                        .clicked()
                    {
                        action = Some("cancel");
                    }
                    if ui
                        .add(egui::Button::new("Aplicar").min_size(egui::vec2(96.0, 32.0)))
                        .clicked()
                    {
                        action = Some("apply");
                    }
                });
            });
        match action {
            Some("cancel") => {
                if let Some(b) = self.settings_backup.take() {
                    THEME.store(b.theme, Ordering::Relaxed);
                    ACCENT_RGB.store(b.accent_rgb, Ordering::Relaxed);
                    EXPORT_SOUND.store(b.export_sound, Ordering::Relaxed);
                    ANIMATIONS.store(b.animations, Ordering::Relaxed);
                    ANIM_WINDOW.store(b.anim_window, Ordering::Relaxed);
                    ANIM_CLICK.store(b.anim_click, Ordering::Relaxed);
                    ANIM_SIDEBAR.store(b.anim_sidebar, Ordering::Relaxed);
                    ANIM_TABS.store(b.anim_tabs, Ordering::Relaxed);
                    AUTOSAVE_AUTO_OPEN.store(b.autosave_auto_open, Ordering::Relaxed);
                    NOTIFICATIONS.store(b.notifications, Ordering::Relaxed);
                    if let Ok(mut g) = MIC_DEVICE.lock() {
                        *g = b.mic_device.clone();
                    }
                    media::set_audio_output(&b.audio_output);
                    set_keybinds(b.keybinds.clone());
                    self.audio_on = b.audio_on;
                    self.loop_playback = b.loop_playback;
                    self.export_resolution = b.export_resolution;
                    EXPORT_RESOLUTION.store(b.export_resolution.min(7), Ordering::Relaxed);
                    self.export_fps60 = b.export_fps60;
                    self.export_quality = b.export_quality;
                    EXPORT_QUALITY.store(b.export_quality.min(EXPORT_QUALITY_MAX), Ordering::Relaxed);
                    set_ui_zoom(ctx, b.zoom);
                    style(ctx);
                    save_prefs(b.zoom);
                }
                self.settings_open = false;
            }
            Some("apply") => {
                // mantém e tira foto nova (Cancelar depois reverte até aqui)
                self.settings_backup = None;
                save_prefs(ui_zoom());
            }
            Some(_) => {
                self.settings_backup = None;
                save_prefs(ui_zoom());
                self.settings_open = false;
            }
            None => {
                if !open {
                    self.settings_backup = None;
                    self.settings_open = false;
                }
            }
        }
    }

    /// Tela inicial NOISE (referência): New Project / Open / Settings / Quit.
    fn start_screen(&mut self, ctx: &egui::Context) {
        if !self.show_start || !self.project.clips.is_empty() {
            self.show_start = false;
            return;
        }
        egui::Window::new("cybergrunge video")
            .resizable(false)
            .collapsible(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_min_width(300.0);
                ui.label(
                    egui::RichText::new("cybergrunge video")
                        .size(34.0)
                        .strong()
                        .color(text()),
                );
                ui.add_space(14.0);
                let btn = egui::Button::new(
                    egui::RichText::new("Novo projeto  →").strong().color(on_accent()),
                )
                .fill(accent())
                .min_size(egui::vec2(ui.available_width(), 36.0));
                if ui.add(btn).clicked() {
                    self.show_start = false;
                }
                if ui
                    .add(egui::Button::new("Abrir projeto").min_size(egui::vec2(ui.available_width(), 32.0)))
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Projeto cybergrunge video (.cgv)", &["cgv", "json"])
                        .pick_file()
                    {
                        if let Ok(text) = std::fs::read_to_string(&path) {
                            if let Ok(project) = serde_json::from_str::<Project>(&text) {
                                self.project = project;
                                self.next_id =
                                    self.project.clips.iter().map(|c| c.id).max().unwrap_or(0) + 1;
                                self.selected =
                                    if self.project.clips.is_empty() { None } else { Some(0) };
                                let clips = self.project.clips.clone();
                                for c in &clips {
                                    self.spawn_thumb(c);
                                }
                                self.seek(0.0);
                                self.show_start = false;
                                self.status = "projeto aberto".into();
                            }
                        }
                    }
                }
                if ui
                    .add(egui::Button::new("Configurações").min_size(egui::vec2(ui.available_width(), 32.0)))
                    .clicked()
                {
                    self.settings_open = true;
                }
                if ui
                    .add(egui::Button::new("Sair").min_size(egui::vec2(ui.available_width(), 32.0)))
                    .clicked()
                {
                    std::process::exit(0);
                }
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new(format!("v{}", update::fmt_version(update::APP_VERSION)))
                        .small()
                        .color(muted()),
                );
            });
    }

    fn keyboard(&mut self, ctx: &egui::Context) {
        // Trocando atalho nas Configurações: a tecla vai pra lá,
        // nenhum comando roda.
        if self.rebind_target.is_some() {
            return;
        }
        // Ctrl+scroll: dentro da timeline é zoom dela (FL), fora
        // é zoom da interface. O Ctrl+roda chega como zoom_delta
        // do egui (suavizado por ele). O latch cobre o deslize:
        // soltar o Ctrl no meio não vaza zoom pra interface.
        let pointer = ctx.input(|i| i.pointer.latest_pos());
        let over_tl = pointer.map_or(false, |pos| {
            self.tl_viewport.map_or(false, |r| r.contains(pos))
        });
        let (ctrl, zoom_delta, plus, minus, zero) = ctx.input(|i| {
            (
                i.modifiers.ctrl,
                i.zoom_delta(),
                i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals),
                i.key_pressed(egui::Key::Minus),
                i.key_pressed(egui::Key::Num0),
            )
        });
        if (zoom_delta - 1.0).abs() > 0.0001 {
            if !over_tl && self.tl_wheel_latch.is_none() {
                let z = zoom_after(ui_zoom(), zoom_delta);
                set_ui_zoom(ctx, z);
                self.status = format!("zoom da interface: {:.0}%", z * 100.0);
            }
        } else if ctrl && plus {
            set_ui_zoom(ctx, zoom_after(ui_zoom(), 1.1));
        } else if ctrl && minus {
            set_ui_zoom(ctx, zoom_after(ui_zoom(), 1.0 / 1.1));
        } else if ctrl && zero {
            set_ui_zoom(ctx, 1.0);
        }
        if ctx.wants_keyboard_input() {
            return;
        }
        // Comandos remapeáveis (padrão FL Studio, Configurações >
        // Atalhos). Modificadores batem exatamente.
        if self.bind_pressed(ctx, "paste") {
            self.paste_from_clipboard();
        }
        if self.bind_pressed(ctx, "group") {
            if let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) {
                let mut members = vec![sel];
                members.extend(self.extra_selected.iter().copied());
                if members.len() > 1 {
                    self.snapshot();
                    let gid = self
                        .project
                        .clips
                        .iter()
                        .map(|c| c.group)
                        .max()
                        .unwrap_or(0)
                        + 1;
                    let fx = self.project.clips[sel].effects.clone();
                    for &m in &members {
                        if m < self.project.clips.len() {
                            self.project.clips[m].group = gid;
                            self.project.clips[m].effects = fx.clone();
                        }
                    }
                    self.status = format!(
                        "{} clipes agrupados — efeito num vale pra todos (desagrupar: {})",
                        members.len(),
                        keybind_for("ungroup").map(|b| b.label()).unwrap_or_default()
                    );
                    self.extra_selected.clear();
                } else {
                    self.status =
                        "marca mais clipes com Ctrl+clique e aperta o atalho de agrupar".into();
                }
            }
        }
        if self.bind_pressed(ctx, "ungroup") {
            if let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) {
                let gid = self.project.clips[sel].group;
                if gid != 0 {
                    self.snapshot();
                    for c in &mut self.project.clips {
                        if c.group == gid {
                            c.group = 0;
                        }
                    }
                    self.status = "grupo desfeito".into();
                }
            }
        }
        if self.bind_pressed(ctx, "duplicate_right") || self.bind_pressed(ctx, "duplicate") {
            self.duplicate_selected(false);
        }
        if self.bind_pressed(ctx, "duplicate_linked") {
            self.duplicate_selected(true);
        }
        if self.bind_pressed(ctx, "select_all") {
            if !self.project.clips.is_empty() {
                self.selected = Some(0);
                self.extra_selected = (1..self.project.clips.len()).collect();
                self.status = format!(
                    "{} clipe(s) selecionados",
                    self.project.clips.len()
                );
            }
        }
        // Barra esquerda saiu do Ctrl+B (FL: Ctrl+B duplica pra
        // direita) — padrão novo Ctrl+Shift+B, remapeável.
        if self.bind_pressed(ctx, "left_panel") {
            let collapsed = !self.left_collapsed;
            self.set_left_collapsed(collapsed);
        }
        if self.bind_pressed(ctx, "transform") {
            if self.transform_mode {
                self.confirm_transform();
            } else {
                self.enter_transform();
            }
        }
        if self.transform_mode {
            let (enter, esc) = ctx.input(|i| {
                (
                    i.key_pressed(egui::Key::Enter),
                    i.key_pressed(egui::Key::Escape),
                )
            });
            if enter {
                self.confirm_transform();
            } else if esc {
                self.cancel_transform();
            }
        }
        // Transporte FL: Espaço play/stop (volta onde começou),
        // Ctrl+Espaço play/pause, Home início, J/K/L.
        if self.bind_pressed(ctx, "play_pause") {
            self.play_rate = 1.0;
            self.toggle_play();
        } else if self.bind_pressed(ctx, "play_stop") {
            self.play_rate = 1.0;
            if self.playing {
                self.playing = false;
                self.stop_all_audio();
                self.seek(self.play_start);
                self.status = "stop — voltou onde o play começou".into();
            } else {
                self.play_start = self.playhead;
                self.toggle_play();
            }
        }
        if self.bind_pressed(ctx, "home") {
            self.seek(0.0);
            self.tl_offset.x = 0.0;
        }
        if self.bind_pressed(ctx, "pause") {
            self.play_rate = 1.0;
            if self.playing {
                self.toggle_play();
            }
        }
        if self.bind_pressed(ctx, "forward") {
            self.play_rate = if self.playing && self.play_rate > 0.0 {
                (self.play_rate * 2.0).min(4.0)
            } else {
                1.0
            };
            if !self.playing {
                self.play_start = self.playhead;
                self.toggle_play();
            } else {
                self.start_audio();
            }
            self.status = format!("play {:.0}x (L de novo acelera, K pausa)", self.play_rate);
        }
        if self.bind_pressed(ctx, "rewind") {
            self.play_rate = if self.playing && self.play_rate < 0.0 {
                (self.play_rate * 2.0).max(-4.0)
            } else {
                -1.0
            };
            if !self.playing {
                self.playing = true;
                self.last_tick = Instant::now();
            }
            self.stop_all_audio();
            self.status = format!("ré {:.0}x (J de novo acelera, K pausa)", self.play_rate.abs());
        }
        // Ferramentas FL: P B C D E S T Y Z
        for (id, tool) in [
            ("tool_draw", 8u8),
            ("tool_paint", 12),
            ("tool_slice", 1),
            ("tool_delete", 9),
            ("tool_select", 0),
            ("tool_slip", 7),
            ("tool_mute", 6),
            ("tool_playback", 13),
            ("tool_zoom", 10),
        ] {
            if self.bind_pressed(ctx, id) {
                if tool == 0 {
                    self.tool = 0;
                    self.status = "selecionar (E)".into();
                } else {
                    self.set_tool(tool);
                }
            }
        }
        let esc_key = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if esc_key && self.armed_transition.take().is_some() {
            self.status = "transição desarmada".into();
        }
        // V continua como alias de selecionar, Esc também
        let v_key = ctx.input(|i| {
            !i.modifiers.ctrl && !i.modifiers.alt && !i.modifiers.shift
                && i.key_pressed(egui::Key::V)
        });
        if (v_key || esc_key) && self.tool != 0 && !self.transform_mode {
            self.tool = 0;
            self.status = "selecionar (E)".into();
        }
        if self.bind_pressed(ctx, "cut_playhead") && !self.project.clips.is_empty() {
            self.split_at_playhead();
        }
        if self.bind_pressed(ctx, "cut_mouse") {
            // Insert: corta no cursor do mouse (FL)
            match pointer.and_then(|pos| self.timeline_geom.as_ref().and_then(|g| g.at(pos))) {
                Some((t, track)) => {
                    self.cut_at_time(t, Some(track));
                }
                None => {
                    self.status =
                        "põe o mouse sobre um clipe da timeline pra cortar no cursor".into();
                }
            }
        }
        if self.bind_pressed(ctx, "mute_selection") {
            let mut members: Vec<usize> = Vec::new();
            if let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) {
                members.push(sel);
            }
            members.extend(
                self.extra_selected
                    .iter()
                    .copied()
                    .filter(|&i| i < self.project.clips.len()),
            );
            if let Some(&first) = members.first() {
                let target = !self.project.clips[first].muted;
                self.snapshot();
                for &m in &members {
                    self.project.clips[m].muted = target;
                }
                self.status = if target {
                    format!("{} clipe(s) mutados", members.len())
                } else {
                    format!("{} clipe(s) desmutados", members.len())
                };
                if self.playing {
                    self.start_audio();
                }
            }
        }
        if self.bind_pressed(ctx, "snap_toggle") {
            self.snap_on = !self.snap_on;
            self.status = if self.snap_on {
                "ímã (snap) ligado".into()
            } else {
                "ímã (snap) desligado".into()
            };
        }
        // Zoom da timeline por tecla (FL): PgUp/PgDn, Shift+1..5/0
        if self.bind_pressed(ctx, "zoom_in") {
            self.tl_zoom_level(self.zoom * 1.4);
        }
        if self.bind_pressed(ctx, "zoom_out") {
            self.tl_zoom_level(self.zoom / 1.4);
        }
        if self.bind_pressed(ctx, "zoom_level1") {
            self.tl_zoom_level(15.0);
        }
        if self.bind_pressed(ctx, "zoom_level2") {
            self.tl_zoom_level(60.0);
        }
        if self.bind_pressed(ctx, "zoom_level3") {
            self.tl_zoom_level(180.0);
        }
        if self.bind_pressed(ctx, "zoom_fit") {
            self.tl_fit_all();
        }
        if self.bind_pressed(ctx, "zoom_selection") {
            let mut members: Vec<usize> = Vec::new();
            if let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) {
                members.push(sel);
            }
            members.extend(
                self.extra_selected
                    .iter()
                    .copied()
                    .filter(|&i| i < self.project.clips.len()),
            );
            if members.is_empty() {
                self.status = "seleciona um clipe pra dar zoom na seleção".into();
            } else {
                let t1 = members
                    .iter()
                    .map(|&i| self.project.clip_start(i))
                    .fold(f64::INFINITY, f64::min);
                let t2 = members
                    .iter()
                    .map(|&i| {
                        self.project.clip_start(i) + self.project.clips[i].duration()
                    })
                    .fold(f64::NEG_INFINITY, f64::max);
                self.tl_zoom_range(t1, t2);
            }
        }
        if self.bind_pressed(ctx, "center_playhead") {
            self.tl_center_playhead();
        }
        if self.bind_pressed(ctx, "delete_clip") {
            self.delete_selected();
        }
        if self.bind_pressed(ctx, "undo") {
            if let Some(prev) = self.undo.pop() {
                self.project = prev;
                self.selected = if self.project.clips.is_empty() {
                    None
                } else {
                    Some(self.selected.unwrap_or(0).min(self.project.clips.len() - 1))
                };
                self.playing = false;
                self.stop_all_audio();
                self.seek(self.playhead.min(self.project.total_duration()));
                self.status = "desfeito".into();
            }
        }
        let (left, right, shift) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
                i.modifiers.shift,
            )
        });
        if self.transform_mode {
            // setas movem a mídia (Shift = passo maior)
            let nudge = if shift { 0.05 } else { 0.01 };
            let (up, down) = ctx.input(|i| {
                (
                    i.key_pressed(egui::Key::ArrowUp),
                    i.key_pressed(egui::Key::ArrowDown),
                )
            });
            if let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) {
                let clip = &mut self.project.clips[sel];
                if left {
                    clip.transform_x = (clip.transform_x - nudge).clamp(-1.0, 1.0);
                }
                if right {
                    clip.transform_x = (clip.transform_x + nudge).clamp(-1.0, 1.0);
                }
                if up {
                    clip.transform_y = (clip.transform_y - nudge).clamp(-1.0, 1.0);
                }
                if down {
                    clip.transform_y = (clip.transform_y + nudge).clamp(-1.0, 1.0);
                }
            }
        } else {
            let step = if shift { 5.0 } else { 1.0 };
            if left {
                self.seek(self.playhead - step);
            }
            if right {
                self.seek(self.playhead + step);
            }
        }
    }
}


fn load_user_presets() -> Vec<UserPreset> {
    appdata::read_data_file("user-presets.json")
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save_user_presets(presets: &[UserPreset]) {
    if let Ok(text) = serde_json::to_string_pretty(presets) {
        let _ = appdata::write_data_file("user-presets.json", &text);
    }
}

fn load_autosave_offer() -> Option<Project> {
    let text = appdata::read_data_file(".cgv-autosave.json")?;
    let project: Project = serde_json::from_str(&text).ok()?;
    if project.clips.is_empty() { None } else { Some(project) }
}

/// Guarda cópia com timestamp em .cgv-versions (últimas 10).
fn save_version_snapshot(text: &str) {
    let vdir = appdata::data_path(".cgv-versions");
    let _ = std::fs::create_dir_all(&vdir);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let _ = std::fs::write(vdir.join(format!("versao-{stamp}.json")), text);
    let mut files: Vec<PathBuf> = std::fs::read_dir(&vdir)
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    files.sort();
    while files.len() > 10 {
        let old = files.remove(0);
        let _ = std::fs::remove_file(old);
    }
}

fn list_versions() -> Vec<(String, PathBuf)> {
    // Pasta de dados + legado ao lado do exe (versões guardadas
    // antes, ou com o app rodando como admin), sem duplicar.
    let mut dirs = vec![appdata::data_path(".cgv-versions")];
    if let Some(dir) = appdata::exe_dir() {
        let legacy = dir.join(".cgv-versions");
        if legacy != dirs[0] {
            dirs.push(legacy);
        }
    }
    let mut seen = std::collections::HashSet::new();
    let mut files: Vec<PathBuf> = Vec::new();
    for d in dirs {
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                let p = e.path();
                let name = p.file_name().map(|n| n.to_os_string()).unwrap_or_default();
                if seen.insert(name) {
                    files.push(p);
                }
            }
        }
    }
    files.sort();
    files.reverse();
    files
        .into_iter()
        .map(|p| {
            let label = p
                .file_stem()
                .map(|s| s.to_string_lossy().replace("versao-", "versão "))
                .unwrap_or_default();
            (label, p)
        })
        .collect()
}

/// Círculo de cores: ângulo = matiz, distância do centro =
/// saturação. Escreve em params[0] (matiz 0–100) e params[1].
fn color_wheel(ui: &mut egui::Ui, params: &mut [f32; 3]) {
    let size = 150.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click_and_drag());
    let center = rect.center();
    let radius = size / 2.0 - 4.0;
    let painter = ui.painter_at(rect);
    for seg in 0..72 {
        let a0 = seg as f32 / 72.0 * std::f32::consts::TAU;
        let a1 = (seg + 1) as f32 / 72.0 * std::f32::consts::TAU;
        let hue = seg as f32 / 72.0;
        let color = egui::Color32::from(egui::epaint::Hsva::new(hue, 1.0, 1.0, 1.0));
        painter.add(egui::Shape::convex_polygon(
            vec![
                center,
                center + egui::vec2(a0.cos(), a0.sin()) * radius,
                center + egui::vec2(a1.cos(), a1.sin()) * radius,
            ],
            color,
            egui::Stroke::NONE,
        ));
    }
    painter.circle_filled(center, radius * 0.18, egui::Color32::WHITE);
    let hue_rad = params[0] / 100.0 * std::f32::consts::TAU;
    let sat = (params[1] / 100.0).clamp(0.0, 1.0);
    let marker = center + egui::vec2(hue_rad.cos(), hue_rad.sin()) * radius * sat.max(0.18);
    painter.circle_filled(marker, 7.0, egui::Color32::WHITE);
    painter.circle_stroke(marker, 7.0, egui::Stroke::new(2.0_f32, egui::Color32::BLACK));
    if (resp.clicked() || resp.dragged()) {
        if let Some(pos) = resp.interact_pointer_pos() {
            let d = pos - center;
            let mut ang = d.y.atan2(d.x);
            if ang < 0.0 {
                ang += std::f32::consts::TAU;
            }
            params[0] = ang / std::f32::consts::TAU * 100.0;
            params[1] = (d.length() / radius).clamp(0.0, 1.0) * 100.0;
        }
    }
    ui.label(
        egui::RichText::new(format!(
            "matiz {:.0}° · saturação {:.0}%",
            params[0] / 100.0 * 360.0,
            params[1]
        ))
        .small()
        .color(muted()),
    );
}

/// Progresso 0..1 da abertura de uma janela (fade + subida leve).
/// Chamar todo frame com o estado aberto/fechado; com animações
/// desligadas nas Configurações, devolve 1 na hora.
fn window_anim(ctx: &egui::Context, id: &str, open: bool) -> f32 {
    if !anim_window_on() {
        // mantém o estado interno coerente pra religar sem salto
        let _ = ctx.animate_bool_with_time(egui::Id::new(("window-anim", id)), open, 0.0);
        return if open { 1.0 } else { 0.0 };
    }
    // abertura com fade + subida e leve overshoot no assento
    ease_out_back(ctx.animate_bool_with_time(
        egui::Id::new(("window-anim", id)),
        open,
        0.26,
    ))
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(10.0);
    ui.label(
        egui::RichText::new(title)
            .size(11.0)
            .strong()
            .color(accent_light()),
    );
    ui.add_space(2.0);
    ui.separator();
    ui.add_space(4.0);
}

/// Editor de automação estilo FL Studio pra velocidade das
/// palavras do Brat: X = tempo do clipe, Y = velocidade (0..3).
/// Clicar adiciona ponto, arrastar move, botão direito apaga.
/// Retorna true se a curva mudou.
fn brat_automation_editor(ui: &mut egui::Ui, curve: &mut Vec<[f32; 2]>) -> bool {
    let mut changed = false;
    let size = egui::vec2(ui.available_width().max(160.0), 110.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, panel2());
    painter.rect_stroke(rect, 0.0, egui::Stroke::new(1.0, border()), egui::StrokeKind::Inside);
    let to_pos = |x: f32, v: f32| {
        egui::pos2(
            rect.left() + x.clamp(0.0, 1.0) * rect.width(),
            rect.bottom() - (v.clamp(0.0, 3.0) / 3.0) * rect.height(),
        )
    };
    let from_pos = |pos: egui::Pos2| -> [f32; 2] {
        [
            ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0),
            ((rect.bottom() - pos.y) / rect.height() * 3.0).clamp(0.05, 3.0),
        ]
    };
    // grade: linhas de velocidade 1x/2x e quartos do tempo
    for v in [1.0f32, 2.0] {
        let y = to_pos(0.0, v).y;
        painter.line_segment(
            [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
            egui::Stroke::new(1.0, border()),
        );
        painter.text(
            egui::pos2(rect.left() + 4.0, y - 2.0),
            egui::Align2::LEFT_BOTTOM,
            format!("{v:.0}x"),
            egui::FontId::proportional(10.0),
            muted(),
        );
    }
    for i in 1..4 {
        let x = rect.left() + rect.width() * i as f32 / 4.0;
        painter.line_segment(
            [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
            egui::Stroke::new(1.0, border()),
        );
    }
    // linha da curva (vazia = reta em 1x)
    let steps = 48;
    let mut prev = to_pos(0.0, model::brat_speed_at(curve, 0.0));
    for i in 1..=steps {
        let x = i as f32 / steps as f32;
        let pos = to_pos(x, model::brat_speed_at(curve, x));
        painter.line_segment([prev, pos], egui::Stroke::new(2.0, accent()));
        prev = pos;
    }
    for pt in curve.iter() {
        let pos = to_pos(pt[0], pt[1]);
        painter.circle_filled(pos, 5.0, accent_light());
        painter.circle_stroke(pos, 5.0, egui::Stroke::new(1.5, text()));
    }
    let nearest = |pos: egui::Pos2, curve: &Vec<[f32; 2]>| -> Option<usize> {
        curve
            .iter()
            .enumerate()
            .map(|(i, pt)| (i, to_pos(pt[0], pt[1]).distance(pos)))
            .filter(|(_, d)| *d < 12.0)
            .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
            .map(|(i, _)| i)
    };
    if resp.secondary_clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            if let Some(i) = nearest(pos, curve) {
                curve.remove(i);
                changed = true;
            }
        }
    }
    if resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            if nearest(pos, curve).is_none() {
                curve.push(from_pos(pos));
                curve.sort_by(|a, b| a[0].partial_cmp(&b[0]).unwrap());
                changed = true;
            }
        }
    }
    if resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            // arrasta o ponto mais perto (cria um se não houver)
            let i = match nearest(pos, curve) {
                Some(i) => i,
                None => {
                    curve.push(from_pos(pos));
                    curve.len() - 1
                }
            };
            curve[i] = from_pos(pos);
            curve.sort_by(|a, b| a[0].partial_cmp(&b[0]).unwrap());
            changed = true;
        }
    }
    ui.label(
        egui::RichText::new("velocidade das palavras: clica adiciona ponto, arrasta move, botão direito apaga — alto = rápido, baixo = devagar")
            .small()
            .color(muted()),
    );
    changed
}

fn panel_frame(fill: egui::Color32) -> egui::Frame {
    egui::Frame::default()
        .fill(fill)
        .inner_margin(egui::Margin::same(10))
}

fn open_folder(path: &std::path::Path) {
    let dir = path.parent().unwrap_or(path);
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(dir).spawn();
    #[cfg(not(windows))]
    let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // feedback de clique: anel expandindo onde clicou
        if anim_click_on() {
            if let Some(pos) = ctx.input(|i| {
                if i.pointer.primary_clicked() {
                    i.pointer.interact_pos()
                } else {
                    None
                }
            }) {
                self.click_anim = Some((pos, Instant::now()));
            }
            if let Some((pos, at)) = self.click_anim {
                let k = at.elapsed().as_secs_f32() / 0.40;
                if k >= 1.0 {
                    self.click_anim = None;
                } else {
                    let painter = ctx.layer_painter(egui::LayerId::new(
                        egui::Order::Foreground,
                        egui::Id::new("click-anim"),
                    ));
                    // anel principal expandindo com ease-out e um
                    // segundo anel atrasado, mais fraco
                    for (delay, max_r, max_alpha, width) in
                        [(0.0f32, 20.0f32, 170.0f32, 1.6f32), (0.18, 13.0, 90.0, 1.2)]
                    {
                        let kk = ((k - delay) / (1.0 - delay)).clamp(0.0, 1.0);
                        if kk <= 0.0 {
                            continue;
                        }
                        let alpha = ((1.0 - ease_out(kk)) * max_alpha) as u8;
                        painter.circle_stroke(
                            pos,
                            3.0 + ease_out(kk) * max_r,
                            egui::Stroke::new(
                                width,
                                egui::Color32::from_rgba_unmultiplied(
                                    accent().r(),
                                    accent().g(),
                                    accent().b(),
                                    alpha,
                                ),
                            ),
                        );
                    }
                    ctx.request_repaint();
                }
            }
        } else {
            self.click_anim = None;
        }
        // abertura: fade-in suave da interface (toggle de janela)
        if anim_window_on() {
            let k = self.opened_at.elapsed().as_secs_f32() / 0.45;
            if k < 1.0 {
                let alpha = ((1.0 - ease_out(k)) * 255.0) as u8;
                let painter = ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Foreground,
                    egui::Id::new("app-open-fade"),
                ));
                let c = bg();
                painter.rect_filled(
                    ctx.screen_rect(),
                    0.0,
                    egui::Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha),
                );
                ctx.request_repaint();
            }
        }
        if !self.initial_files.is_empty() {
            let files = std::mem::take(&mut self.initial_files);
            self.add_files(files);
        }
        // arquivos arrastados pra janela: NENHUM some em
        // silêncio. Com caminho, importa; só com bytes (arrastar
        // de dentro do navegador), salva na pasta de dados e
        // importa; sem caminho nem bytes, aviso visível com o
        // motivo. Soltou em cima da timeline: cai na trilha/
        // tempo do mouse; soltou em outro lugar: fim da V1.
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if !dropped.is_empty() {
            let drop_pos = ctx.input(|i| i.pointer.latest_pos());
            let at = drop_pos.and_then(|pos| {
                self.timeline_geom.as_ref().and_then(|g| g.at(pos))
            });
            let mut paths: Vec<PathBuf> = Vec::new();
            let mut problems: Vec<String> = Vec::new();
            for file in dropped {
                if let Some(path) = file.path {
                    paths.push(path);
                } else if let Some(bytes) = file.bytes {
                    let name = sanitize_import_name(&file.name);
                    let dir = appdata::data_dir().join("importados");
                    let _ = std::fs::create_dir_all(&dir);
                    let mut dest = dir.join(&name);
                    let mut n = 1;
                    while dest.exists() {
                        let stem = Path::new(&name)
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "arquivo".into());
                        let ext = media::normalized_ext(Path::new(&name));
                        dest = dir.join(if ext.is_empty() {
                            format!("{stem} ({n})")
                        } else {
                            format!("{stem} ({n}).{ext}")
                        });
                        n += 1;
                    }
                    match std::fs::write(&dest, &bytes) {
                        Ok(()) => paths.push(dest),
                        Err(e) => problems.push(format!("não consegui salvar {name}: {e}")),
                    }
                } else {
                    let name = if file.name.trim().is_empty() {
                        "arquivo".to_string()
                    } else {
                        file.name.clone()
                    };
                    problems.push(format!(
                        "o navegador não entregou o arquivo {name} — abre a pasta Downloads e arrasta ele de lá"
                    ));
                }
            }
            if !paths.is_empty() {
                self.add_files_at(paths, at);
            }
            if !problems.is_empty() {
                let msg = problems.join("\n");
                // se a importação já abriu um aviso, junta os dois
                self.drop_alert = Some(match self.drop_alert.take() {
                    Some(prev) => format!("{prev}\n{msg}"),
                    None => msg.clone(),
                });
                self.status = msg.lines().next().unwrap_or("").to_string();
            }
        }
        // arquivo pairando sobre a janela: mostra que pode soltar,
        // o que é, e onde vai cair
        let hovered: Vec<String> = ctx.input(|i| {
            i.raw
                .hovered_files
                .iter()
                .map(|f| {
                    f.path
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "arquivo".into())
                })
                .collect()
        });
        if !hovered.is_empty() {
            ctx.request_repaint();
            let rect = ctx.screen_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("drop-overlay"),
            ));
            painter.rect_filled(rect, 0.0, egui::Color32::from_black_alpha(140));
            painter.rect_stroke(
                rect.shrink(18.0),
                0.0,
                egui::Stroke::new(2.5_f32, accent()),
                egui::StrokeKind::Inside,
            );
            let over_timeline = ctx
                .input(|i| i.pointer.latest_pos())
                .and_then(|pos| self.timeline_geom.as_ref().and_then(|g| g.at(pos)))
                .is_some();
            let names = if hovered.len() == 1 {
                hovered[0].clone()
            } else {
                format!("{} arquivos", hovered.len())
            };
            painter.text(
                rect.center() - egui::vec2(0.0, 18.0),
                egui::Align2::CENTER_CENTER,
                format!("solta pra adicionar: {names}"),
                egui::FontId::proportional(26.0),
                egui::Color32::WHITE,
            );
            painter.text(
                rect.center() + egui::vec2(0.0, 18.0),
                egui::Align2::CENTER_CENTER,
                if over_timeline {
                    "cai na trilha e no tempo onde você soltar"
                } else {
                    "fora da timeline vai pro fim dela"
                },
                egui::FontId::proportional(15.0),
                egui::Color32::from_white_alpha(200),
            );
        }
        // aviso visível de importação (arquivo que não entrou)
        if let Some(msg) = self.drop_alert.clone() {
            let mut close = false;
            egui::Window::new("Não entrou na timeline")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.set_max_width(520.0);
                    ui.label(&msg);
                    ui.add_space(8.0);
                    if ui.button("Entendi").clicked() {
                        close = true;
                    }
                });
            if close {
                self.drop_alert = None;
            }
        }

        if let Some(sel) = self.selected.filter(|&i| i < self.project.clips.len()) {
            // vinculados: edição do selecionado vale pra todas as cópias
            self.project.sync_linked_from(sel);
            let gid = self.project.clips[sel].group;
            if gid != 0 {
                let fx = self.project.clips[sel].effects.clone();
                for (i, c) in self.project.clips.iter_mut().enumerate() {
                    if i != sel && c.group == gid && c.effects != fx {
                        c.effects = fx.clone();
                    }
                }
            }
        }
        self.poll_update(ctx);
        self.poll_channels(ctx);
        self.tick(ctx);
        self.keyboard(ctx);
        self.title_bar(ctx);
        self.top_bar(ctx);
        self.icon_rail(ctx);
        self.left_panel(ctx);
        self.sync_right_panel(ctx);
        self.right_panel(ctx);
        self.timeline(ctx);
        self.center(ctx);
        self.poll_cover();
        self.poll_cd();
        self.poll_disc();
        self.poll_gen();
        self.resize_handles(ctx);
        self.autosave_tick();
        for (id, preview) in &self.overlay_previews {
            let mut latest = None;
            while let Ok(f) = preview.frame_rx.try_recv() {
                if Some(&f.gen) == self.overlay_gens.get(id) {
                    latest = Some(f);
                }
            }
            if let Some(f) = latest {
                self.overlay_cache
                    .insert(*id, ((f.local_t * 30.0) as i64, f.frame));
                self.last_sig.clear();
            }
        }
        if let Some(rx) = &self.track_rx {
            if let Ok(media::TrackMsg::Done(result)) = rx.try_recv() {
                self.track_rx = None;
                match result {
                    Ok(kfs) => {
                        let target = self.track_clip.or(self.selected).filter(|&i| i < self.project.clips.len());
                        if let Some(sel) = target {
                            self.snapshot();
                            self.project.clips[sel].keyframes = kfs;
                            self.selected = Some(sel);
                            self.status = "objeto rastreado — texto/overlay colado nele via keyframes".into();
                        }
                    }
                    Err(e) => self.status = e,
                }
            }
        }
        self.export_window(ctx);
        self.cover_window(ctx);
        self.cd_window(ctx);
        self.disc_window(ctx);
        self.brat_window(ctx);
        self.settings_window(ctx);
        self.start_screen(ctx);
        self.update_window(ctx);
        self.release_notes_window(ctx);
        self.autosave_window(ctx);
        self.versions_window(ctx);
        self.refresh_texture(ctx);
    }
}

fn style(ctx: &egui::Context) {
    // Manual Purple Cybergrunge: componentes retos (raio zero —
    // espaçamento em múltiplos de 4, sem sombra forte nem gradiente,
    // roxo elétrico só em seleção/ação principal/foco.
    let mut visuals = if theme_is_light() { egui::Visuals::light() } else { egui::Visuals::dark() };
    visuals.panel_fill = panel();
    visuals.window_fill = panel();
    visuals.extreme_bg_color = bg();
    visuals.faint_bg_color = panel2();
    visuals.override_text_color = Some(text());
    visuals.weak_text_color = Some(muted());
    visuals.hyperlink_color = accent_light();
    visuals.selection.bg_fill = accent();
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, on_accent());
    visuals.window_corner_radius = egui::CornerRadius::ZERO;
    visuals.menu_corner_radius = egui::CornerRadius::ZERO;
    visuals.window_stroke = egui::Stroke::new(1.0_f32, border());
    visuals.window_shadow = egui::epaint::Shadow::NONE;
    visuals.popup_shadow = egui::epaint::Shadow::NONE;
    visuals.widgets.noninteractive.bg_fill = panel();
    visuals.widgets.noninteractive.weak_bg_fill = panel();
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, border());
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, muted());
    visuals.widgets.inactive.bg_fill = panel2();
    visuals.widgets.inactive.weak_bg_fill = panel2();
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, border());
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, text());
    visuals.widgets.hovered.bg_fill = border();
    visuals.widgets.hovered.weak_bg_fill = border();
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, accent_light());
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, text());
    visuals.widgets.active.bg_fill = accent();
    visuals.widgets.active.weak_bg_fill = accent();
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, accent_light());
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, on_accent());
    visuals.widgets.open.bg_fill = panel2();
    visuals.widgets.open.weak_bg_fill = panel2();
    visuals.widgets.open.bg_stroke = egui::Stroke::new(1.0_f32, border());
    visuals.widgets.open.fg_stroke = egui::Stroke::new(1.0_f32, text());
    for w in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        w.corner_radius = egui::CornerRadius::ZERO;
        w.expansion = 1.0;
    }
    ctx.set_visuals(visuals);
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 7.0);
    style.spacing.button_padding = egui::vec2(11.0, 6.0);
    style.spacing.interact_size.y = 30.0;
    style.spacing.slider_width = 190.0;
    style.spacing.scroll.bar_width = 10.0;
    style.spacing.scroll.floating = false;
    style.animation_time = if anim_tabs_on() { 0.18 } else { 0.0 };
    style.text_styles.insert(
        egui::TextStyle::Heading,
        egui::FontId::proportional(20.0),
    );
    style
        .text_styles
        .insert(egui::TextStyle::Body, egui::FontId::proportional(13.0));
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::proportional(13.0));
    style
        .text_styles
        .insert(egui::TextStyle::Small, egui::FontId::proportional(11.0));
    style
        .text_styles
        .insert(egui::TextStyle::Monospace, egui::FontId::monospace(12.0));
    ctx.set_style(style);
}

/// Wrap do playhead no loop da timeline: devolve a posição dentro
/// de [0, total) carregando o overshoot e quantas voltas completas
/// passaram (o offset de tempo dos efeitos soma total * voltas).
fn loop_wrap(playhead: f64, total: f64) -> (f64, u64) {
    if total <= 0.0 || playhead < total {
        return (playhead.max(0.0), 0);
    }
    let loops = (playhead / total).floor() as u64;
    (playhead - total * loops as f64, loops.max(1))
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(pos) = args.iter().position(|a| a == "--probe") {
        let path = PathBuf::from(&args[pos + 1]);
        match media::probe(&path) {
            Ok(info) => println!("{info:?}"),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    if let Some(pos) = args.iter().position(|a| a == "--cover3d") {
        // --cover3d frente.png verso.png saida.mp4 [duracao] [voltas] [ir-e-voltar [angulo]]
        let ping_pong = args.get(pos + 6).map(|v| v == "ir-e-voltar").unwrap_or(false);
        let opts = Cover3dOpts {
            front: PathBuf::from(&args[pos + 1]),
            back: PathBuf::from(&args[pos + 2]),
            spine: None,
            duration: args.get(pos + 4).and_then(|v| v.parse().ok()).unwrap_or(10.0),
            spins: args.get(pos + 5).and_then(|v| v.parse().ok()).unwrap_or(5.0),
            ping_pong,
            swing_deg: args.get(pos + 7).and_then(|v| v.parse().ok()).unwrap_or(40.0),
            cover_frac: 0.72,
        };
        let (tx, rx) = std::sync::mpsc::channel();
        media::spawn_cover3d(opts, tx);
        let dest = PathBuf::from(&args[pos + 3]);
        while let Ok(msg) = rx.recv() {
            if let CoverMsg::Done(result) = msg {
                match result {
                    Ok(path) => {
                        std::fs::copy(&path, &dest).unwrap();
                        println!("capa 3D gerada em {}", dest.display());
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        std::process::exit(1);
                    }
                }
                break;
            }
        }
        return Ok(());
    }
    if let Some(pos) = args.iter().position(|a| a == "--cd3d") {
        // --cd3d capa.png saida.webm [duracao] [voltas] [inclinacao_vertical] [inclinacao_horizontal] [ir-e-voltar [angulo]]
        let ping_pong = args.get(pos + 7).map(|v| v == "ir-e-voltar").unwrap_or(false);
        let opts = Cd3dOpts {
            front: PathBuf::from(&args[pos + 1]),
            back: None,
            spine: None,
            duration: args.get(pos + 3).and_then(|v| v.parse().ok()).unwrap_or(10.0),
            spins: args.get(pos + 4).and_then(|v| v.parse().ok()).unwrap_or(5.0),
            ping_pong,
            swing_deg: args.get(pos + 8).and_then(|v| v.parse().ok()).unwrap_or(40.0),
            cover_frac: 0.72,
            tilt_v_deg: args.get(pos + 5).and_then(|v| v.parse().ok()).unwrap_or(18.0),
            tilt_h_deg: args.get(pos + 6).and_then(|v| v.parse().ok()).unwrap_or(8.0),
            transparent_bg: true,
        };
        let (tx, rx) = std::sync::mpsc::channel();
        media::spawn_cd3d(opts, tx);
        let dest = PathBuf::from(&args[pos + 2]);
        while let Ok(msg) = rx.recv() {
            if let CoverMsg::Done(result) = msg {
                match result {
                    Ok(path) => {
                        std::fs::copy(&path, &dest).unwrap();
                        println!("CD 3D gerado em {}", dest.display());
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        std::process::exit(1);
                    }
                }
                break;
            }
        }
        return Ok(());
    }
    if let Some(pos) = args.iter().position(|a| a == "--disco") {
        // --disco capa.png saida.webm [duracao] [voltas] [vinil|cd] [chroma]
        let kind = if args.get(pos + 5).map(|v| v == "cd").unwrap_or(false) {
            effects::DiscKind::Cd
        } else {
            effects::DiscKind::Vinyl
        };
        let opts = DiscOpts {
            cover: PathBuf::from(&args[pos + 1]),
            duration: args.get(pos + 3).and_then(|v| v.parse().ok()).unwrap_or(10.0),
            spins: args.get(pos + 4).and_then(|v| v.parse().ok()).unwrap_or(5.0),
            cover_frac: 0.60,
            kind,
            label_use_cover: true,
            label_color: [120, 40, 180],
            chroma_green: args.get(pos + 6).map(|v| v == "chroma").unwrap_or(false),
        };
        let (tx, rx) = std::sync::mpsc::channel();
        media::spawn_disc(opts, tx);
        let dest = PathBuf::from(&args[pos + 2]);
        while let Ok(msg) = rx.recv() {
            if let CoverMsg::Done(result) = msg {
                match result {
                    Ok(path) => {
                        std::fs::copy(&path, &dest).unwrap();
                        println!("disco na capa gerado em {}", dest.display());
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        std::process::exit(1);
                    }
                }
                break;
            }
        }
        return Ok(());
    }
    if let Some(pos) = args.iter().position(|a| a == "--render") {
        // --render projeto.json saida.mp4 [resolução:
        // 4k|1080p|720p|480p|360p|240p|144p|32bits] [qualidade:
        // cinema|alta|media|baixa|superlow + nomes antigos]
        let project: Project =
            serde_json::from_str(&std::fs::read_to_string(&args[pos + 1]).unwrap()).unwrap();
        let out_path = PathBuf::from(&args[pos + 2]);
        let format = match out_path.extension().and_then(|e| e.to_str()).unwrap_or("mp4") {
            "webm" => ExportFormat::WebM,
            "gif" => ExportFormat::Gif,
            "mp3" => ExportFormat::Mp3,
            _ => ExportFormat::Mp4,
        };
        // qualidade explícita manda; "144p" sozinho continua
        // valendo como a qualidade extrema antiga, mas não
        // rouba o lugar de um "media" ao lado dele
        let quality = args
            .iter()
            .skip(pos + 3)
            .find_map(|s| match s.to_lowercase().as_str() {
                "cinema" => Some(4),
                "alta" => Some(0),
                "media" | "média" | "normal" => Some(1),
                "baixa" | "leve" => Some(2),
                "superlow" | "super-low-res" | "super_low_res" => Some(8),
                "youtube" => Some(5),
                "reels" | "tiktok" => Some(6),
                "whatsapp" | "zap" => Some(7),
                _ => None,
            })
            .or_else(|| {
                args.iter().skip(pos + 3).find_map(|s| match s.as_str() {
                    "144p" | "2007" => Some(8),
                    _ => None,
                })
            })
            .unwrap_or(1);
        let resolution = args
            .iter()
            .skip(pos + 3)
            .find_map(|s| match s.to_lowercase().as_str() {
                "4k" | "2160p" => Some(0),
                "1080p" | "1080" => Some(1),
                "720p" | "720" => Some(2),
                "480p" | "480" => Some(3),
                "360p" | "360" => Some(4),
                "240p" | "240" => Some(5),
                "144p" | "144" => Some(6),
                "32bits" | "32" => Some(7),
                _ => None,
            })
            .unwrap_or(1);
        let opts = ExportOpts {
            output: out_path,
            format,
            resolution,
            fps: 30,
            crf: export_crf(quality),
            quality,
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let cancel = AtomicBool::new(false);
        let printer = std::thread::spawn(move || {
            while let Ok(msg) = rx.recv() {
                if let ExportMsg::Progress { done, total } = msg {
                    eprint!("\r{done}/{total}");
                }
            }
        });
        let result = render::export(&project, &opts, &tx, &cancel);
        drop(tx);
        let _ = printer.join();
        match result {
            Ok(p) => println!("\nexportado: {}", p.display()),
            Err(e) => {
                eprintln!("\n{e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    if let Some(pos) = args.iter().position(|a| a == "--demo-frame") {
        // --demo-frame saida.ppm [preset]
        let preset_idx: usize = args.get(pos + 2).and_then(|s| s.parse().ok()).unwrap_or(0);
        let mut frame = effects::demo_frame(960, 540, 1.35);
        let fx: Vec<EffectInstance> = presets()[preset_idx]
            .effects
            .iter()
            .map(|(k, i)| EffectInstance::new(*k, *i))
            .collect();
        effects::apply_effects(&mut frame, &fx, 1.35, &mut effects::FxState::default());
        let mut out = format!("P6\n{} {}\n255\n", frame.w, frame.h).into_bytes();
        for px in frame.data.chunks(4) {
            out.extend_from_slice(&px[..3]);
        }
        std::fs::write(&args[pos + 1], out).unwrap();
        return Ok(());
    }

    let initial_files: Vec<PathBuf> =
        args.iter().filter(|a| !a.starts_with('-')).map(PathBuf::from).collect();
    let options = eframe::NativeOptions {
        // GPU compõe interface e prévia (wgpu), sem pesar: os
        // efeitos continuam leves na prévia em resolução menor
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([1080.0, 680.0])
            .with_title(format!("cybergrunge video v{}", update::fmt_version(update::APP_VERSION)))
            .with_drag_and_drop(true)
            .with_decorations(false),
        ..Default::default()
    };
    eframe::run_native(
        "cybergrunge video",
        options,
        Box::new(move |cc| {
            let zoom = load_prefs();
            style(&cc.egui_ctx);
            cc.egui_ctx.set_zoom_factor(zoom);
            Ok(Box::new(App::new(initial_files)))
        }),
    )
}

#[cfg(test)]
mod prefs_tests {
    use super::{
        anim_effective, autosave_open_decision, clamp_ui_zoom, ease_out, fit_window_size,
        forced_theme_for_line, loop_wrap, on_accent_for, palette_for, slide_width,
        collect_media_files, default_keybind, update_check_due, grid_step, keybind_conflict, sanitize_import_name, snap_blade_time, snap_blade_time_on, snap_to_grid, tl_clamp_offset, tl_fit_zoom, tl_pan_offset, tl_scale_track_heights, tl_wheel_action, tl_zoom_at_cursor, tl_zoom_selection, zoom_after, AutosaveOpen, KeyBind, Prefs, TimelineGeom, TlWheel, THEME_ACCENTS, THEME_NAMES,
    };
    use crate::model::{Clip, MediaKind, Project};
    use std::time::Duration;

    #[test]
    fn drop_pasta_nome_e_posicao_na_timeline() {
        // nome vindo do navegador sem caminho vira nome seguro
        assert_eq!(sanitize_import_name("video.mp4"), "video.mp4");
        assert_eq!(sanitize_import_name("../../video:final?.mp4"), "video_final_.mp4");
        assert_eq!(sanitize_import_name(""), "arquivo");
        // pasta solta: só mídia conhecida, maiúscula entra, ordenado
        let dir = std::env::temp_dir().join("cgv-drop-pasta-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        for name in ["b.MP3", "a.mp4", "leia.txt", "sub/c.WAV"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let found: Vec<String> = collect_media_files(&dir, 3)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(found, vec!["a.mp4", "b.MP3", "c.WAV"]);
        let _ = std::fs::remove_dir_all(&dir);
        // posição do drop: dentro da timeline dá tempo+trilha,
        // fora dela é None (vai pro fim, previsível)
        let geom = TimelineGeom {
            visible: egui::Rect::from_min_max(egui::pos2(0.0, 600.0), egui::pos2(1000.0, 800.0)),
            origin: egui::pos2(0.0, 600.0),
            pad: 68.0,
            zoom: 60.0,
            lanes: vec![(26.0, 24.0, 2), (52.0, 24.0, 1), (78.0, 62.0, 0), (142.0, 30.0, 3)],
        };
        let (t, track) = geom.at(egui::pos2(68.0 + 120.0, 600.0 + 90.0)).unwrap();
        assert!((t - 2.0).abs() < 0.001 && track == 0);
        let (_, track) = geom.at(egui::pos2(200.0, 600.0 + 60.0)).unwrap();
        assert_eq!(track, 1); // V2
        assert!(geom.at(egui::pos2(200.0, 300.0)).is_none());
    }

    #[test]
    fn prefs_antigas_sem_painel_recolhido_abrem_expandidas() {
        // .cgv-prefs.json de antes desta mudança: sem o campo novo,
        // o painel tem que abrir expandido, como sempre foi.
        let old = r#"{"theme":5,"accent_rgb":11032055,"zoom":1.25}"#;
        let prefs: Prefs = serde_json::from_str(old).unwrap();
        assert!(!prefs.right_collapsed);
        assert!(!prefs.left_collapsed);
        assert!(!prefs.overlap_mode); // padrão Encaixar
        assert!(prefs.export_sound);
        assert!(prefs.animations);
        assert!(prefs.anim_window && prefs.anim_click);
        assert!(prefs.anim_sidebar && prefs.anim_tabs);
        assert_eq!(prefs.export_quality, 1);
        assert_eq!(prefs.export_resolution, 1); // 1080p, o HD de antes
        assert!(prefs.autosave_auto_open); // padrão ligado (0.40)
        assert!(prefs.notifications); // toast ligado por padrão
        assert_eq!(prefs.theme, 5);
    }

    #[test]
    fn painel_recolhido_sobrevive_ao_roundtrip_das_prefs() {
        let prefs = Prefs { right_collapsed: true, ..Prefs::default() };
        let text = serde_json::to_string(&prefs).unwrap();
        let back: Prefs = serde_json::from_str(&text).unwrap();
        assert!(back.right_collapsed);
    }

    #[test]
    fn painel_esquerdo_recolhido_sobrevive_ao_roundtrip() {
        let prefs = Prefs { left_collapsed: true, ..Prefs::default() };
        let text = serde_json::to_string(&prefs).unwrap();
        let back: Prefs = serde_json::from_str(&text).unwrap();
        assert!(back.left_collapsed);
    }

    #[test]
    fn lateral_esquerda_recolhida_nunca_esconde_rail_nem_botao() {
        // recolhido: faixa larga o bastante pro botão ">>" (42px)
        // caber inteiro com a margem de 4 de cada lado
        assert!(super::LEFT_COLLAPSED_WIDTH >= 42.0 + 8.0);
        assert_eq!(super::left_panel_target_width(true, 252.0), super::LEFT_COLLAPSED_WIDTH);
        // expandido: largura do usuário, limitada à faixa sã
        assert_eq!(super::left_panel_target_width(false, 252.0), 252.0);
        assert_eq!(super::left_panel_target_width(false, 10.0), super::LEFT_PANEL_MIN);
        assert_eq!(super::left_panel_target_width(false, 9999.0), 520.0);
        // mínimos novos bem menores que os antigos (180/260)
        assert!(super::LEFT_PANEL_MIN < 180.0);
        assert!(super::RIGHT_PANEL_MIN < 260.0);
        assert_eq!(super::right_panel_target_width(true, 320.0), 36.0);
        assert_eq!(super::right_panel_target_width(false, 320.0), 320.0);
        assert_eq!(super::right_panel_target_width(false, 10.0), super::RIGHT_PANEL_MIN);
        assert_eq!(super::right_panel_target_width(false, 9999.0), 600.0);
        // expandido no mínimo mostra conteúdo (não cai na faixa fina)
        assert!(super::LEFT_PANEL_MIN > super::LEFT_COLLAPSED_WIDTH + 8.0);
        assert!(super::RIGHT_PANEL_MIN > 80.0);
        // rail sempre visível e mais largo que os botões (70px)
        assert!(super::RAIL_WIDTH >= 70.0 + 12.0);
    }

    #[test]
    fn modo_overlapar_sobrevive_e_encaixar_nao_aumenta_overlap() {
        let prefs = Prefs { overlap_mode: true, ..Prefs::default() };
        let text = serde_json::to_string(&prefs).unwrap();
        let back: Prefs = serde_json::from_str(&text).unwrap();
        assert!(back.overlap_mode);
        // Encaixar: nunca passa do overlap original
        assert_eq!(super::overlap_allowed(false, 0.0, 2.0), 0.0);
        assert_eq!(super::overlap_allowed(false, 1.0, 2.0), 1.0);
        assert_eq!(super::overlap_allowed(false, 1.0, 0.5), 0.5);
        // Overlapar: aceita o pedido
        assert_eq!(super::overlap_allowed(true, 0.0, 2.0), 2.0);
    }

    #[test]
    fn som_de_exportacao_desligado_sobrevive_ao_roundtrip() {
        let prefs = Prefs { export_sound: false, ..Prefs::default() };
        let text = serde_json::to_string(&prefs).unwrap();
        let back: Prefs = serde_json::from_str(&text).unwrap();
        assert!(!back.export_sound);
    }

    #[test]
    fn animacoes_desligadas_sobrevivem_ao_roundtrip() {
        let prefs = Prefs { animations: false, ..Prefs::default() };
        let text = serde_json::to_string(&prefs).unwrap();
        let back: Prefs = serde_json::from_str(&text).unwrap();
        assert!(!back.animations);
    }

    #[test]
    fn qualidades_da_janela_sao_so_cinco_e_prefs_antigas_migram() {
        let names: Vec<&str> = super::EXPORT_QUALITY_OPTIONS.iter().map(|(n, _, _)| *n).collect();
        assert_eq!(names, ["Cinema", "Alta", "Média", "Baixa", "Super Low Res"]);
        assert_eq!(super::migrate_export_quality(4), 4); // Cinema
        assert_eq!(super::migrate_export_quality(0), 0); // Alta
        assert_eq!(super::migrate_export_quality(1), 1); // Normal -> Média
        assert_eq!(super::migrate_export_quality(2), 2); // Leve -> Baixa
        assert_eq!(super::migrate_export_quality(3), 8); // 2007 -> Super Low Res
        assert_eq!(super::migrate_export_quality(8), 8); // 144p -> Super Low Res
        assert_eq!(super::migrate_export_quality(5), 0); // YouTube -> Alta
        assert_eq!(super::migrate_export_quality(6), 0); // Reels -> Alta
        assert_eq!(super::migrate_export_quality(7), 2); // WhatsApp -> Baixa
        assert_eq!(super::migrate_export_quality(99), 1);
        let prefs = Prefs { export_quality: 8, export_resolution: 7, ..Prefs::default() };
        let back: Prefs = serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
        assert_eq!(back.export_quality, 8);
        assert_eq!(back.export_resolution, 7);
        assert_eq!(super::export_crf(8), 46);
    }

    #[test]
    fn fast_export_tem_preset_pronto_pra_cada_destino() {
        let (label, format, res, quality, fps, _) = super::fast_export_preset("whatsapp").unwrap();
        assert_eq!(label, "WhatsApp");
        assert!(format.is_none());
        assert_eq!((res, quality, fps), (3, 7, 30)); // 480p, arquivo pequeno
        let (_, format, res, quality, _, _) = super::fast_export_preset("x").unwrap();
        assert!(format.is_none());
        assert_eq!((res, quality), (2, 1)); // 720p, Média
        for kind in ["stories", "tiktok"] {
            let (_, format, res, _, fps, _) = super::fast_export_preset(kind).unwrap();
            assert_eq!(format, Some(super::CanvasFormat::Vertical));
            assert_eq!(res, 1); // 1080p = 1080x1920 no vertical
            assert_eq!(fps, 30);
        }
        assert!(super::fast_export_preset("nada").is_none());
    }

    #[test]
    fn autosave_auto_open_decide_abrir_direto_ou_perguntar() {
        // ligado + autosave recuperado: abre direto, sem janela
        assert_eq!(
            autosave_open_decision(true, true),
            AutosaveOpen::OpenDirect
        );
        // desligado (padrão) + autosave: pergunta Restaurar/Descartar
        assert_eq!(autosave_open_decision(false, true), AutosaveOpen::Ask);
        // sem autosave: nada acontece, ligado ou não
        assert_eq!(
            autosave_open_decision(true, false),
            AutosaveOpen::Nothing
        );
        assert_eq!(
            autosave_open_decision(false, false),
            AutosaveOpen::Nothing
        );
    }

    #[test]
    fn autosave_auto_open_ligado_sobrevive_ao_roundtrip() {
        let prefs = Prefs { autosave_auto_open: true, ..Prefs::default() };
        let text = serde_json::to_string(&prefs).unwrap();
        let back: Prefs = serde_json::from_str(&text).unwrap();
        assert!(back.autosave_auto_open);
        // padrão ligado; quem desligou continua desligado
        assert!(Prefs::default().autosave_auto_open);
        let off: Prefs = serde_json::from_str(r#"{"autosave_auto_open":false}"#).unwrap();
        assert!(!off.autosave_auto_open);
        let sem_campo: Prefs = serde_json::from_str("{}").unwrap();
        assert!(sem_campo.autosave_auto_open);
    }

    #[test]
    fn todos_os_temas_tem_contraste_legivel() {
        fn lum(v: u32) -> f32 {
            let f = |c: u32| {
                let c = c as f32 / 255.0;
                if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * f((v >> 16) & 0xFF)
                + 0.7152 * f((v >> 8) & 0xFF)
                + 0.0722 * f(v & 0xFF)
        }
        fn ratio(a: u32, b: u32) -> f32 {
            let (hi, lo) = if lum(a) > lum(b) {
                (lum(a), lum(b))
            } else {
                (lum(b), lum(a))
            };
            (hi + 0.05) / (lo + 0.05)
        }
        assert_eq!(THEME_NAMES.len(), 22);
        for i in 0..22u8 {
            let p = palette_for(i);
            let (bg, panel, _p2, _border, text_c, muted_c, accent_light, _lav) =
                (p[0], p[1], p[2], p[3], p[4], p[5], p[6], p[7]);
            assert!(
                ratio(text_c, panel) > 4.5,
                "{} texto/painel {:.2}",
                THEME_NAMES[i as usize],
                ratio(text_c, panel)
            );
            assert!(
                ratio(text_c, bg) > 4.5,
                "{} texto/fundo {:.2}",
                THEME_NAMES[i as usize],
                ratio(text_c, bg)
            );
            assert!(
                ratio(muted_c, panel) > 3.0,
                "{} muted/painel {:.2}",
                THEME_NAMES[i as usize],
                ratio(muted_c, panel)
            );
            assert!(
                ratio(accent_light, panel) > 3.0,
                "{} accent_light/painel {:.2}",
                THEME_NAMES[i as usize],
                ratio(accent_light, panel)
            );
            // texto sobre o accent do tema (seleção/aba ativa)
            let accent = THEME_ACCENTS[i as usize];
            let fg = on_accent_for(egui::Color32::from_rgb(
                (accent >> 16) as u8,
                (accent >> 8) as u8,
                accent as u8,
            ));
            let fg_rgb = ((fg.r() as u32) << 16) | ((fg.g() as u32) << 8) | fg.b() as u32;
            assert!(
                ratio(fg_rgb, accent) > 3.0,
                "{} on_accent/accent {:.2}",
                THEME_NAMES[i as usize],
                ratio(fg_rgb, accent)
            );
        }
        // os cinco novos têm identidade própria (fundos distintos)
        let bgs: Vec<u32> = (7..12u8).map(|i| palette_for(i)[0]).collect();
        for a in 0..bgs.len() {
            for b in a + 1..bgs.len() {
                assert_ne!(bgs[a], bgs[b]);
            }
        }
    }

    #[test]
    fn toggles_de_animacao_por_tipo_sobrevivem_ao_roundtrip() {
        let prefs = Prefs {
            anim_click: false,
            anim_sidebar: false,
            ..Prefs::default()
        };
        let text = serde_json::to_string(&prefs).unwrap();
        let back: Prefs = serde_json::from_str(&text).unwrap();
        assert!(!back.anim_click && !back.anim_sidebar);
        assert!(back.anim_window && back.anim_tabs && back.animations);
        // mestre desligado desliga tudo; tipo desligado, só ele
        assert!(anim_effective(true, true));
        assert!(!anim_effective(true, false));
        assert!(!anim_effective(false, true));
        assert!(!anim_effective(false, false));
    }

    #[test]
    fn deslize_de_largura_e_suave_e_chega_no_alvo() {
        assert_eq!(slide_width(36.0, 320.0, 0.0), 36.0);
        assert_eq!(slide_width(36.0, 320.0, 1.0), 320.0);
        let mid = slide_width(36.0, 320.0, 0.5);
        assert!(mid > 36.0 && mid < 320.0, "mid={mid}");
        // recolher também desliza de volta
        assert_eq!(slide_width(320.0, 36.0, 1.0), 36.0);
        assert_eq!(ease_out(0.0), 0.0);
        assert_eq!(ease_out(1.0), 1.0);
        assert_eq!(ease_out(2.0), 1.0);
    }

    #[test]
    fn temas_antigos_referenciam_a_era_sem_quebrar_prefs() {
        // índices iguais aos de sempre (tema salvo continua o mesmo)
        assert_eq!(THEME_NAMES[0], "Violetcut Roxo");
        assert_eq!(THEME_NAMES[1], "Eyesync Claro");
        assert_eq!(THEME_NAMES[5], "Violetcut Profundo");
        assert_eq!(THEME_NAMES[10], "Interlude Vinho");
        assert_eq!(THEME_NAMES[12], "Keylight");
        // todo tema antigo diz a era; nada de Textlude
        for name in &THEME_NAMES[..12] {
            assert!(
                name.starts_with("Eyesync ")
                    || name.starts_with("Violetcut ")
                    || name.starts_with("Interlude "),
                "{name}"
            );
            assert!(!name.contains("Textlude"), "{name}");
        }
        // prefs antigas (só índice) abrem no mesmo tema
        let back: Prefs = serde_json::from_str(r#"{"theme":10}"#).unwrap();
        assert_eq!(back.theme, 10);
        assert_eq!(THEME_NAMES[back.theme as usize], "Interlude Vinho");
        // microfone/saída escolhidos sobrevivem; ausentes = padrão
        let prefs = Prefs {
            mic_device: "Mic USB".into(),
            audio_output: "Fone".into(),
            ..Prefs::default()
        };
        let back: Prefs =
            serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
        assert_eq!(back.mic_device, "Mic USB");
        assert_eq!(back.audio_output, "Fone");
        let back: Prefs = serde_json::from_str("{}").unwrap();
        assert!(back.mic_device.is_empty() && back.audio_output.is_empty());
    }

    #[test]
    fn linha_nova_forca_tema_da_atualizacao() {
        // Violetcut -> Interlude: força o tema Interlude (índice 10)
        assert_eq!(
            forced_theme_for_line(Some("Violetcut"), Some((0, 37, 9)), "Interlude", (0, 38, 0)),
            Some(10)
        );
        // legado sem nome guardado: meio da versão subiu, força
        assert_eq!(
            forced_theme_for_line(None, Some((0, 37, 9)), "Interlude", (0, 38, 1)),
            Some(10)
        );
        // correção na mesma linha não força
        assert_eq!(
            forced_theme_for_line(Some("Interlude"), Some((0, 38, 0)), "Interlude", (0, 38, 1)),
            None
        );
        assert_eq!(
            forced_theme_for_line(None, Some((0, 38, 0)), "Interlude", (0, 38, 1)),
            None
        );
        // primeira instalação não força
        assert_eq!(forced_theme_for_line(None, None, "Interlude", (0, 38, 0)), None);
        // Keylight -> Cozygrade: força o tema Cozygrade (índice 17)
        assert_eq!(
            forced_theme_for_line(Some("Keylight"), Some((0, 39, 13)), "Cozygrade", (0, 40, 0)),
            Some(17)
        );
        assert_eq!(THEME_NAMES[17], "Cozygrade");
        // linha nova sem tema com esse nome mantém o atual
        assert_eq!(
            forced_theme_for_line(Some("Interlude"), Some((0, 38, 1)), "SemTema", (0, 39, 0)),
            None
        );
    }

    #[test]
    fn janela_sempre_cabe_na_tela() {
        // tela grande: tamanho desejado
        assert_eq!(
            fit_window_size(egui::vec2(1440.0, 900.0), egui::vec2(880.0, 620.0)),
            egui::vec2(880.0, 620.0)
        );
        // tela menor que a janela: encolhe com margem de 24 por lado
        let s = fit_window_size(egui::vec2(800.0, 500.0), egui::vec2(880.0, 620.0));
        assert_eq!(s, egui::vec2(752.0, 452.0));
        assert!(s.x <= 800.0 - 48.0 && s.y <= 500.0 - 48.0);
        // tela bem pequena continua cabendo
        let s = fit_window_size(egui::vec2(360.0, 300.0), egui::vec2(680.0, 560.0));
        assert!(s.x < 360.0 && s.y < 300.0, "{s:?}");
    }

    #[test]
    fn zoom_da_interface_clampa_e_acumula_delta() {
        assert_eq!(clamp_ui_zoom(0.2), 0.6);
        assert_eq!(clamp_ui_zoom(3.0), 1.8);
        assert_eq!(clamp_ui_zoom(f32::NAN), 1.0);
        // Ctrl+scroll: deltas multiplicativos pequenos acumulam
        let mut z = 1.0;
        for _ in 0..10 {
            z = zoom_after(z, 1.02);
        }
        assert!((z - 1.219).abs() < 0.01, "z={z}");
        assert_eq!(zoom_after(1.8, 1.5), 1.8);
        assert_eq!(zoom_after(0.6, 0.5), 0.6);
        assert_eq!(zoom_after(1.0, 1.0), 1.0);
    }

    #[test]
    fn loop_carrega_overshoot_e_conta_voltas() {
        let (t, loops) = loop_wrap(6.03, 6.0);
        assert!((t - 0.03).abs() < 1e-9 && loops == 1);
        let (t, loops) = loop_wrap(13.5, 6.0);
        assert!((t - 1.5).abs() < 1e-9 && loops == 2);
        let (t, loops) = loop_wrap(3.0, 6.0);
        assert_eq!((t, loops), (3.0, 0));
        // fase do efeito contínua: t + total*voltas não salta
        let (t, loops) = loop_wrap(6.03, 6.0);
        assert!((t + 6.0 * loops as f64 - 6.03).abs() < 1e-9);
    }

    #[test]
    fn texto_sobre_accent_tem_contraste() {
        // accents oferecidos nas Configurações + padrão
        fn lum(c: egui::Color32) -> f32 {
            let f = |v: u8| {
                let v = v as f32 / 255.0;
                if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
        }
        for rgb in [0xA855F7u32, 0xFF2EA6, 0x22D3EE, 0x4AFF8C, 0xFACC15] {
            let bg = egui::Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
            let fg = on_accent_for(bg);
            let (hi, lo) = if lum(fg) > lum(bg) { (lum(fg), lum(bg)) } else { (lum(bg), lum(fg)) };
            let ratio = (hi + 0.05) / (lo + 0.05);
            assert!(ratio > 3.0, "accent {rgb:06X} contraste {ratio:.2}");
            assert_ne!(fg, bg);
        }
    }

    #[test]
    fn lamina_gruda_no_playhead_batida_e_borda() {
        let mut project = Project::default();
        let mut c = Clip::new(1, std::path::PathBuf::from("a.mp4"), MediaKind::Video, 6.0, 1920, 1080, true);
        c.source_duration = 6.0;
        c.out_sec = 6.0;
        c.track = 1;
        c.start_time = 10.0;
        project.clips.push(c);
        // zoom 40 px/s -> tolerância 9px = 0,225s
        let (t, snapped) = snap_blade_time(&project, 4.0, &[], 4.1, 40.0);
        assert!(snapped && (t - 4.0).abs() < 0.001);
        let (t, snapped) = snap_blade_time(&project, 4.0, &[7.5], 7.4, 40.0);
        assert!(snapped && (t - 7.5).abs() < 0.001);
        let (t, snapped) = snap_blade_time(&project, 4.0, &[], 15.9, 40.0);
        assert!(snapped && (t - 16.0).abs() < 0.001);
        let (t, snapped) = snap_blade_time(&project, 4.0, &[], 5.0, 40.0);
        assert!(!snapped && (t - 5.0).abs() < 0.001);
        // grade de BPM: 120 BPM = beat de 0,5s, compasso de 2s
        assert!((grid_step(120.0, 1) - 0.5).abs() < 0.001);
        assert!((grid_step(120.0, 0) - 2.0).abs() < 0.001);
        assert!((snap_to_grid(5.1, 120.0, 1) - 5.0).abs() < 0.001);
        // lâmina gruda na grade quando ativa
        let (t, snapped) =
            snap_blade_time_on(&project, 4.0, &[], 5.1, 40.0, true, Some((120.0, 1)));
        assert!(snapped && (t - 5.0).abs() < 0.001);
        // prefs antigas: grade desligada, 120 BPM, beat
        let prefs: Prefs = serde_json::from_str("{}").unwrap();
        assert!(!prefs.grid_on && (prefs.grid_bpm - 120.0).abs() < 0.001 && prefs.grid_div == 1);
    }
    #[test]
    fn navegacao_timeline_fl() {
        // mapa da roda: sozinha trilhas, Shift tempo, Alt/Ctrl
        // zoom no cursor, Ctrl+Alt/Ctrl+Shift zoom vertical
        assert_eq!(tl_wheel_action(false, false, false), TlWheel::ScrollVertical);
        assert_eq!(tl_wheel_action(false, false, true), TlWheel::ScrollHorizontal);
        assert_eq!(tl_wheel_action(false, true, false), TlWheel::ZoomHorizontal);
        assert_eq!(tl_wheel_action(true, false, false), TlWheel::ZoomHorizontal);
        assert_eq!(tl_wheel_action(true, true, false), TlWheel::ZoomVertical);
        assert_eq!(tl_wheel_action(true, false, true), TlWheel::ZoomVertical);
        // zoom centrado: tempo sob o cursor não sai do lugar
        let (zoom, offset) = tl_zoom_at_cursor(60.0, 2.0, 100.0, 368.0, 68.0);
        assert!((zoom - 120.0).abs() < 0.001);
        let t_before = (100.0 + 368.0 - 68.0) / 60.0;
        let t_after = (offset + 368.0 - 68.0) / zoom;
        assert!((t_before - t_after).abs() < 0.001);
        // zoom preso nos limites, offset nunca negativo
        let (zoom, offset) = tl_zoom_at_cursor(200.0, 4.0, 0.0, 100.0, 68.0);
        assert_eq!(zoom, 240.0);
        assert!(offset >= 0.0);
        // pan com botão do meio: arrastar pra esquerda anda o tempo
        let off = tl_pan_offset(
            egui::vec2(100.0, 50.0),
            egui::pos2(500.0, 300.0),
            egui::pos2(400.0, 260.0),
        );
        assert_eq!(off, egui::vec2(200.0, 90.0));
        // offset preso no conteúdo
        let off = tl_clamp_offset(
            egui::vec2(9999.0, -5.0),
            egui::vec2(2000.0, 400.0),
            egui::vec2(1000.0, 300.0),
        );
        assert_eq!(off, egui::vec2(1000.0, 0.0));
        // zoom por seleção enche a área útil
        let (zoom, offset) = tl_zoom_selection(1068.0, 68.0, 10.0, 20.0);
        assert!((zoom - 100.0).abs() < 0.001);
        assert!((offset - 1000.0).abs() < 0.001);
        // zoom vertical escala trilhas com clamp
        let (heights, ratio) = tl_scale_track_heights([24.0, 24.0, 24.0, 24.0, 62.0, 30.0, 24.0, 24.0, 24.0, 24.0], 2.0);
        assert_eq!(heights[4], 124.0);
        assert!((ratio - 2.0).abs() < 0.001);
        let (heights, _) = tl_scale_track_heights([160.0; 10], 2.0);
        assert!(heights.iter().all(|h| *h == 160.0));
        // ajustar enquadra projeto longo inteiro (10min, 1h, 4h)
        for total in [600.0, 3600.0, 14400.0] {
            let z = tl_fit_zoom(1000.0, 68.0, total);
            assert!(68.0 + total as f32 * z <= 1000.0, "total {total} zoom {z} não coube");
        }
        // zoom out na roda também desce abaixo dos antigos 8 px/s
        let (z, _) = tl_zoom_at_cursor(8.0, 0.01, 0.0, 500.0, 68.0);
        assert!(z < 8.0);
    }

    #[test]
    fn atalhos_padrao_fl_e_conflito() {
        // ferramentas FL: P B C D E S T Y Z
        for (id, key) in [
            ("tool_draw", "P"), ("tool_paint", "B"), ("tool_slice", "C"),
            ("tool_delete", "D"), ("tool_select", "E"), ("tool_slip", "S"),
            ("tool_mute", "T"), ("tool_playback", "Y"), ("tool_zoom", "Z"),
        ] {
            assert_eq!(default_keybind(id).unwrap().key, key, "{id}");
        }
        // Ctrl+B duplica (FL); barra esquerda foi pra Ctrl+Shift+B
        assert_eq!(default_keybind("duplicate_right").unwrap().label(), "Ctrl+B");
        assert_eq!(default_keybind("left_panel").unwrap().label(), "Ctrl+Shift+B");
        assert_eq!(default_keybind("play_stop").unwrap().label(), "Espaço");
        assert_eq!(default_keybind("snap_toggle").unwrap().key, "Backspace");
        // conflito: tentar pôr Cortar no S bate com Slip
        let binds: Vec<(String, KeyBind)> = Vec::new();
        let s_key = KeyBind::new(false, false, false, "S");
        assert!(keybind_conflict(&binds, "tool_slice", &s_key).is_some());
        let f_key = KeyBind::new(false, false, false, "F");
        assert!(keybind_conflict(&binds, "tool_slice", &f_key).is_none());
        // prefs antigas sem atalhos = padrão FL; trocado sobrevive
        let prefs: Prefs = serde_json::from_str("{}").unwrap();
        assert!(prefs.keybinds.is_empty());
        let mut prefs = Prefs::default();
        prefs.keybinds.push(("tool_slice".into(), f_key));
        let text = serde_json::to_string(&prefs).unwrap();
        let back: Prefs = serde_json::from_str(&text).unwrap();
        assert_eq!(back.keybinds[0].1.key, "F");
    }

    #[test]
    fn checagem_periodica_de_atualizacao() {
        assert!(!update_check_due(Duration::from_secs(0)));
        assert!(!update_check_due(Duration::from_secs(29 * 60)));
        assert!(update_check_due(Duration::from_secs(30 * 60)));
        assert!(update_check_due(Duration::from_secs(2 * 60 * 60)));
    }
}
