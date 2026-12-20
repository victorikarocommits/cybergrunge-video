//! Modelo do projeto: clipes (vídeo/imagem/GIF/áudio), timeline,
//! efeitos empilháveis e presets. Sem UI aqui.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum CanvasFormat {
    Wide,
    Vertical,
    SpotifyCanvas,
    Square,
    Portrait,
}

impl CanvasFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::Wide => "16:9 YouTube",
            Self::Vertical => "9:16 Reels/TikTok",
            Self::SpotifyCanvas => "Spotify Canvas 1080×1920",
            Self::Square => "1:1 Quadrado",
            Self::Portrait => "4:5 Feed",
        }
    }
    pub fn all() -> [Self; 5] {
        [
            Self::Wide,
            Self::Vertical,
            Self::SpotifyCanvas,
            Self::Square,
            Self::Portrait,
        ]
    }
    pub fn export_size(self, hd: bool) -> (u32, u32) {
        match (self, hd) {
            (Self::Wide, true) => (1920, 1080),
            (Self::Wide, false) => (1280, 720),
            (Self::Vertical, true) => (1080, 1920),
            (Self::Vertical, false) => (720, 1280),
            // Spotify Canvas: 1080×1920 (9:16) é o tamanho oficial;
            // em 720p sai 720×1280, mesma proporção.
            (Self::SpotifyCanvas, true) => (1080, 1920),
            (Self::SpotifyCanvas, false) => (720, 1280),
            (Self::Square, true) => (1080, 1080),
            (Self::Square, false) => (720, 720),
            (Self::Portrait, true) => (1080, 1350),
            (Self::Portrait, false) => (720, 900),
        }
    }
    pub fn preview_size(self) -> (u32, u32) {
        match self {
            Self::Wide => (640, 360),
            Self::Vertical => (360, 640),
            Self::SpotifyCanvas => (360, 640),
            Self::Square => (520, 520),
            Self::Portrait => (432, 540),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum MediaKind {
    #[default]
    Video,
    Image,
    Gif,
    Audio,
}

impl MediaKind {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Video => "🎬",
            Self::Image => "🖼",
            Self::Gif => "GIF",
            Self::Audio => "♪",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Video => "vídeo",
            Self::Image => "imagem",
            Self::Gif => "GIF",
            Self::Audio => "áudio",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum AudioVisual {
    #[default]
    Wave,
    Spectrum,
    Bars,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum FitMode {
    #[default]
    Fill, // preenche cortando
    Fit,  // ajusta com barras pretas
    BlurBg, // ajusta com fundo desfocado
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum Transition {
    #[default]
    None,
    Fade,
    Flash,
    Zoom,
    Glitch,
    Slide,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum TextAnim {
    #[default]
    None,
    Pulse,
    Glitch,
    SlideUp,
    Typewriter,
}

// ---------------------------------------------------------------- efeitos

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Hash)]
pub enum EffectKind {
    // distorção / glitch (Glitch Lab + menu Filtros/Distorcer do cybergrunge)
    Glitch,
    RgbSplit,
    ChromaticRadial,
    Vhs,
    VhsJitter,
    Datamosh,
    Databending,
    PixelSort,
    Pixelate,
    Wave,
    Ripple,
    Twirl,
    Warp,
    Bulge,
    Pinch,
    Melt,
    Fragment,
    Shatter,
    Stretch,
    PerspectiveGlitch,
    Displacement,
    Tear,
    SignalCorruption,
    Holographic,
    CompressionArtifacts,
    GlitchBars,
    ShuffleLines,
    Shake,
    ZoomPulse,
    Mirror,
    Kaleidoscope,
    Fisheye,
    Slitscan,
    Rotate,
    Interlace,
    Acid,
    HueByLine,
    ChannelSwap,
    // só vídeo (temporal)
    Echo,
    FeedbackZoom,
    GhostBlend,
    Stutter,
    TemporalSlitscan,
    Strobe,
    Flicker,
    RollingShutter,
    ZoomBlur,
    MotionBlur,
    // cor / ajustes (menu Ajustes + Imagem do cybergrunge)
    Negative,
    Posterize,
    Threshold,
    HueRotate,
    Neon,
    Solarize,
    DuotonePurple,
    Tritone,
    GradientMap,
    Sepia,
    EdgeNeon,
    Sobel,
    Emboss,
    ExposureFx,
    LevelsFx,
    CurvesFx,
    ColorBalanceFx,
    RecolorFx,
    TemperatureFx,
    VibranceFx,
    BlackWhiteFx,
    DesaturateFx,
    PhotoFilterFx,
    ChannelMixerFx,
    SelectiveColorFx,
    ShadowsHighlightsFx,
    HdrFx,
    EqualizeFx,
    QuantizeFx,
    GameBoyPalette,
    CgaPalette,
    DitherBayer,
    DitherFloyd,
    Halftone,
    Ascii,
    ChannelRed,
    ChannelGreen,
    ChannelBlue,
    ChromaKey,
    BlurFx,
    SharpenFx,
    // textura / grunge
    Grain,
    FilmGrain,
    Scanlines,
    Crt,
    TvStatic,
    DustScratches,
    Concrete,
    DirtyPaper,
    Rust,
    XeroxFx,
    PhotocopyFx,
    InkBleed,
    DistressedEdges,
    VintagePrint,
    BurnedPaper,
    GrungeOverlay,
    Vignette,
}

impl EffectKind {
    pub fn name(self) -> &'static str {
        use EffectKind::*;
        match self {
            Glitch => "Glitch",
            RgbSplit => "RGB Split",
            ChromaticRadial => "Aberração Radial",
            Vhs => "VHS",
            VhsJitter => "VHS Jitter",
            Datamosh => "Datamosh",
            Databending => "Databending",
            PixelSort => "Pixel Sort",
            Pixelate => "Pixelado",
            Wave => "Onda",
            Ripple => "Ondulação",
            Twirl => "Redemoinho",
            Warp => "Warp / Liquify",
            Bulge => "Inchar",
            Pinch => "Apertar",
            Melt => "Derreter",
            Fragment => "Fragmentar",
            Shatter => "Estilhaçar",
            Stretch => "Esticar",
            PerspectiveGlitch => "Perspectiva Glitch",
            Displacement => "Deslocamento",
            Tear => "Rasgo Digital",
            SignalCorruption => "Corrupção de Sinal",
            Holographic => "Holográfico",
            CompressionArtifacts => "Artefatos de Compressão",
            GlitchBars => "Barras Glitch",
            ShuffleLines => "Embaralhar Linhas",
            Shake => "Tremor",
            ZoomPulse => "Zoom Pulse",
            Mirror => "Espelho",
            Kaleidoscope => "Caleidoscópio",
            Fisheye => "Olho de Peixe",
            Slitscan => "Slitscan",
            Rotate => "Girar",
            Interlace => "Interlace",
            Acid => "Ácido",
            HueByLine => "Matiz por Linha",
            ChannelSwap => "Trocar Canais",
            Echo => "Eco / Rastros",
            FeedbackZoom => "Feedback Zoom",
            GhostBlend => "Fantasma",
            Stutter => "Congelar Quadros",
            TemporalSlitscan => "Slitscan Temporal",
            Strobe => "Strobe / Flash",
            Flicker => "Flicker",
            RollingShutter => "Rolling Shutter",
            ZoomBlur => "Zoom Blur",
            MotionBlur => "Motion Blur",
            Negative => "Negativo",
            Posterize => "Posterizar",
            Threshold => "Limiar",
            HueRotate => "Matiz Girando",
            Neon => "Neon",
            Solarize => "Solarizar",
            DuotonePurple => "Duotone Roxo",
            Tritone => "Tritone",
            GradientMap => "Mapa de Degradê",
            Sepia => "Sépia",
            EdgeNeon => "Contorno Neon",
            Sobel => "Bordas Sobel",
            Emboss => "Relevo",
            ExposureFx => "Exposição",
            LevelsFx => "Níveis",
            CurvesFx => "Curvas",
            ColorBalanceFx => "Equilíbrio de Cores",
            RecolorFx => "Recoloração",
            TemperatureFx => "Temperatura",
            VibranceFx => "Vibração",
            BlackWhiteFx => "Preto e Branco",
            DesaturateFx => "Dessaturar",
            PhotoFilterFx => "Filtro de Fotos",
            ChannelMixerFx => "Misturador de Canais",
            SelectiveColorFx => "Cor Seletiva",
            ShadowsHighlightsFx => "Sombras/Realces",
            HdrFx => "Tonalização HDR",
            EqualizeFx => "Equalizar",
            QuantizeFx => "Quantização",
            GameBoyPalette => "Paleta Game Boy",
            CgaPalette => "Paleta CGA/XP",
            DitherBayer => "Dithering Bayer",
            DitherFloyd => "Dithering Floyd–Steinberg",
            Halftone => "Meio-tom",
            Ascii => "Texto ASCII",
            ChannelRed => "Só Vermelho",
            ChannelGreen => "Só Verde",
            ChannelBlue => "Só Azul",
            ChromaKey => "Chroma Key (verde→roxo)",
            BlurFx => "Desfoque",
            SharpenFx => "Nitidez",
            Grain => "Granulado",
            FilmGrain => "Grão de Filme",
            Scanlines => "Scanlines",
            Crt => "CRT Completo",
            TvStatic => "Estática de TV",
            DustScratches => "Poeira e Arranhões",
            Concrete => "Concreto",
            DirtyPaper => "Papel Sujo",
            Rust => "Ferrugem",
            XeroxFx => "Xerox",
            PhotocopyFx => "Fotocópia",
            InkBleed => "Tinta Borrada",
            DistressedEdges => "Bordas Desgastadas",
            VintagePrint => "Impressão Vintage",
            BurnedPaper => "Papel Queimado",
            GrungeOverlay => "Grunge Overlay",
            Vignette => "Vinheta",
        }
    }
    pub fn category(self) -> &'static str {
        use EffectKind::*;
        match self {
            Echo | FeedbackZoom | GhostBlend | Stutter | TemporalSlitscan | Strobe | Flicker
            | RollingShutter | ZoomBlur | MotionBlur => "Só vídeo",
            Negative | Posterize | Threshold | HueRotate | Neon | Solarize | DuotonePurple
            | Tritone | GradientMap | Sepia | EdgeNeon | Sobel | Emboss | ExposureFx
            | LevelsFx | CurvesFx | ColorBalanceFx | RecolorFx | TemperatureFx | VibranceFx
            | BlackWhiteFx | DesaturateFx | PhotoFilterFx | ChannelMixerFx | SelectiveColorFx
            | ShadowsHighlightsFx | HdrFx | EqualizeFx | QuantizeFx | GameBoyPalette
            | CgaPalette | DitherBayer | DitherFloyd | Halftone | Ascii | ChannelRed
            | ChannelGreen | ChannelBlue | ChromaKey | BlurFx | SharpenFx => "Cor e ajustes",
            Grain | FilmGrain | Scanlines | Crt | TvStatic | DustScratches | Concrete
            | DirtyPaper | Rust | XeroxFx | PhotocopyFx | InkBleed | DistressedEdges
            | VintagePrint | BurnedPaper | GrungeOverlay | Vignette => "Textura grunge",
            _ => "Distorção",
        }
    }
    pub fn all() -> &'static [EffectKind] {
        use EffectKind::*;
        &[
            Glitch, RgbSplit, ChromaticRadial, Vhs, VhsJitter, Datamosh, Databending, PixelSort,
            Pixelate, Wave, Ripple, Twirl, Warp, Bulge, Pinch, Melt, Fragment, Shatter, Stretch,
            PerspectiveGlitch, Displacement, Tear, SignalCorruption, Holographic,
            CompressionArtifacts, GlitchBars, ShuffleLines, Shake, ZoomPulse, Mirror,
            Kaleidoscope, Fisheye, Slitscan, Rotate, Interlace, Acid, HueByLine, ChannelSwap,
            Echo, FeedbackZoom, GhostBlend, Stutter, TemporalSlitscan, Strobe, Flicker,
            RollingShutter, ZoomBlur, MotionBlur,
            Negative, Posterize, Threshold, HueRotate, Neon, Solarize, DuotonePurple, Tritone,
            GradientMap, Sepia, EdgeNeon, Sobel, Emboss, ExposureFx, LevelsFx, CurvesFx,
            ColorBalanceFx, RecolorFx, TemperatureFx, VibranceFx, BlackWhiteFx, DesaturateFx,
            PhotoFilterFx, ChannelMixerFx, SelectiveColorFx, ShadowsHighlightsFx, HdrFx,
            EqualizeFx, QuantizeFx, GameBoyPalette, CgaPalette, DitherBayer, DitherFloyd,
            Halftone, Ascii, ChannelRed, ChannelGreen, ChannelBlue, ChromaKey, BlurFx, SharpenFx,
            Grain, FilmGrain, Scanlines, Crt, TvStatic, DustScratches, Concrete, DirtyPaper,
            Rust, XeroxFx, PhotocopyFx, InkBleed, DistressedEdges, VintagePrint, BurnedPaper,
            GrungeOverlay, Vignette,
        ]
    }
    pub fn is_stateful(self) -> bool {
        matches!(
            self,
            EffectKind::Echo
                | EffectKind::FeedbackZoom
                | EffectKind::GhostBlend
                | EffectKind::Stutter
                | EffectKind::TemporalSlitscan
        )
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct EffectInstance {
    pub kind: EffectKind,
    pub intensity: f32,
    pub enabled: bool,
}

impl EffectInstance {
    pub fn new(kind: EffectKind, intensity: f32) -> Self {
        Self { kind, intensity, enabled: true }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum TextPos {
    #[default]
    Bottom,
    Center,
    Top,
}

fn default_text_size() -> f32 {
    48.0
}
fn default_volume() -> f32 {
    1.0
}
fn default_speed() -> f64 {
    1.0
}
fn default_zoom() -> f32 {
    1.0
}
fn default_white() -> [u8; 3] {
    [255, 255, 255]
}

/// Modo de mesclagem do clipe sobre o fundo preto (inspector).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Difference,
}

impl BlendMode {
    pub fn label(&self) -> &'static str {
        match self {
            BlendMode::Normal => "Normal",
            BlendMode::Multiply => "Multiply",
            BlendMode::Screen => "Screen",
            BlendMode::Difference => "Difference",
        }
    }
    pub fn all() -> [BlendMode; 4] {
        [BlendMode::Normal, BlendMode::Multiply, BlendMode::Screen, BlendMode::Difference]
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Clip {
    pub id: u64,
    pub path: PathBuf,
    pub name: String,
    #[serde(default)]
    pub kind: MediaKind,
    pub source_duration: f64,
    pub source_w: u32,
    pub source_h: u32,
    pub has_audio: bool,
    pub in_sec: f64,
    pub out_sec: f64,
    #[serde(default = "default_speed")]
    pub speed: f64,
    #[serde(default = "default_volume")]
    pub volume: f32,
    #[serde(default)]
    pub effects: Vec<EffectInstance>,
    #[serde(default)]
    pub text: String,
    #[serde(default = "default_text_size")]
    pub text_size: f32,
    #[serde(default)]
    pub text_pos: TextPos,
    #[serde(default = "default_white")]
    pub text_color: [u8; 3],
    #[serde(default)]
    pub text_bg: bool,
    #[serde(default)]
    pub text_anim: TextAnim,
    // ajustes base (antes da pilha de efeitos)
    #[serde(default)]
    pub brightness: f32,
    #[serde(default)]
    pub contrast: f32,
    #[serde(default)]
    pub saturation: f32,
    #[serde(default)]
    pub exposure: f32, // stops -3..3
    #[serde(default)]
    pub gamma: f32, // -100..100
    #[serde(default)]
    pub temperature: f32, // -100 frio .. 100 quente
    #[serde(default)]
    pub tint: f32, // -100 verde .. 100 magenta
    #[serde(default)]
    pub vibrance: f32,
    #[serde(default)]
    pub shadows: f32,
    #[serde(default)]
    pub highlights: f32,
    #[serde(default)]
    pub black_point: f32, // 0..100
    #[serde(default)]
    pub white_point: f32, // 0..100 (quanto corta dos brancos)
    #[serde(default)]
    pub hue: f32, // -180..180
    #[serde(default)]
    pub fade_in: f64,
    #[serde(default)]
    pub fade_out: f64,
    #[serde(default)]
    pub transition: Transition,
    #[serde(default)]
    pub fit: FitMode,
    #[serde(default)]
    pub rotation: u32, // 0/90/180/270
    #[serde(default)]
    pub flip_h: bool,
    #[serde(default)]
    pub flip_v: bool,
    #[serde(default = "default_zoom")]
    pub crop_zoom: f32, // 1..3
    // transformação livre (Ctrl+T): escala e posição da mídia no canvas
    #[serde(default = "default_zoom")]
    pub transform_scale: f32, // 0.1..4 (1 = tamanho do canvas)
    #[serde(default)]
    pub transform_x: f32, // deslocamento em fração da largura (-1..1)
    #[serde(default)]
    pub transform_y: f32, // deslocamento em fração da altura (-1..1)
    #[serde(default)]
    pub reverse: bool,
    #[serde(default = "default_volume")]
    pub opacity: f32, // 0..1 (inspector)
    #[serde(default)]
    pub blend: BlendMode,
    #[serde(default)]
    pub audio_visual: AudioVisual,
}

impl Clip {
    pub fn new(
        id: u64,
        path: PathBuf,
        kind: MediaKind,
        duration: f64,
        w: u32,
        h: u32,
        has_audio: bool,
    ) -> Self {
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "clipe".into());
        // imagem: 5s na timeline, pode esticar até 60s
        let (source_duration, out_sec) = if kind == MediaKind::Image {
            (60.0, 5.0)
        } else {
            (duration, duration)
        };
        Self {
            id,
            path,
            name,
            kind,
            source_duration,
            source_w: w,
            source_h: h,
            has_audio,
            in_sec: 0.0,
            out_sec,
            speed: 1.0,
            volume: 1.0,
            effects: Vec::new(),
            text: String::new(),
            text_size: 48.0,
            text_pos: TextPos::Bottom,
            text_color: [255, 255, 255],
            text_bg: false,
            text_anim: TextAnim::None,
            brightness: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            exposure: 0.0,
            gamma: 0.0,
            temperature: 0.0,
            tint: 0.0,
            vibrance: 0.0,
            shadows: 0.0,
            highlights: 0.0,
            black_point: 0.0,
            white_point: 0.0,
            hue: 0.0,
            fade_in: 0.0,
            fade_out: 0.0,
            transition: Transition::None,
            fit: FitMode::Fill,
            rotation: 0,
            flip_h: false,
            flip_v: false,
            crop_zoom: 1.0,
            transform_scale: 1.0,
            transform_x: 0.0,
            transform_y: 0.0,
            reverse: false,
            opacity: 1.0,
            blend: BlendMode::Normal,
            audio_visual: AudioVisual::Wave,
        }
    }
    pub fn duration(&self) -> f64 {
        ((self.out_sec - self.in_sec) / self.speed.max(0.05)).max(0.05)
    }
    pub fn has_effect(&self, kind: EffectKind) -> bool {
        self.effects.iter().any(|e| e.kind == kind && e.enabled)
    }
    /// Coloca mais uma instância do efeito no fim da pilha (pode repetir).
    pub fn add_effect(&mut self, kind: EffectKind) {
        self.effects.push(EffectInstance::new(kind, 60.0));
    }
    pub fn transform_active(&self) -> bool {
        (self.transform_scale - 1.0).abs() > 0.001
            || self.transform_x.abs() > 0.001
            || self.transform_y.abs() > 0.001
    }
    pub fn reset_transform(&mut self) {
        self.transform_scale = 1.0;
        self.transform_x = 0.0;
        self.transform_y = 0.0;
    }
    pub fn reset_adjustments(&mut self) {
        self.brightness = 0.0;
        self.contrast = 0.0;
        self.saturation = 0.0;
        self.exposure = 0.0;
        self.gamma = 0.0;
        self.temperature = 0.0;
        self.tint = 0.0;
        self.vibrance = 0.0;
        self.shadows = 0.0;
        self.highlights = 0.0;
        self.black_point = 0.0;
        self.white_point = 0.0;
        self.hue = 0.0;
    }
    pub fn adjustments_active(&self) -> bool {
        self.brightness != 0.0
            || self.contrast != 0.0
            || self.saturation != 0.0
            || self.exposure != 0.0
            || self.gamma != 0.0
            || self.temperature != 0.0
            || self.tint != 0.0
            || self.vibrance != 0.0
            || self.shadows != 0.0
            || self.highlights != 0.0
            || self.black_point != 0.0
            || self.white_point != 0.0
            || self.hue != 0.0
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub format: CanvasFormat,
    pub clips: Vec<Clip>,
}

impl Default for Project {
    fn default() -> Self {
        Self { version: 1, format: CanvasFormat::Wide, clips: Vec::new() }
    }
}

impl Project {
    pub fn total_duration(&self) -> f64 {
        self.clips.iter().map(|c| c.duration()).sum()
    }
    pub fn clip_at(&self, t: f64) -> Option<(usize, f64, f64)> {
        let mut start = 0.0;
        for (i, c) in self.clips.iter().enumerate() {
            let d = c.duration();
            if t < start + d || i == self.clips.len() - 1 {
                return Some((i, start, (t - start).clamp(0.0, d)));
            }
            start += d;
        }
        None
    }
    pub fn clip_start(&self, idx: usize) -> f64 {
        self.clips.iter().take(idx).map(|c| c.duration()).sum()
    }
    pub fn split_at(&mut self, t: f64, new_id: u64) -> Option<usize> {
        let (idx, _start, local) = self.clip_at(t)?;
        let clip = &self.clips[idx];
        if local < 0.15 || local > clip.duration() - 0.15 {
            return None;
        }
        let cut_source = clip.in_sec + local * clip.speed;
        let mut second = clip.clone();
        second.id = new_id;
        second.in_sec = cut_source;
        second.fade_in = 0.0;
        second.transition = Transition::None;
        self.clips[idx].out_sec = cut_source;
        self.clips[idx].fade_out = 0.0;
        self.clips.insert(idx + 1, second);
        Some(idx + 1)
    }
}

pub struct Preset {
    pub name: &'static str,
    pub desc: &'static str,
    pub effects: &'static [(EffectKind, f32)],
}

pub fn presets() -> Vec<Preset> {
    use EffectKind::*;
    vec![
        Preset { name: "VHS Quebrado", desc: "fita velha, jitter e tracking", effects: &[(VhsJitter, 70.0), (Vhs, 65.0), (RgbSplit, 35.0), (FilmGrain, 40.0)] },
        Preset { name: "CRT Arcade", desc: "monitor de tubo completo", effects: &[(Crt, 80.0), (RgbSplit, 25.0), (Pixelate, 25.0), (Vignette, 40.0)] },
        Preset { name: "Datamosh", desc: "blocos derretendo digital", effects: &[(Datamosh, 85.0), (Glitch, 45.0), (HueRotate, 30.0)] },
        Preset { name: "Eco Fantasma", desc: "rastros do frame anterior", effects: &[(Echo, 75.0), (RgbSplit, 40.0), (DuotonePurple, 45.0)] },
        Preset { name: "Feedback Infinito", desc: "zoom que se realimenta", effects: &[(FeedbackZoom, 80.0), (HueRotate, 35.0)] },
        Preset { name: "Pixel Inferno", desc: "pixelão + cor estourada", effects: &[(Pixelate, 65.0), (Posterize, 55.0), (Neon, 60.0)] },
        Preset { name: "Game Boy", desc: "4 tons de verde, dither", effects: &[(DitherBayer, 55.0), (GameBoyPalette, 95.0)] },
        Preset { name: "Sonho Roxo", desc: "duotone roxo ondulando", effects: &[(DuotonePurple, 75.0), (Wave, 35.0), (Vignette, 55.0), (FilmGrain, 25.0)] },
        Preset { name: "Xerox", desc: "fotocópia tremendo", effects: &[(XeroxFx, 80.0), (Grain, 45.0), (Shake, 18.0)] },
        Preset { name: "Filme Antigo", desc: "poeira, arranhão e sépia", effects: &[(DustScratches, 70.0), (Sepia, 65.0), (FilmGrain, 55.0), (Vignette, 60.0), (Flicker, 35.0)] },
        Preset { name: "Neon Melt", desc: "contorno neon derretendo", effects: &[(Melt, 60.0), (EdgeNeon, 60.0), (HueRotate, 50.0)] },
        Preset { name: "Ácido Total", desc: "matiz derretendo por linha", effects: &[(Acid, 80.0), (HueByLine, 50.0), (Wave, 30.0)] },
        Preset { name: "Tremor Sísmico", desc: "shake + zoom no beat", effects: &[(Shake, 85.0), (ZoomPulse, 60.0), (Glitch, 35.0)] },
        Preset { name: "Espelho Infinito", desc: "caleidoscópio psicodélico", effects: &[(Kaleidoscope, 75.0), (HueRotate, 45.0), (Wave, 25.0)] },
        Preset { name: "ASCII Hacker", desc: "vídeo virando texto", effects: &[(Ascii, 85.0), (Scanlines, 40.0)] },
        Preset { name: "Glitch Total", desc: "tudo quebrado ao mesmo tempo", effects: &[(Glitch, 90.0), (RgbSplit, 70.0), (Interlace, 60.0), (Datamosh, 50.0), (Grain, 45.0)] },
    ]
}

pub fn fmt_time(sec: f64) -> String {
    let sec = sec.max(0.0);
    let m = (sec / 60.0) as u64;
    let s = sec - m as f64 * 60.0;
    format!("{m:02}:{s:05.2}")
}

/// Extensões aceitas na importação (o FFmpeg lê praticamente tudo).
pub const VIDEO_EXTS: &[&str] = &[
    "mp4", "mkv", "mov", "webm", "avi", "wmv", "flv", "m4v", "mpg", "mpeg", "ts", "m2ts", "mts",
    "3gp", "3g2", "ogv", "vob", "f4v", "rmvb", "rm", "asf", "divx", "mxf", "y4m",
];
pub const IMAGE_EXTS: &[&str] = &[
    "jpg", "jpeg", "png", "webp", "bmp", "tif", "tiff", "tga", "avif", "heic", "heif", "jfif",
    "ico", "psd", "exr", "hdr", "qoi", "ppm", "pgm", "pbm", "pam", "pnm", "dds", "pcx", "xbm",
    "xpm", "svg", "jp2", "jxl",
];
pub const AUDIO_EXTS: &[&str] = &[
    "mp3", "wav", "ogg", "oga", "flac", "m4a", "aac", "opus", "wma", "aiff", "aif", "ape",
    "mka", "amr", "ac3", "dts", "mpc", "shn", "tta", "wv", "mid", "midi", "caf", "ra",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(id: u64, dur: f64) -> Clip {
        Clip::new(id, PathBuf::from(format!("v{id}.mp4")), MediaKind::Video, dur, 1920, 1080, true)
    }

    #[test]
    fn spotify_canvas_is_1080x1920() {
        assert_eq!(CanvasFormat::SpotifyCanvas.export_size(true), (1080, 1920));
        assert_eq!(CanvasFormat::SpotifyCanvas.export_size(false), (720, 1280));
        assert!(CanvasFormat::all().contains(&CanvasFormat::SpotifyCanvas));
    }

    #[test]
    fn timeline_math_with_speed() {
        let mut p = Project::default();
        let mut a = clip(1, 10.0);
        a.speed = 2.0;
        p.clips = vec![a, clip(2, 4.0)];
        assert!((p.total_duration() - 9.0).abs() < 1e-9);
        let (idx, start, local) = p.clip_at(6.0).unwrap();
        assert_eq!(idx, 1);
        assert!((start - 5.0).abs() < 1e-9);
        assert!((local - 1.0).abs() < 1e-9);
    }

    #[test]
    fn split_keeps_total_and_effects() {
        let mut p = Project::default();
        let mut a = clip(1, 10.0);
        a.effects.push(EffectInstance::new(EffectKind::Glitch, 50.0));
        p.clips = vec![a];
        let idx = p.split_at(4.0, 99).unwrap();
        assert_eq!(idx, 1);
        assert!((p.total_duration() - 10.0).abs() < 1e-9);
        assert!(p.clips[1].has_effect(EffectKind::Glitch));
        assert!(p.split_at(0.05, 100).is_none());
    }

    #[test]
    fn image_clip_defaults_5s() {
        let c = Clip::new(1, PathBuf::from("capa.png"), MediaKind::Image, 0.0, 1000, 1000, false);
        assert!((c.duration() - 5.0).abs() < 1e-9);
        assert_eq!(c.source_duration, 60.0);
    }

    #[test]
    fn project_json_roundtrip() {
        let mut p = Project::default();
        p.clips = vec![clip(1, 5.0)];
        let s = serde_json::to_string(&p).unwrap();
        let back: Project = serde_json::from_str(&s).unwrap();
        assert_eq!(back.clips.len(), 1);
        assert_eq!(back.clips[0].name, "v1");
    }
}
