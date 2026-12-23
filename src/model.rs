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
    /// Largura x altura digitadas pelo usuário (Project::custom_width/height).
    Custom,
}

impl CanvasFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::Wide => "16:9 YouTube",
            Self::Vertical => "9:16 Reels/TikTok",
            Self::SpotifyCanvas => "Spotify Canvas 1080×1920",
            Self::Square => "1:1 Quadrado",
            Self::Portrait => "4:5 Feed",
            Self::Custom => "Tamanho personalizado",
        }
    }
    pub fn all() -> [Self; 6] {
        [
            Self::Wide,
            Self::Vertical,
            Self::SpotifyCanvas,
            Self::Square,
            Self::Portrait,
            Self::Custom,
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
            // Personalizado de verdade sai do Project (custom_width/height);
            // aqui é só o fallback de quem não tem o projeto na mão.
            (Self::Custom, _) => (1920, 1080),
        }
    }
    pub fn preview_size(self) -> (u32, u32) {
        match self {
            Self::Wide => (480, 270),
            Self::Vertical => (270, 480),
            Self::SpotifyCanvas => (270, 480),
            Self::Square => (400, 400),
            Self::Portrait => (324, 405),
            Self::Custom => (480, 270),
        }
    }
}

/// Normaliza o tamanho personalizado: 16..=7680 por lado e sempre
/// par (H.264/yuv420 recusa dimensão ímpar na exportação).
pub fn normalize_custom_size(w: u32, h: u32) -> (u32, u32) {
    let even = |v: u32| {
        let v = v.clamp(16, 7680);
        if v % 2 == 0 { v } else { v - 1 }
    };
    (even(w), even(h))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum MediaKind {
    #[default]
    Video,
    Image,
    Gif,
    Audio,
    /// Clipe de texto gerado (geradores Movie Maker/Brat): sem
    /// arquivo, o frame é sintético e o texto é desenhado em
    /// Rust sobre fundo transparente (ou opaco, se o Victor
    /// desligar o toggle). Mora em V2/V3 sobre o vídeo.
    Text,
}

impl MediaKind {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Video => "🎬",
            Self::Image => "🖼",
            Self::Gif => "GIF",
            Self::Audio => "♪",
            Self::Text => "T",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Video => "vídeo",
            Self::Image => "imagem",
            Self::Gif => "GIF",
            Self::Audio => "áudio",
            Self::Text => "texto",
        }
    }
}

/// Visual do clipe de áudio. As três primeiras variantes são as
/// antigas (filtro do FFmpeg) e não mudam de nome pra projeto
/// salvo continuar abrindo; as novas são desenhadas em Rust
/// (effects::draw_visualizer) reagindo ao áudio real.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum AudioVisual {
    #[default]
    Wave,
    Spectrum,
    Bars,
    TrapNation,
    Equalizer,
    PulseRing,
    RadialBars,
    MirrorWave,
    Particles,
    PulseGrid,
    NeonLine,
    ClassicPlayer,
}

impl AudioVisual {
    pub fn all() -> &'static [AudioVisual] {
        &[
            Self::Wave,
            Self::Spectrum,
            Self::Bars,
            Self::TrapNation,
            Self::Equalizer,
            Self::PulseRing,
            Self::RadialBars,
            Self::MirrorWave,
            Self::Particles,
            Self::PulseGrid,
            Self::NeonLine,
            Self::ClassicPlayer,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Wave => "Onda",
            Self::Spectrum => "Espectro",
            Self::Bars => "Barras",
            Self::TrapNation => "Círculo Trap Nation",
            Self::Equalizer => "Equalizador",
            Self::PulseRing => "Anel Pulsante",
            Self::RadialBars => "Barras Radiais",
            Self::MirrorWave => "Espelho",
            Self::Particles => "Partículas",
            Self::PulseGrid => "Grade de Pulso",
            Self::NeonLine => "Linha Neon",
            Self::ClassicPlayer => "Player Clássico",
        }
    }

    /// Estilo desenhado em Rust por cima do frame (os três
    /// primeiros continuam vindo prontos do FFmpeg).
    pub fn is_custom(self) -> bool {
        !matches!(self, Self::Wave | Self::Spectrum | Self::Bars)
    }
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
    Wipe,
    // vibe Windows Movie Maker (Textlude)
    PagePeel,
    StickerPeel,
    PageCurl,
    StarWipe,
    HeartWipe,
    Checker,
    ClockWipe,
    Blinds,
    Spiral,
    Iris,
}

impl Transition {
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "nenhuma",
            Self::Fade => "crossfade",
            Self::Flash => "flash",
            Self::Zoom => "zoom",
            Self::Glitch => "glitch",
            Self::Slide => "deslizar",
            Self::Wipe => "wipe",
            Self::PagePeel => "Page Peel",
            Self::StickerPeel => "Sticker Peel",
            Self::PageCurl => "Page Turn",
            Self::StarWipe => "Star Wipe",
            Self::HeartWipe => "Heart Wipe",
            Self::Checker => "Checkerboard",
            Self::ClockWipe => "Clock Wipe",
            Self::Blinds => "Blinds",
            Self::Spiral => "Spiral Wipe",
            Self::Iris => "Iris Wipe",
        }
    }
    /// Transições oferecidas na junção entre dois clipes.
    pub fn join_all() -> &'static [Transition] {
        &[
            Self::Fade,
            Self::Wipe,
            Self::Slide,
            Self::Zoom,
            Self::Flash,
            Self::Glitch,
            Self::PagePeel,
            Self::StickerPeel,
            Self::PageCurl,
            Self::StarWipe,
            Self::HeartWipe,
            Self::Checker,
            Self::ClockWipe,
            Self::Blinds,
            Self::Spiral,
            Self::Iris,
        ]
    }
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

/// Gerador/preset de texto estilo Movie Maker (Textlude): muda a
/// forma de desenhar o texto do clipe na prévia e na exportação.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum TextPreset {
    #[default]
    None,
    Typewriter,
    Flashing,
    ExplodingOutline,
    FlyInTopLeft,
    FlyInFades,
    FlyOut,
    FlyInFlyOut,
    TickerTape,
    NewsBanner,
    ScrollPerspective,
    MovingTitlesLayered,
    FadeInOut,
    Scroll,
    /// Trend Brat: fundo verde, minúsculo, levemente borrado.
    Brat,
}

impl TextPreset {
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "nenhum",
            Self::Typewriter => "Typewriter",
            Self::Flashing => "Flashing",
            Self::ExplodingOutline => "Exploding Outline",
            Self::FlyInTopLeft => "Fly In Top Left",
            Self::FlyInFades => "Fly In Fades",
            Self::FlyOut => "Fly Out",
            Self::FlyInFlyOut => "Fly In Fly Out",
            Self::TickerTape => "Ticker Tape",
            Self::NewsBanner => "News Banner",
            Self::ScrollPerspective => "Scroll Perspective",
            Self::MovingTitlesLayered => "Moving Titles Layered",
            Self::FadeInOut => "Fade In and Out",
            Self::Scroll => "Scroll",
            Self::Brat => "Brat",
        }
    }
    pub fn desc(self) -> &'static str {
        match self {
            Self::None => "texto normal do clipe",
            Self::Typewriter => "letra por letra, igual máquina de escrever",
            Self::Flashing => "piscando na tela",
            Self::ExplodingOutline => "contorno explodindo pra fora",
            Self::FlyInTopLeft => "entra pelo canto superior esquerdo",
            Self::FlyInFades => "voa pra dentro e desaparece suave",
            Self::FlyOut => "aparece e voa pra fora",
            Self::FlyInFlyOut => "entra voando e sai voando",
            Self::TickerTape => "faixa de notícias passando",
            Self::NewsBanner => "faixa de notícias que aparece e desaparece",
            Self::ScrollPerspective => "rolando em perspectiva, igual abertura de filme",
            Self::MovingTitlesLayered => "textos sobrepostos em camadas se movendo",
            Self::FadeInOut => "surge e desaparece gradual",
            Self::Scroll => "subindo pela tela, igual créditos",
            Self::Brat => "verde brat, minúsculo e borradinho, igual à capa",
        }
    }
    /// Geradores do painel TEXTO. O Brat saiu daqui: mora no
    /// GERAR (palavra por palavra, igual à trend).
    pub fn all() -> &'static [TextPreset] {
        &[
            Self::Typewriter,
            Self::Flashing,
            Self::ExplodingOutline,
            Self::FlyInTopLeft,
            Self::FlyInFades,
            Self::FlyOut,
            Self::FlyInFlyOut,
            Self::TickerTape,
            Self::NewsBanner,
            Self::ScrollPerspective,
            Self::MovingTitlesLayered,
            Self::FadeInOut,
            Self::Scroll,
        ]
    }
}

/// Modo das palavras do Brat: uma a uma acumulando, ou cada
/// palavra sozinha e todas se juntando no fim.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum BratMode {
    #[default]
    WordByWord,
    Joining,
}
impl BratMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::WordByWord => "palavra por palavra",
            Self::Joining => "palavra que se junta",
        }
    }
}

/// O que aparece atrás do recorte do Chroma Key (painel direito,
/// seção CHROMA KEY): transparente mostra a camada de baixo;
/// mídia preenche atrás da pessoa recortada (vídeo curto repete
/// em loop); cor sólida idem, sem arquivo.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum ChromaBgMode {
    #[default]
    Transparent,
    Media,
    Color,
}
impl ChromaBgMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Transparent => "Transparente (camada de baixo)",
            Self::Media => "Mídia de fundo",
            Self::Color => "Cor sólida",
        }
    }
}

fn default_chroma_bg_color() -> [u8; 3] {
    [168, 85, 247] // roxo elétrico do manual
}

/// Velocidade das palavras do Brat no progresso x (0..1) pela
/// curva de automação: pontos [x, velocidade 0..3] ordenados,
/// interpolação linear, fora dos pontos segura o valor da ponta.
/// Curva vazia = 1.0 (ritmo reto de sempre).
pub fn brat_speed_at(curve: &[[f32; 2]], x: f32) -> f32 {
    if curve.is_empty() { return 1.0; }
    let x = x.clamp(0.0, 1.0);
    if x <= curve[0][0] { return curve[0][1].clamp(0.05, 3.0); }
    for w in curve.windows(2) {
        if x <= w[1][0] {
            let span = (w[1][0] - w[0][0]).max(1e-6);
            let k = ((x - w[0][0]) / span).clamp(0.0, 1.0);
            return (w[0][1] + (w[1][1] - w[0][1]) * k).clamp(0.05, 3.0);
        }
    }
    curve[curve.len() - 1][1].clamp(0.05, 3.0)
}

/// Progresso "de palavras" no progresso p do clipe: integral da
/// curva até p dividida pela integral total — curva alta no
/// começo faz as palavras virem cedo, baixa segura, e a frase
/// sempre completa até o fim do clipe.
pub fn brat_word_progress(curve: &[[f32; 2]], p: f32) -> f32 {
    if curve.is_empty() { return p.clamp(0.0, 1.0); }
    let integral = |upto: f32| -> f32 {
        let steps = 64;
        let mut acc = 0.0;
        let mut prev = brat_speed_at(curve, 0.0);
        for i in 1..=steps {
            let x = upto * i as f32 / steps as f32;
            let v = brat_speed_at(curve, x);
            acc += (prev + v) * 0.5 * (upto / steps as f32);
            prev = v;
        }
        acc
    };
    let total = integral(1.0).max(1e-6);
    (integral(p.clamp(0.0, 1.0)) / total).clamp(0.0, 1.0)
}

/// Quantas palavras já apareceram no progresso p.
pub fn brat_words_shown(curve: &[[f32; 2]], p: f32, count: usize) -> usize {
    if count == 0 { return 0; }
    ((brat_word_progress(curve, p) * count as f32).floor() as usize + 1).min(count)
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
    GrossBeatFx,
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
    PaletteCopyFx,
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
            Glitch => "Max Headroom",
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
            GrossBeatFx => "Gross Beat (tempo)",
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
            ChromaKey => "Chroma Key",
            PaletteCopyFx => "Copy Color Grading",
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
            | RollingShutter | ZoomBlur | MotionBlur | GrossBeatFx => "Só vídeo",
            Negative | Posterize | Threshold | HueRotate | Neon | Solarize | DuotonePurple
            | Tritone | GradientMap | Sepia | EdgeNeon | Sobel | Emboss | ExposureFx
            | LevelsFx | CurvesFx | ColorBalanceFx | RecolorFx | TemperatureFx | VibranceFx
            | BlackWhiteFx | DesaturateFx | PhotoFilterFx | ChannelMixerFx | SelectiveColorFx
            | ShadowsHighlightsFx | HdrFx | EqualizeFx | QuantizeFx | GameBoyPalette
            | CgaPalette | DitherBayer | DitherFloyd | Halftone | Ascii | ChannelRed
            | ChannelGreen | ChannelBlue | ChromaKey | PaletteCopyFx | BlurFx | SharpenFx => "Cor e ajustes",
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
            RollingShutter, ZoomBlur, MotionBlur, GrossBeatFx,
            Negative, Posterize, Threshold, HueRotate, Neon, Solarize, DuotonePurple, Tritone,
            GradientMap, Sepia, EdgeNeon, Sobel, Emboss, ExposureFx, LevelsFx, CurvesFx,
            ColorBalanceFx, RecolorFx, TemperatureFx, VibranceFx, BlackWhiteFx, DesaturateFx,
            PhotoFilterFx, ChannelMixerFx, SelectiveColorFx, ShadowsHighlightsFx, HdrFx,
            EqualizeFx, QuantizeFx, GameBoyPalette, CgaPalette, DitherBayer, DitherFloyd,
            Halftone, Ascii, ChannelRed, ChannelGreen, ChannelBlue, ChromaKey, PaletteCopyFx, BlurFx, SharpenFx,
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
                | EffectKind::GrossBeatFx
        )
    }
}

fn default_mask_size() -> f32 { 0.8 }

fn default_params() -> [f32; 3] {
    [50.0, 50.0, 100.0]
}


/// Referência de coloração extraída de uma imagem (print de filme,
/// foto...): estatísticas Lab (Reinhard) + paleta dominante +
/// miniatura. Fica guardada no efeito — depois de extrair, o
/// arquivo original pode sumir que a coloração continua valendo;
/// o caminho é só pra mostrar de onde veio.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PaletteRef {
    /// Nome do arquivo de referência (pra mostrar no painel).
    #[serde(default)]
    pub name: String,
    /// Caminho original, só informativo.
    #[serde(default)]
    pub path: String,
    /// Média Lab da referência.
    pub mean: [f32; 3],
    /// Desvio-padrão Lab da referência.
    pub std: [f32; 3],
    /// Cores dominantes (RGB), da mais presente pra menos.
    #[serde(default)]
    pub palette: Vec<[u8; 3]>,
    /// Peso de cada cor da paleta (fração da imagem, soma ~1).
    #[serde(default)]
    pub weights: Vec<f32>,
    #[serde(default)]
    pub thumb_w: u32,
    #[serde(default)]
    pub thumb_h: u32,
    /// Miniatura RGB crua em base64 (thumb_w x thumb_h x 3 bytes).
    #[serde(default)]
    pub thumb_b64: String,
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    out
}

pub fn b64_decode(s: &str) -> Vec<u8> {
    let val = |c: u8| -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let bytes: Vec<u8> = s.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        if chunk.len() < 2 { break; }
        let v: Vec<Option<u32>> = chunk.iter().map(|&c| val(c)).collect();
        let n = (v[0].unwrap_or(0) << 18)
            | (v[1].unwrap_or(0) << 12)
            | (v.get(2).copied().flatten().unwrap_or(0) << 6)
            | v.get(3).copied().flatten().unwrap_or(0);
        out.push((n >> 16) as u8);
        if chunk.len() > 2 && chunk[2] != b'=' { out.push((n >> 8) as u8); }
        if chunk.len() > 3 && chunk[3] != b'=' { out.push(n as u8); }
    }
    out
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct EffectInstance {
    pub kind: EffectKind,
    pub intensity: f32,
    pub enabled: bool,
    /// Ajustes próprios do efeito (0..100): [velocidade/variação,
    /// tamanho/detalhe, mistura com o original].
    #[serde(default = "default_params")]
    pub params: [f32; 3],
    /// Mesclagem do resultado do efeito sobre o frame de entrada
    /// (estilo Photoshop, igual à da camada). Normal = comportamento
    /// clássico, sem compor.
    #[serde(default)]
    pub blend: BlendMode,
    /// Referência da Copy Color Grading:
    /// estatísticas + paleta extraídas da imagem escolhida.
    /// None = ainda não escolheu (efeito não faz nada).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette: Option<PaletteRef>,
}

impl EffectInstance {
    pub fn new(kind: EffectKind, intensity: f32) -> Self {
        Self { kind, intensity, enabled: true, params: default_params(), blend: BlendMode::Normal, palette: None }
    }
}

impl EffectKind {
    /// Nomes dos ajustes próprios de cada efeito (estilo Clipchamp).
    pub fn param_names(self) -> [&'static str; 3] {
        use EffectKind::*;
        match self {
            Posterize | QuantizeFx => ["Níveis", "Contraste", "Mistura"],
            Threshold => ["Limiar", "Suavidade", "Mistura"],
            Pixelate => ["Velocidade", "Tamanho do pixel", "Mistura"],
            Glitch | Datamosh | Databending | SignalCorruption | GlitchBars => {
                ["Velocidade", "Tamanho dos blocos", "Mistura"]
            }
            RgbSplit | ChromaticRadial => ["Velocidade", "Distância RGB", "Mistura"],
            Vhs | VhsJitter | Crt | Scanlines | Interlace => {
                ["Velocidade", "Espaçamento", "Mistura"]
            }
            Grain | FilmGrain | TvStatic => ["Velocidade", "Tamanho do grão", "Mistura"],
            Echo | GhostBlend | FeedbackZoom | MotionBlur | ZoomBlur => {
                ["Velocidade", "Comprimento do rastro", "Mistura"]
            }
            HueRotate | HueByLine | Acid => ["Velocidade", "Giro de matiz", "Mistura"],
            RecolorFx => ["Matiz", "Saturação", "Mistura"],
            GrossBeatFx => ["Preset", "Tamanho do ciclo", "Mistura"],
            ChromaKey => ["Matiz da cor-chave", "Tolerância", "Suavidade"],
            PaletteCopyFx => ["Força da paleta", "Brilho da referência", "Mistura"],
            ExposureFx | LevelsFx | CurvesFx | ColorBalanceFx | TemperatureFx
            | VibranceFx | ShadowsHighlightsFx | HdrFx => ["Variação", "Força da cor", "Mistura"],
            BlurFx | SharpenFx => ["Variação", "Raio", "Mistura"],
            Halftone | Ascii | DitherBayer | DitherFloyd => ["Variação", "Tamanho da célula", "Mistura"],
            Wave | Ripple | Twirl | Warp | Bulge | Pinch | Melt | Fisheye => {
                ["Velocidade", "Tamanho da onda", "Mistura"]
            }
            Shake | Strobe | Flicker | RollingShutter | ZoomPulse => {
                ["Velocidade", "Amplitude", "Mistura"]
            }
            _ => ["Velocidade", "Tamanho / detalhe", "Mistura"],
        }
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
fn default_join_transition_dur() -> f64 {
    0.5
}
fn default_transition_dur() -> f64 {
    0.45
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

/// Modo de mesclagem da camada (estilo Photoshop, igual ao photo).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlendMode {
    #[default]
    Normal,
    Dissolve,
    Darken,
    Multiply,
    ColorBurn,
    LinearBurn,
    DarkerColor,
    Lighten,
    Screen,
    ColorDodge,
    LinearDodge,
    LighterColor,
    Overlay,
    SoftLight,
    HardLight,
    VividLight,
    LinearLight,
    PinLight,
    HardMix,
    Difference,
    Exclusion,
    Subtract,
    Divide,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

impl BlendMode {
    pub fn label(&self) -> &'static str {
        match self {
            BlendMode::Normal => "Normal",
            BlendMode::Dissolve => "Dissolver",
            BlendMode::Darken => "Escurecer",
            BlendMode::Multiply => "Multiplicar",
            BlendMode::ColorBurn => "Subexpor cor",
            BlendMode::LinearBurn => "Subexpor linear",
            BlendMode::DarkerColor => "Cor mais escura",
            BlendMode::Lighten => "Clarear",
            BlendMode::Screen => "Tela",
            BlendMode::ColorDodge => "Sobreexpor cor",
            BlendMode::LinearDodge => "Sobreexpor linear",
            BlendMode::LighterColor => "Cor mais clara",
            BlendMode::Overlay => "Sobrepor",
            BlendMode::SoftLight => "Luz suave",
            BlendMode::HardLight => "Luz direta",
            BlendMode::VividLight => "Luz vívida",
            BlendMode::LinearLight => "Luz linear",
            BlendMode::PinLight => "Luz de pino",
            BlendMode::HardMix => "Mistura sólida",
            BlendMode::Difference => "Diferença",
            BlendMode::Exclusion => "Exclusão",
            BlendMode::Subtract => "Subtrair",
            BlendMode::Divide => "Dividir",
            BlendMode::Hue => "Matiz",
            BlendMode::Saturation => "Saturação",
            BlendMode::Color => "Cor",
            BlendMode::Luminosity => "Luminosidade",
        }
    }
    pub fn all() -> &'static [BlendMode] {
        use BlendMode::*;
        &[
            Normal, Dissolve, Darken, Multiply, ColorBurn, LinearBurn, DarkerColor, Lighten,
            Screen, ColorDodge, LinearDodge, LighterColor, Overlay, SoftLight, HardLight,
            VividLight, LinearLight, PinLight, HardMix, Difference, Exclusion, Subtract, Divide,
            Hue, Saturation, Color, Luminosity,
        ]
    }
}

/// Keyframe de animação do clipe (escala/posição/opacidade).
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Keyframe {
    pub t: f64, // segundos dentro do clipe
    pub scale: f32,
    pub x: f32,
    pub y: f32,
    pub opacity: f32,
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
    /// Mídia com canal alpha de verdade (WebM VP9 transparente,
    /// PNG/GIF com transparência): a prévia/exportação precisam
    /// decodificar o alpha e compor sobre a camada de baixo.
    #[serde(default)]
    pub has_alpha: bool,
    /// Codec de vídeo da fonte ("vp9", "h264"...), do probe.
    /// VP9 com alpha só entrega o alpha pelo decoder libvpx-vp9.
    #[serde(default)]
    pub video_codec: String,
    pub in_sec: f64,
    pub out_sec: f64,
    #[serde(default = "default_speed")]
    pub speed: f64,
    /// Curva de velocidade desenhada (ramp): pontos
    /// [x 0..1 do trecho, multiplicador 0..3] sobre `speed`.
    /// Vazia = velocidade reta. Tempo remapeado pela integral.
    #[serde(default)]
    pub speed_curve: Vec<[f32; 2]>,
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
    /// Fonte do texto: caminho de uma fonte instalada no
    /// computador; vazio = fonte bitmap cybergrunge embutida.
    #[serde(default)]
    pub text_font: String,
    #[serde(default)]
    pub text_preset: TextPreset,
    /// Clipe de texto gerado com fundo transparente (só o texto
    /// sobre o vídeo de baixo). false = fundo escuro opaco.
    /// Brat ignora: a capa é verde sempre.
    #[serde(default)]
    pub text_transparent_bg: bool,
    /// Modo das palavras do Brat (só vale com preset Brat).
    #[serde(default)]
    pub brat_mode: BratMode,
    /// Curva de automação da velocidade das palavras do Brat:
    /// pontos [progresso 0..1, velocidade 0..3] ordenados por x.
    /// Vazia = ritmo reto (projeto antigo abre assim).
    #[serde(default)]
    pub brat_curve: Vec<[f32; 2]>,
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
    /// Duração da transição de entrada (início do clipe; no
    /// primeiro da V1 é a transição do início da timeline).
    #[serde(default = "default_transition_dur")]
    pub transition_dur: f64,
    /// Transição na junção com o clipe anterior da V1 (0.38):
    /// fica no clipe que entra; durante `join_transition_dur`
    /// segundos a partir do início dele, os dois clipes se
    /// misturam. None = corte seco, como sempre foi.
    #[serde(default)]
    pub join_transition: Transition,
    #[serde(default = "default_join_transition_dur")]
    pub join_transition_dur: f64,
    /// Overlap estilo FL Studio (0.39.01): segundos que este
    /// clipe da V1 se sobrepõe ao anterior. O início dele recua
    /// esse tanto pra dentro do anterior e a região sobreposta
    /// vira crossfade (vídeo + áudio) do tamanho do overlap,
    /// com as curvas em X desenhadas na timeline. 0 = corte seco
    /// sequencial, como sempre foi.
    #[serde(default)]
    pub overlap_prev: f64,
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
    /// Trilha: 0=V1 (base), 1=V2, 2=V3, 5=V4, 6=V5
    /// (sobrepostas), 3=A2, 4=A3, 7=A4, 8=A5 (áudio extra).
    /// Valores antigos mantidos: projeto salvo antes das
    /// trilhas novas abre igual (A1 é a faixa do áudio da base,
    /// sem clipe próprio).
    #[serde(default)]
    pub track: u8,
    /// Início absoluto na timeline p/ trilhas sobrepostas (segundos)
    #[serde(default)]
    pub start_time: f64,
    #[serde(default)]
    pub keyframes: Vec<Keyframe>,
    /// Recorte livre: [esquerda, topo, direita, baixo] em fração 0..0.9
    #[serde(default)]
    pub crop: [f32; 4],
    /// Equalizador: [graves, médios, agudos] em dB (-12..12)
    #[serde(default)]
    pub eq: [f32; 3],
    #[serde(default)]
    pub compressor: bool,
    #[serde(default)]
    pub denoise: bool,
    #[serde(default)]
    pub normalize: bool,
    #[serde(default)]
    pub audio_visual: AudioVisual,
    /// Grupo (Ctrl+G): 0 = sem grupo; efeitos aplicados num membro
    /// valem pra todos do grupo.
    #[serde(default)]
    pub group: u64,
    /// Máscara da camada: 0 nenhuma, 1 retângulo, 2 círculo
    #[serde(default)]
    pub mask_shape: u8,
    /// Tamanho da máscara (fração do canvas, 0.1..1)
    #[serde(default = "default_mask_size")]
    pub mask_size: f32,
    /// Suavidade da borda da máscara (0..0.5)
    #[serde(default)]
    pub mask_feather: f32,
    /// Mutado: silêncio na prévia e na exportação (sem apagar o volume).
    #[serde(default)]
    pub muted: bool,
    /// Vínculo (duplicar vinculado): 0 = sem vínculo; cópias com o
    /// mesmo link_id são "o mesmo clipe" — editar uma (efeitos,
    /// texto, cor, velocidade...) vale pra todas. Posição na
    /// timeline, trilha e in/out de cada cópia continuam próprios.
    #[serde(default)]
    pub link_id: u64,
    /// Fase dentro do trecho que repete (loop) no início do clipe:
    /// 0 normalmente; ao cortar um clipe em loop, a segunda metade
    /// guarda em que ponto do ciclo ela começa.
    #[serde(default)]
    pub loop_phase: f64,
    /// Velocidade muda o pitch junto (resample, chipmunk/grave).
    /// false = manter pitch (atempo), o comportamento clássico.
    #[serde(default)]
    pub pitch_follow: bool,
    /// Fundo do Chroma Key: o que entra atrás do recorte.
    /// Projeto antigo abre transparente, como sempre foi.
    #[serde(default)]
    pub chroma_bg_mode: ChromaBgMode,
    /// Arquivo da mídia de fundo (imagem/vídeo/GIF).
    #[serde(default)]
    pub chroma_bg_path: PathBuf,
    #[serde(default)]
    pub chroma_bg_kind: MediaKind,
    /// Duração da mídia de fundo (loop quando é mais curta
    /// que o clipe). 0 = imagem/estática.
    #[serde(default)]
    pub chroma_bg_duration: f64,
    #[serde(default = "default_chroma_bg_color")]
    pub chroma_bg_color: [u8; 3],
}

/// Trilhas de vídeo sobrepostas, de baixo pra cima (V2..V5).
pub const OVERLAY_VIDEO_TRACKS: [u8; 4] = [1, 2, 5, 6];
/// Trilhas de áudio extra (A2..A5; A1 é o áudio da base V1).
pub const EXTRA_AUDIO_TRACKS: [u8; 4] = [3, 4, 7, 8];

pub fn is_overlay_video_track(track: u8) -> bool {
    OVERLAY_VIDEO_TRACKS.contains(&track)
}
pub fn is_extra_audio_track(track: u8) -> bool {
    EXTRA_AUDIO_TRACKS.contains(&track)
}
/// Ordem de empilhamento das camadas de vídeo (V2 embaixo, V5 no topo).
pub fn track_stack_order(track: u8) -> u8 {
    match track {
        1 => 1,
        2 => 2,
        5 => 3,
        6 => 4,
        _ => 0,
    }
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
            has_alpha: false,
            video_codec: String::new(),
            in_sec: 0.0,
            out_sec,
            speed: 1.0,
            speed_curve: Vec::new(),
            volume: 1.0,
            effects: Vec::new(),
            text: String::new(),
            text_size: 48.0,
            text_pos: TextPos::Bottom,
            text_color: [255, 255, 255],
            text_bg: false,
            text_anim: TextAnim::None,
            text_font: String::new(),
            text_preset: TextPreset::None,
            text_transparent_bg: false,
            brat_mode: BratMode::WordByWord,
            brat_curve: Vec::new(),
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
            transition_dur: default_transition_dur(),
            join_transition: Transition::None,
            join_transition_dur: default_join_transition_dur(),
            overlap_prev: 0.0,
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
            track: 0,
            start_time: 0.0,
            keyframes: Vec::new(),
            crop: [0.0; 4],
            eq: [0.0; 3],
            compressor: false,
            denoise: false,
            normalize: false,
            audio_visual: AudioVisual::Wave,
            mask_shape: 0,
            mask_size: 0.8,
            mask_feather: 0.05,
            group: 0,
            muted: false,
            link_id: 0,
            loop_phase: 0.0,
            pitch_follow: false,
            chroma_bg_mode: ChromaBgMode::Transparent,
            chroma_bg_path: PathBuf::new(),
            chroma_bg_kind: MediaKind::Video,
            chroma_bg_duration: 0.0,
            chroma_bg_color: default_chroma_bg_color(),
        }
    }
    /// Clipe de texto de um gerador: nasce na trilha sobreposta
    /// `track` (V2/V3) começando em `start_time`, 4s de duração
    /// (ajustável pelas bordas como clipe normal — a "fonte" é
    /// longa, então estica sem loop). `transparent` é o toggle
    /// do painel; Brat mantém o fundo verde da capa sempre.
    pub fn new_text(
        id: u64,
        preset: TextPreset,
        track: u8,
        start_time: f64,
        transparent: bool,
    ) -> Self {
        let mut clip = Self::new(id, PathBuf::new(), MediaKind::Text, 3600.0, 1920, 1080, false);
        clip.name = preset.label().to_string();
        clip.out_sec = 4.0;
        // texto gerado NUNCA nasce na V1: V2 livre, senão V3
        // (quem chama escolhe via free_overlay_track; aqui é a
        // trava final) e sem vínculo/grupo com a base
        clip.track = if is_overlay_video_track(track) { track } else { 1 };
        clip.link_id = 0;
        clip.group = 0;
        clip.start_time = start_time.max(0.0);
        clip.text = if preset == TextPreset::Brat {
            "brat".into()
        } else {
            "seu texto aqui".into()
        };
        clip.text_transparent_bg = transparent && preset != TextPreset::Brat;
        clip.apply_text_preset(preset);
        clip
    }
    /// Integral de 1/curva de 0 até x (curva vazia = x).
    fn speed_curve_integral(&self, x: f32) -> f64 {
        if self.speed_curve.is_empty() {
            return x as f64;
        }
        let steps = 64;
        let mut acc = 0.0f64;
        let mut prev = 1.0 / brat_speed_at(&self.speed_curve, 0.0) as f64;
        for i in 1..=steps {
            let xi = x * i as f32 / steps as f32;
            let v = 1.0 / brat_speed_at(&self.speed_curve, xi) as f64;
            acc += (prev + v) * 0.5 * (x as f64 / steps as f64);
            prev = v;
        }
        acc
    }
    pub fn duration(&self) -> f64 {
        let seg = self.out_sec - self.in_sec;
        (seg / self.speed.max(0.05) * self.speed_curve_integral(1.0)).max(0.05)
    }
    /// Velocidade efetiva média (áudio/exportação por trecho).
    pub fn effective_speed(&self) -> f64 {
        let seg = (self.out_sec - self.in_sec).max(0.05);
        seg / self.duration()
    }
    /// Segundos de fonte decorridos no tempo local, com a curva
    /// de velocidade (inverte a integral por bisseção).
    pub fn source_elapsed_at(&self, local_t: f64) -> f64 {
        if self.speed_curve.is_empty() {
            return local_t.max(0.0) * self.speed.max(0.05);
        }
        let seg = (self.out_sec - self.in_sec).max(0.05);
        let target = local_t.max(0.0) * self.speed.max(0.05) / seg;
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        for _ in 0..24 {
            let mid = (lo + hi) / 2.0;
            if self.speed_curve_integral(mid) < target {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        ((lo + hi) / 2.0) as f64 * seg
    }

    /// Trecho da fonte que repete quando o clipe é esticado além
    /// do fim dela: [in_sec, source_duration). None pra imagem
    /// (estática, só estica) e quando o trecho é inválido.
    pub fn loop_segment_len(&self) -> Option<f64> {
        if matches!(self.kind, MediaKind::Image | MediaKind::Text) {
            return None;
        }
        let seg = self.source_duration - self.in_sec;
        if seg > 0.05 {
            Some(seg)
        } else {
            None
        }
    }

    /// Esticado além do fim da fonte: o trecho repete em loop
    /// (vídeo de 6s arrastado até 2min toca o mesmo trecho várias
    /// vezes). out_sec pode passar de source_duration.
    pub fn is_looping(&self) -> bool {
        self.loop_segment_len().is_some() && self.out_sec > self.source_duration + 0.001
    }

    /// O trecho [in_sec, fim da fonte) repete a partir de
    /// loop_phase — vale também pro pedaço cortado de um clipe
    /// em loop que ficou mais curto que o trecho (out_sec já
    /// não passa do fim da fonte, mas a fase continua mandando
    /// onde na fonte o pedaço começa e onde ele dá wrap).
    pub fn loop_active(&self) -> bool {
        self.loop_segment_len().is_some() && (self.is_looping() || self.loop_phase > 0.001)
    }

    /// Maior out_sec permitido ao esticar (borda/slider): bem além
    /// da fonte, pro loop poder repetir muitas vezes.
    pub fn max_out_sec(&self) -> f64 {
        (self.source_duration * 40.0).clamp(180.0, 3600.0).max(self.out_sec)
    }

    /// Tempo na fonte correspondente ao tempo local do clipe,
    /// com wrap do loop: local além do fim do trecho volta pro
    /// in_sec e repete. Reverso em loop inverte cada repetição.
    pub fn source_time_at(&self, local_t: f64) -> f64 {
        let elapsed = self.source_elapsed_at(local_t);
        if self.loop_active() {
            let seg = self.loop_segment_len().unwrap();
            let phase = (self.loop_phase + elapsed).rem_euclid(seg);
            if self.reverse {
                // fim do trecho descendo; clamp pra não cair no
                // frame exato do fim (que é o começo da próxima)
                (self.source_duration - phase).min(self.source_duration - 0.001)
            } else {
                self.in_sec + phase
            }
        } else if self.reverse {
            (self.out_sec - elapsed).clamp(self.in_sec, self.out_sec)
        } else {
            (self.in_sec + elapsed).min(self.out_sec.max(self.in_sec))
        }
    }

    /// Tempos locais onde cada repetição do loop começa (pra
    /// desenhar as marquinhas na timeline). Vazio sem loop.
    pub fn loop_boundaries(&self) -> Vec<f64> {
        if !self.is_looping() {
            return Vec::new();
        }
        let seg = self.loop_segment_len().unwrap();
        let step = seg / self.speed.max(0.05);
        let dur = self.duration();
        let mut out = Vec::new();
        // primeira repetição pode vir antes (fase do corte)
        let first = ((seg - self.loop_phase.rem_euclid(seg)) % seg) / self.speed.max(0.05);
        let mut t = if first < 0.001 { step } else { first };
        // teto pra não desenhar milhares de linhas num clipe gigante
        while t < dur - 0.01 && out.len() < 500 {
            out.push(t);
            t += step;
        }
        out
    }

    /// Copia a "edição" deste clipe pra outro (vínculo): efeitos,
    /// texto, cor, velocidade, volume, máscara, EQ etc. NÃO copia
    /// posição/trilha/in/out/duração — cada cópia fica onde está.
    pub fn copy_edit_to(&self, other: &mut Clip) {
        other.speed = self.speed;
        other.speed_curve = self.speed_curve.clone();
        other.pitch_follow = self.pitch_follow;
        other.volume = self.volume;
        other.muted = self.muted;
        other.effects = self.effects.clone();
        other.text = self.text.clone();
        other.text_size = self.text_size;
        other.text_pos = self.text_pos;
        other.text_color = self.text_color;
        other.text_bg = self.text_bg;
        other.text_anim = self.text_anim;
        other.text_font = self.text_font.clone();
        other.text_preset = self.text_preset;
        other.text_transparent_bg = self.text_transparent_bg;
        other.brightness = self.brightness;
        other.contrast = self.contrast;
        other.saturation = self.saturation;
        other.exposure = self.exposure;
        other.gamma = self.gamma;
        other.temperature = self.temperature;
        other.tint = self.tint;
        other.vibrance = self.vibrance;
        other.shadows = self.shadows;
        other.highlights = self.highlights;
        other.black_point = self.black_point;
        other.white_point = self.white_point;
        other.hue = self.hue;
        other.fade_in = self.fade_in;
        other.fade_out = self.fade_out;
        other.transition = self.transition;
        other.transition_dur = self.transition_dur;
        other.join_transition = self.join_transition;
        other.join_transition_dur = self.join_transition_dur;
        other.fit = self.fit;
        other.rotation = self.rotation;
        other.flip_h = self.flip_h;
        other.flip_v = self.flip_v;
        other.crop_zoom = self.crop_zoom;
        other.transform_scale = self.transform_scale;
        other.transform_x = self.transform_x;
        other.transform_y = self.transform_y;
        other.reverse = self.reverse;
        other.opacity = self.opacity;
        other.blend = self.blend;
        other.keyframes = self.keyframes.clone();
        other.crop = self.crop;
        other.eq = self.eq;
        other.compressor = self.compressor;
        other.denoise = self.denoise;
        other.normalize = self.normalize;
        other.audio_visual = self.audio_visual;
        other.mask_shape = self.mask_shape;
        other.mask_size = self.mask_size;
        other.mask_feather = self.mask_feather;
        other.chroma_bg_mode = self.chroma_bg_mode;
        other.chroma_bg_path = self.chroma_bg_path.clone();
        other.chroma_bg_kind = self.chroma_bg_kind;
        other.chroma_bg_duration = self.chroma_bg_duration;
        other.chroma_bg_color = self.chroma_bg_color;
    }
    /// Clipe sintético da mídia de fundo do Chroma Key, pra
    /// decodificar igual a qualquer mídia (prévia/exportação).
    /// Vídeo/GIF mais curto que o clipe repete em loop: a
    /// "fonte" é a mídia e o trecho estica além dela.
    pub fn chroma_bg_clip(&self) -> Option<Clip> {
        if self.chroma_bg_mode != ChromaBgMode::Media
            || self.chroma_bg_path.as_os_str().is_empty()
            || !self.has_effect(EffectKind::ChromaKey)
        {
            return None;
        }
        let dur = self.chroma_bg_duration;
        let mut bg = Clip::new(
            self.id | (1u64 << 63),
            self.chroma_bg_path.clone(),
            self.chroma_bg_kind,
            dur,
            self.source_w.max(16),
            self.source_h.max(16),
            false,
        );
        bg.fit = FitMode::Fill;
        if matches!(self.chroma_bg_kind, MediaKind::Video | MediaKind::Gif) && dur > 0.05 {
            bg.source_duration = dur;
            bg.in_sec = 0.0;
            // estica além da fonte: loop_segment_len/is_looping
            // fazem o tempo dar wrap e os streams reabrirem
            bg.out_sec = dur + self.duration() + 1.0;
        }
        Some(bg)
    }
    pub fn has_effect(&self, kind: EffectKind) -> bool {
        self.effects.iter().any(|e| e.kind == kind && e.enabled)
    }
    /// Coloca mais uma instância do efeito no fim da pilha (pode repetir).
    pub fn add_effect(&mut self, kind: EffectKind) {
        let mut e = EffectInstance::new(kind, 60.0);
        if kind == EffectKind::ChromaKey {
            e.params = [33.0, 35.0, 20.0]; // verde, tolerância, suavidade
            e.intensity = 100.0;
        }
        if kind == EffectKind::PaletteCopyFx {
            // força da paleta, brilho da referência, mistura
            e.params = [55.0, 50.0, 100.0];
            e.intensity = 85.0;
        }
        self.effects.push(e);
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
    /// Aplica um gerador de texto: ajusta posição/cor/animação
    /// pro estilo e guarda o preset (o desenho especial fica em
    /// effects::process_clip_frame). Não mexe no texto escrito.
    pub fn apply_text_preset(&mut self, preset: TextPreset) {
        self.text_preset = preset;
        match preset {
            TextPreset::None => {}
            TextPreset::TickerTape | TextPreset::NewsBanner => {
                self.text_pos = TextPos::Bottom;
                self.text_color = [255, 255, 255];
                self.text_bg = false;
                self.text_anim = TextAnim::None;
            }
            TextPreset::Brat => {
                self.text_pos = TextPos::Center;
                self.text_color = [0, 0, 0];
                self.text_bg = false;
                self.text_anim = TextAnim::None;
                self.text_size = self.text_size.max(72.0);
            }
            _ => {
                self.text_pos = TextPos::Center;
                self.text_anim = TextAnim::None;
                self.text_size = self.text_size.max(56.0);
            }
        }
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
    /// Tamanho personalizado (só vale com format == Custom).
    /// Salvo no projeto (.cgv/autosave); projeto antigo abre no padrão.
    #[serde(default = "default_custom_width")]
    pub custom_width: u32,
    #[serde(default = "default_custom_height")]
    pub custom_height: u32,
    pub clips: Vec<Clip>,
}

fn default_custom_width() -> u32 { 1920 }
fn default_custom_height() -> u32 { 1080 }

impl Default for Project {
    fn default() -> Self {
        Self {
            version: 1,
            format: CanvasFormat::Wide,
            custom_width: default_custom_width(),
            custom_height: default_custom_height(),
            clips: Vec::new(),
        }
    }
}

/// Ganhos do crossfade do overlap no progresso k (0..1):
/// (quem sai, quem entra) — 1->0 e 0->1, soma sempre 1
/// (curvas em X do FL Studio). Vídeo, áudio e desenho das
/// curvas usam a mesma matemática.
pub fn crossfade_gains(k: f64) -> (f64, f64) {
    let k = k.clamp(0.0, 1.0);
    (1.0 - k, k)
}

impl Project {
    /// Tamanho de exportação do canvas: personalizado sai exato
    /// (normalizado pra par), independente do HD/720p — qualidade
    /// com caixa própria (2007, WhatsApp, 144p...) continua
    /// limitando por cima em render::quality_size.
    pub fn canvas_export_size(&self, hd: bool) -> (u32, u32) {
        if self.format == CanvasFormat::Custom {
            normalize_custom_size(self.custom_width, self.custom_height)
        } else {
            self.format.export_size(hd)
        }
    }
    /// Tamanho pela resolução escolhida (índice em
    /// render::RESOLUTION_NAMES): o lado menor do formato vira
    /// o alvo (1080p em 9:16 = 1080x1920, em 16:9 = 1920x1080,
    /// 32bits = lado menor com 32px). Personalizado manda e
    /// ignora a resolução.
    pub fn canvas_resolution_size(&self, resolution: usize) -> (u32, u32) {
        if self.format == CanvasFormat::Custom {
            return normalize_custom_size(self.custom_width, self.custom_height);
        }
        let (bw, bh) = self.format.export_size(true);
        crate::render::resolution_size(bw, bh, resolution)
    }
    /// Prévia proporcional ao personalizado, maior lado <= 480.
    pub fn canvas_preview_size(&self) -> (u32, u32) {
        if self.format != CanvasFormat::Custom {
            return self.format.preview_size();
        }
        let (w, h) = normalize_custom_size(self.custom_width, self.custom_height);
        let scale = (480.0 / w.max(h) as f32).min(1.0);
        let pw = ((w as f32 * scale).round() as u32).max(16);
        let ph = ((h as f32 * scale).round() as u32).max(16);
        (pw - pw % 2, ph - ph % 2)
    }
    pub fn canvas_label(&self) -> String {
        if self.format == CanvasFormat::Custom {
            let (w, h) = normalize_custom_size(self.custom_width, self.custom_height);
            format!("Personalizado {w}×{h}")
        } else {
            self.format.label().to_string()
        }
    }
    /// Overlap efetivo do clipe `idx` da V1 com o anterior:
    /// o `overlap_prev` dele limitado pra nunca engolir um dos
    /// dois clipes (no máximo 95% do menor). 0 fora da V1 ou
    /// no primeiro clipe da base.
    pub fn overlap_of(&self, idx: usize) -> f64 {
        let Some(clip) = self.clips.get(idx) else { return 0.0 };
        if clip.track != 0 || clip.overlap_prev <= 0.001 {
            return 0.0;
        }
        let Some(prev) = self.prev_base_clip(idx) else { return 0.0 };
        let max = (self.clips[prev].duration().min(clip.duration()) * 0.95).max(0.0);
        clip.overlap_prev.clamp(0.0, max)
    }
    /// Define o overlap do clipe `idx` com o anterior da V1 e
    /// sincroniza o crossfade: overlap > 0 liga a transição de
    /// junção como Fade (se estava nenhuma) com duração igual
    /// ao overlap; overlap 0 desfaz o Fade automático. Devolve
    /// o overlap efetivo aplicado.
    pub fn set_overlap_prev(&mut self, idx: usize, secs: f64) -> f64 {
        if self.clips.get(idx).map(|c| c.track) != Some(0)
            || self.prev_base_clip(idx).is_none()
        {
            return 0.0;
        }
        let secs = if secs < 0.03 { 0.0 } else { secs };
        self.clips[idx].overlap_prev = secs;
        let eff = self.overlap_of(idx);
        self.clips[idx].overlap_prev = eff;
        let clip = &mut self.clips[idx];
        if eff > 0.001 {
            if clip.join_transition == Transition::None {
                clip.join_transition = Transition::Fade;
            }
            clip.join_transition_dur = eff;
        } else if clip.join_transition == Transition::Fade {
            clip.join_transition = Transition::None;
        }
        eff
    }
    /// Regiões de overlap pra desenhar as curvas em X:
    /// (trilha, início, fim) — V1 pelo overlap_prev de cada
    /// clipe que entra e trilhas sobrepostas (V2/V3/A2/A3) pela
    /// interseção de clipes vizinhos da mesma trilha.
    pub fn overlap_regions(&self) -> Vec<(u8, f64, f64)> {
        let mut regions = Vec::new();
        for (i, clip) in self.clips.iter().enumerate() {
            if clip.track == 0 {
                let ov = self.overlap_of(i);
                if ov > 0.001 {
                    let start = self.clip_start(i);
                    regions.push((0, start, start + ov));
                }
            }
        }
        for track in OVERLAY_VIDEO_TRACKS.into_iter().chain(EXTRA_AUDIO_TRACKS) {
            let mut lane: Vec<(f64, f64)> = self
                .clips
                .iter()
                .filter(|c| c.track == track)
                .map(|c| (c.start_time, c.start_time + c.duration()))
                .collect();
            lane.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            for w in lane.windows(2) {
                let (a, b) = (w[0], w[1]);
                if b.0 < a.1 - 0.001 {
                    regions.push((track, b.0, a.1.min(b.1)));
                }
            }
        }
        regions
    }
    /// Duração da trilha base (V1, sequencial com overlaps).
    pub fn base_duration(&self) -> f64 {
        let mut end = 0.0f64;
        for (i, clip) in self.clips.iter().enumerate() {
            if clip.track == 0 {
                end = self.clip_start(i) + clip.duration();
            }
        }
        end
    }
    pub fn total_duration(&self) -> f64 {
        let overlay_end = self
            .clips
            .iter()
            .filter(|c| c.track > 0)
            .map(|c| c.start_time + c.duration())
            .fold(0.0f64, f64::max);
        self.base_duration().max(overlay_end)
    }
    /// Clipe da trilha base no tempo t. Na região de overlap
    /// quem manda é o clipe que entra (o anterior entra pela
    /// mistura do crossfade de junção).
    pub fn clip_at(&self, t: f64) -> Option<(usize, f64, f64)> {
        let base: Vec<usize> = self
            .clips
            .iter()
            .enumerate()
            .filter(|(_, c)| c.track == 0)
            .map(|(i, _)| i)
            .collect();
        for (pos, &i) in base.iter().enumerate() {
            let start = self.clip_start(i);
            let d = self.clips[i].duration();
            let next_start = base
                .get(pos + 1)
                .map(|&n| self.clip_start(n))
                .unwrap_or(f64::INFINITY);
            if (t >= start && t < next_start) || pos == base.len() - 1 {
                if pos == base.len() - 1 && t < start {
                    // antes do último (overlap grande): cai no anterior
                    continue;
                }
                return Some((i, start, (t - start).clamp(0.0, d)));
            }
        }
        // t antes do primeiro início possível: primeiro clipe
        base.first().map(|&i| (i, self.clip_start(i), 0.0))
    }
    pub fn clip_start(&self, idx: usize) -> f64 {
        if self.clips[idx].track > 0 {
            return self.clips[idx].start_time;
        }
        // sequencial, mas cada clipe recua o overlap dele pra
        // dentro do anterior (crossfade estilo FL)
        let mut start = 0.0f64;
        for (i, clip) in self.clips.iter().enumerate().take(idx + 1) {
            if clip.track != 0 {
                continue;
            }
            if i == idx {
                return start;
            }
            let next_ov = self
                .clips
                .iter()
                .enumerate()
                .skip(i + 1)
                .find(|(_, c)| c.track == 0)
                .map(|(n, _)| self.overlap_of(n))
                .unwrap_or(0.0);
            start += clip.duration() - next_ov;
        }
        start
    }
    /// Clipe anterior da trilha base (V1), se houver — é com ele
    /// que a transição de junção deste clipe mistura.
    pub fn prev_base_clip(&self, idx: usize) -> Option<usize> {
        if self.clips.get(idx).map(|c| c.track) != Some(0) {
            return None;
        }
        (0..idx).rev().find(|&i| self.clips[i].track == 0)
    }
    /// Progresso 0..1 da transição de junção do clipe `idx` no
    /// tempo local dele; None fora da janela da transição (sem
    /// transição, sem clipe anterior ou já passou a duração).
    pub fn join_transition_progress(&self, idx: usize, local_t: f64) -> Option<f32> {
        let clip = self.clips.get(idx)?;
        if clip.join_transition == Transition::None || local_t < 0.0 {
            return None;
        }
        self.prev_base_clip(idx)?;
        let dur = clip.join_transition_dur.clamp(0.05, 60.0);
        if local_t >= dur {
            return None;
        }
        Some((local_t / dur).clamp(0.0, 1.0) as f32)
    }
    /// Aplica (ou tira, com None) a transição no clipe `idx` da
    /// V1: se ele tem anterior, é a transição de junção; se é o
    /// primeiro da V1, vira transição de entrada (início da
    /// timeline, revela a partir do preto). Devolve false só
    /// fora da base ou índice inválido.
    pub fn set_join_transition(&mut self, idx: usize, kind: Transition, dur: f64) -> bool {
        if self.clips.get(idx).map(|c| c.track) != Some(0) {
            return false;
        }
        let is_first = self.prev_base_clip(idx).is_none();
        let clip = &mut self.clips[idx];
        if kind == Transition::None {
            clip.join_transition = Transition::None;
            clip.transition = Transition::None;
        } else if is_first {
            clip.transition = kind;
            clip.transition_dur = dur.clamp(0.1, 3.0);
            clip.join_transition = Transition::None;
        } else {
            clip.join_transition = kind;
            clip.join_transition_dur = dur.clamp(0.1, 3.0);
        }
        true
    }
    /// Alvo de transição mais perto do tempo `t`, SEM tolerância:
    /// o início da timeline (primeiro clipe da V1, em 0) e cada
    /// junção entre dois clipes da V1. Soltar/clicar em qualquer
    /// ponto da timeline cai no alvo mais próximo. None só sem
    /// nenhum clipe na V1. Overlays não contam.
    pub fn nearest_transition_target(&self, t: f64) -> Option<usize> {
        let mut best: Option<(usize, f64)> = None;
        for (i, clip) in self.clips.iter().enumerate() {
            if clip.track != 0 {
                continue;
            }
            let dist = (self.clip_start(i) - t).abs();
            if best.map_or(true, |(_, d)| dist < d) {
                best = Some((i, dist));
            }
        }
        best.map(|(i, _)| i)
    }
    /// Próxima trilha de vídeo livre no trecho [start, start+dur):
    /// V2 (1) se nenhum clipe dela sobrepõe o trecho, senão V3
    /// (2), senão None — é onde o clipe de texto gerado nasce.
    pub fn free_overlay_track(&self, start: f64, dur: f64) -> Option<u8> {
        OVERLAY_VIDEO_TRACKS.into_iter().find(|&track| {
            !self.clips.iter().any(|c| {
                c.track == track
                    && start < c.start_time + c.duration()
                    && c.start_time < start + dur
            })
        })
    }
    /// "Cobrir toda a timeline": estica o clipe `idx` até o fim
    /// do último conteúdo das OUTRAS trilhas/clipes (onde ainda
    /// tem informação), a partir do início dele. Não encolhe:
    /// se ele já passa desse fim, ou não há outro conteúdo,
    /// devolve false sem mexer. Respeita velocidade e o teto de
    /// esticar (loop/fonte longa).
    pub fn cover_timeline(&mut self, idx: usize) -> bool {
        if idx >= self.clips.len() {
            return false;
        }
        let start = self.clip_start(idx);
        let target_end = (0..self.clips.len())
            .filter(|&j| j != idx)
            .map(|j| self.clip_start(j) + self.clips[j].duration())
            .fold(0.0f64, f64::max);
        if target_end <= start + 0.05 {
            return false;
        }
        let clip = &mut self.clips[idx];
        if start + clip.duration() >= target_end - 0.001 {
            return false;
        }
        let want_out = clip.in_sec + (target_end - start) * clip.speed.max(0.05);
        clip.out_sec = want_out.min(clip.max_out_sec());
        true
    }
    /// Clipes sobrepostos (V2/V3) ativos no tempo t, em ordem de trilha.
    pub fn overlays_at(&self, t: f64) -> Vec<usize> {
        let mut v: Vec<usize> = self
            .clips
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                is_overlay_video_track(c.track)
                    && t >= c.start_time
                    && t < c.start_time + c.duration()
            })
            .map(|(i, _)| i)
            .collect();
        v.sort_by_key(|&i| track_stack_order(self.clips[i].track));
        v
    }
    /// Clipes de áudio fora da base ativos no tempo t (V2/V3 com
    /// áudio, A2 e A3) — os que a prévia/exportação mixam por cima.
    pub fn extra_audio_at(&self, t: f64) -> Vec<usize> {
        self.clips
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                c.track > 0
                    && c.has_audio
                    && !c.muted
                    && !c.reverse
                    && t >= c.start_time
                    && t < c.start_time + c.duration()
            })
            .map(|(i, _)| i)
            .collect()
    }
    /// Trilha de áudio livre no trecho: A2 se couber, senão A3.
    pub fn free_audio_track(&self, start: f64, dur: f64) -> u8 {
        EXTRA_AUDIO_TRACKS
            .into_iter()
            .find(|&track| {
                !self.clips.iter().any(|c| {
                    c.track == track
                        && start < c.start_time + c.duration()
                        && c.start_time < start + dur
                })
            })
            .unwrap_or(8) // todas ocupadas: A5 (sobrepõe, com crossfade)
    }
    /// Duplica o clipe idx logo depois dele. Vinculado: original e
    /// cópia ganham o mesmo link_id (novo, se o original ainda não
    /// tinha) e passam a ser "o mesmo clipe" — editar um edita
    /// todos. Normal: cópia independente (link_id zerado).
    ///
    /// Na V1, inserir logo depois na lista já coloca a cópia na
    /// sequência. Nas trilhas sobrepostas (V2/V3/A2/A3) a posição é
    /// o start_time, então a cópia começa no fim do original
    /// (respeitando a velocidade). Se ela colidir com clipes
    /// seguintes da mesma trilha, empurra só os que colidem — e os
    /// que colidirem com os empurrados — o mínimo pra não
    /// sobrepor (ripple só naquela trilha; as outras não mexem).
    pub fn duplicate_clip(&mut self, idx: usize, new_id: u64, linked: bool) -> Option<usize> {
        let mut clip = self.clips.get(idx)?.clone();
        clip.id = new_id;
        if linked {
            if self.clips[idx].link_id == 0 {
                let lid = self.clips.iter().map(|c| c.link_id).max().unwrap_or(0) + 1;
                self.clips[idx].link_id = lid;
            }
            clip.link_id = self.clips[idx].link_id;
        } else {
            clip.link_id = 0;
        }
        if clip.track > 0 {
            let new_start = self.clip_start(idx) + self.clips[idx].duration();
            clip.start_time = new_start;
            // seguintes da mesma trilha, em ordem de início
            let mut seguintes: Vec<usize> = self
                .clips
                .iter()
                .enumerate()
                .filter(|(i, c)| {
                    *i != idx && c.track == clip.track && c.start_time >= new_start - 1e-9
                })
                .map(|(i, _)| i)
                .collect();
            seguintes.sort_by(|&a, &b| {
                self.clips[a]
                    .start_time
                    .partial_cmp(&self.clips[b].start_time)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(a.cmp(&b))
            });
            let mut cursor = new_start + clip.duration();
            for i in seguintes {
                let start = self.clips[i].start_time;
                if start >= cursor - 1e-9 {
                    break; // daqui pra frente ninguém colide com a cópia
                }
                self.clips[i].start_time = cursor;
                cursor += self.clips[i].duration();
            }
        }
        self.clips.insert(idx + 1, clip);
        Some(idx + 1)
    }

    /// Propaga a edição do clipe sel pra todos os vinculados a ele
    /// (mesmo link_id). Posição/trilha/in/out de cada um não mudam.
    pub fn sync_linked_from(&mut self, sel: usize) {
        let Some(src) = self.clips.get(sel).cloned() else { return };
        if src.link_id == 0 {
            return;
        }
        for (i, c) in self.clips.iter_mut().enumerate() {
            if i != sel && c.link_id == src.link_id {
                src.copy_edit_to(c);
            }
        }
    }

    /// Quantas cópias vinculadas existem (incluindo ele mesmo).
    pub fn linked_count(&self, idx: usize) -> usize {
        let Some(c) = self.clips.get(idx) else { return 0 };
        if c.link_id == 0 {
            return 0;
        }
        self.clips.iter().filter(|x| x.link_id == c.link_id).count()
    }

    /// Índices da biblioteca de mídia: um por arquivo, na ordem em
    /// que cada caminho aparece pela primeira vez. Duplicar um
    /// clipe (vinculado ou não) não cria outra entrada — a
    /// biblioteca mostra a mídia, não as cópias da timeline. O
    /// índice devolvido é o da primeira cópia, que serve de
    /// representante pra miniatura, clique e arrastar.
    pub fn media_library_indices(&self) -> Vec<usize> {
        let mut seen: Vec<&PathBuf> = Vec::new();
        let mut indices = Vec::new();
        for (i, clip) in self.clips.iter().enumerate() {
            // clipe de texto gerado não é mídia de arquivo
            if clip.kind == MediaKind::Text {
                continue;
            }
            if !seen.contains(&&clip.path) {
                seen.push(&clip.path);
                indices.push(i);
            }
        }
        indices
    }


    /// Edição Dinâmica: remove trechos (tempos locais do clipe,
    /// em segundos de timeline) cortando vídeo e áudio juntos —
    /// o clipe vira os pedaços que sobram, encostados um no
    /// outro (a timeline compacta). Devolve quantos trechos
    /// saíram.
    pub fn remove_ranges_from_clip(
        &mut self,
        idx: usize,
        ranges: &[(f64, f64)],
        next_id: &mut u64,
    ) -> usize {
        let Some(clip) = self.clips.get(idx).cloned() else {
            return 0;
        };
        // pedaço novo nunca pode nascer com id de outro clipe:
        // preview/áudio são chaveados por id e id repetido faz
        // o trecho novo parecer o antigo (repetindo o começo)
        *next_id = (*next_id).max(self.clips.iter().map(|c| c.id).max().unwrap_or(0) + 1);
        let start_abs = self.clip_start(idx);
        let abs_cuts: Vec<(f64, f64)> =
            ranges.iter().map(|(a, b)| (start_abs + a, start_abs + b)).collect();
        let Some(pieces) = cut_clip_pieces(&clip, ranges, start_abs, &abs_cuts, next_id) else {
            return 0;
        };
        let removed = merged_ranges(ranges, clip.duration()).len();
        self.clips.splice(idx..idx + 1, pieces);
        removed
    }

    /// Edição Dinâmica completa: corta TODAS as trilhas nos
    /// mesmos pontos da timeline (V1/A1 com áudio embutido,
    /// V2, V3, A2 e A3, qualquer arquivo — vinculado ou
    /// desvinculado) e compacta tudo: clipe sobreposto que
    /// cruza a pausa é cortado nela, clipe inteiro dentro da
    /// pausa sai, e quem vem depois puxa pra trás o tanto
    /// removido. Vídeo e áudio saem sincronizados.
    pub fn remove_ranges_timeline(
        &mut self,
        idx: usize,
        ranges: &[(f64, f64)],
        next_id: &mut u64,
    ) -> usize {
        let Some(target) = self.clips.get(idx).cloned() else {
            return 0;
        };
        *next_id = (*next_id).max(self.clips.iter().map(|c| c.id).max().unwrap_or(0) + 1);
        let start_abs = self.clip_start(idx);
        let abs_raw: Vec<(f64, f64)> =
            ranges.iter().map(|(a, b)| (start_abs + a, start_abs + b)).collect();
        let abs_cuts = merged_ranges(&abs_raw, f64::INFINITY);
        if abs_cuts.is_empty() {
            return 0;
        }
        // o alvo não pode sumir inteiro: confere antes de mexer
        // em qualquer trilha
        let target_local: Vec<(f64, f64)> =
            abs_cuts.iter().map(|(a, b)| (a - start_abs, b - start_abs)).collect();
        let mut probe_id = *next_id;
        if cut_clip_pieces(&target, &target_local, start_abs, &abs_cuts, &mut probe_id).is_none() {
            return 0;
        }
        // posições absolutas de todo mundo ANTES de cortar: cortar
        // a base muda o clip_start de quem vem depois, então o
        // mapa de corte é o da timeline original
        let layout: Vec<(u64, u8, f64, f64)> = self
            .clips
            .iter()
            .enumerate()
            .map(|(i, c)| (c.id, c.track, self.clip_start(i), c.duration()))
            .collect();
        for (id, track, cstart, cdur) in layout {
            let cend = cstart + cdur;
            let intersects = abs_cuts.iter().any(|(a, b)| *a < cend - 0.001 && *b > cstart + 0.001);
            let Some(ci) = self.clips.iter().position(|c| c.id == id) else {
                continue;
            };
            if !intersects {
                // fora do corte: trilha extra depois da pausa
                // compacta pra trás; base compacta sozinha
                if track > 0 {
                    self.clips[ci].start_time = ripple_map(cstart, &abs_cuts);
                }
                continue;
            }
            let clip = self.clips[ci].clone();
            let local: Vec<(f64, f64)> =
                abs_cuts.iter().map(|(a, b)| (a - cstart, b - cstart)).collect();
            match cut_clip_pieces(&clip, &local, cstart, &abs_cuts, next_id) {
                Some(pieces) => {
                    self.clips.splice(ci..ci + 1, pieces);
                }
                None => {
                    // inteiro dentro da pausa (ou só sobrou
                    // farelo <0,1s): sai da timeline junto
                    if id != target.id {
                        self.clips.remove(ci);
                    }
                }
            }
        }
        abs_cuts.len()
    }

    pub fn split_at(&mut self, t: f64, new_id: u64) -> Option<usize> {
        let (idx, _start, local) = self.clip_at(t)?;
        if local < 0.15 || local > self.clips[idx].duration() - 0.15 {
            return None;
        }
        self.split_clip_at(idx, t, new_id)
    }

    /// Corta um clipe específico (qualquer trilha) no tempo absoluto
    /// t da timeline — a lâmina (S) estilo FL Studio. Respeita
    /// velocidade e in/out; sobreposto: a segunda metade começa em t.
    pub fn split_clip_at(&mut self, idx: usize, t: f64, new_id: u64) -> Option<usize> {
        let clip = self.clips.get(idx)?.clone();
        let clip = &clip;
        let local = t - self.clip_start(idx);
        if local < 0.05 || local > clip.duration() - 0.05 {
            return None;
        }
        // com loop, o ponto de corte na fonte dá wrap; a segunda
        // metade começa nesse ponto repetido e mantém o tempo
        // restante (out ajustado pra duração não mudar)
        let elapsed = local * clip.speed;
        let remaining = (clip.out_sec - clip.in_sec) - elapsed;
        let mut second = clip.clone();
        second.id = new_id;
        if clip.is_looping() {
            // mantém o trecho [in, fim) e guarda a fase do ciclo
            let seg = clip.loop_segment_len().unwrap();
            second.loop_phase = (clip.loop_phase + elapsed).rem_euclid(seg);
            second.in_sec = clip.in_sec;
        } else if clip.reverse {
            second.in_sec = clip.in_sec;
        } else {
            second.in_sec = clip.in_sec + elapsed;
        }
        second.out_sec = second.in_sec + remaining;
        second.fade_in = 0.0;
        second.transition = Transition::None;
        second.join_transition = Transition::None;
        second.overlap_prev = 0.0;
        if second.track > 0 {
            second.start_time = t;
        }
        if clip.reverse && !clip.is_looping() {
            // reverso: primeira metade é o trecho final da fonte
            self.clips[idx].in_sec = clip.out_sec - elapsed;
            self.clips[idx].out_sec = clip.out_sec;
        } else {
            self.clips[idx].out_sec = clip.in_sec + elapsed;
        }
        self.clips[idx].fade_out = 0.0;
        self.clips.insert(idx + 1, second);
        Some(idx + 1)
    }
}

/// Preset salvo pelo usuário (pilha de efeitos com nome).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UserPreset {
    pub name: String,
    pub effects: Vec<EffectInstance>,
}

pub struct Preset {
    pub name: &'static str,
    pub desc: &'static str,
    pub effects: &'static [(EffectKind, f32)],
    /// Ajustes próprios por posição na pilha: (índice, [p1, p2, p3]).
    /// É assim que preset de pilha escolhe o preset interno do
    /// Gross Beat (params[0] = índice/29*100) e o ciclo (params[1]).
    pub params: &'static [(usize, [f32; 3])],
}

pub fn presets() -> Vec<Preset> {
    use EffectKind::*;
    vec![
        Preset { name: "VHS Quebrado", desc: "fita velha, jitter e tracking", effects: &[(VhsJitter, 70.0), (Vhs, 65.0), (RgbSplit, 35.0), (FilmGrain, 40.0)], params: &[] },
        Preset { name: "CRT Arcade", desc: "monitor de tubo completo", effects: &[(Crt, 80.0), (RgbSplit, 25.0), (Pixelate, 25.0), (Vignette, 40.0)], params: &[] },
        Preset { name: "Datamosh", desc: "blocos derretendo digital", effects: &[(Datamosh, 85.0), (Glitch, 45.0), (HueRotate, 30.0)], params: &[] },
        Preset { name: "Eco Fantasma", desc: "rastros do frame anterior", effects: &[(Echo, 75.0), (RgbSplit, 40.0), (DuotonePurple, 45.0)], params: &[] },
        Preset { name: "Feedback Infinito", desc: "zoom que se realimenta", effects: &[(FeedbackZoom, 80.0), (HueRotate, 35.0)], params: &[] },
        Preset { name: "Pixel Inferno", desc: "pixelão + cor estourada", effects: &[(Pixelate, 65.0), (Posterize, 55.0), (Neon, 60.0)], params: &[] },
        Preset { name: "Game Boy", desc: "4 tons de verde, dither", effects: &[(DitherBayer, 55.0), (GameBoyPalette, 95.0)], params: &[] },
        Preset { name: "Sonho Roxo", desc: "duotone roxo ondulando", effects: &[(DuotonePurple, 75.0), (Wave, 35.0), (Vignette, 55.0), (FilmGrain, 25.0)], params: &[] },
        Preset { name: "Xerox", desc: "fotocópia tremendo", effects: &[(XeroxFx, 80.0), (Grain, 45.0), (Shake, 18.0)], params: &[] },
        Preset { name: "Filme Antigo", desc: "poeira, arranhão e sépia", effects: &[(DustScratches, 70.0), (Sepia, 65.0), (FilmGrain, 55.0), (Vignette, 60.0), (Flicker, 35.0)], params: &[] },
        Preset { name: "Neon Melt", desc: "contorno neon derretendo", effects: &[(Melt, 60.0), (EdgeNeon, 60.0), (HueRotate, 50.0)], params: &[] },
        Preset { name: "Ácido Total", desc: "matiz derretendo por linha", effects: &[(Acid, 80.0), (HueByLine, 50.0), (Wave, 30.0)], params: &[] },
        Preset { name: "Tremor Sísmico", desc: "shake + zoom no beat", effects: &[(Shake, 85.0), (ZoomPulse, 60.0), (Glitch, 35.0)], params: &[] },
        Preset { name: "Espelho Infinito", desc: "caleidoscópio psicodélico", effects: &[(Kaleidoscope, 75.0), (HueRotate, 45.0), (Wave, 25.0)], params: &[] },
        Preset { name: "ASCII Hacker", desc: "vídeo virando texto", effects: &[(Ascii, 85.0), (Scanlines, 40.0)], params: &[] },
        Preset { name: "Glitch Total", desc: "tudo quebrado ao mesmo tempo", effects: &[(Glitch, 90.0), (RgbSplit, 70.0), (Interlace, 60.0), (Datamosh, 50.0), (Grain, 45.0)], params: &[] },
        // --- presets com Gross Beat (tempo) ---
        // params[0] do GrossBeatFx = preset interno (índice/29*100):
        // 1 Half-Time, 3 Stutter 4, 4 Stutter 8, 5 Reverse, 7 Scratch,
        // 8 Gate, 10 Ping-Pong, 11 Tape Stop, 29 Caos.
        Preset { name: "Half-Time Roxo", desc: "tempo cortado pela metade, eco roxo", effects: &[(GrossBeatFx, 100.0), (Echo, 55.0), (DuotonePurple, 60.0), (Vignette, 45.0)], params: &[(0, [3.45, 65.0, 100.0])] },
        Preset { name: "Stutter VHS", desc: "fita travando no repeat", effects: &[(GrossBeatFx, 100.0), (VhsJitter, 65.0), (Vhs, 60.0), (RgbSplit, 35.0)], params: &[(0, [13.79, 50.0, 100.0])] },
        Preset { name: "Reverse Glitch", desc: "cena voltando quebrada", effects: &[(GrossBeatFx, 100.0), (Glitch, 55.0), (Datamosh, 45.0), (Grain, 35.0)], params: &[(0, [17.24, 60.0, 100.0])] },
        Preset { name: "Freio de Fita", desc: "tape stop com poeira de filme", effects: &[(GrossBeatFx, 100.0), (Sepia, 45.0), (FilmGrain, 50.0), (Vignette, 55.0)], params: &[(0, [37.93, 80.0, 100.0])] },
        Preset { name: "Ping-Pong Neon", desc: "vai e volta em neon", effects: &[(GrossBeatFx, 100.0), (Neon, 55.0), (EdgeNeon, 45.0), (HueRotate, 30.0)], params: &[(0, [34.48, 55.0, 100.0])] },
        Preset { name: "Gate Roxo", desc: "corta pra preto no ritmo, recoloração roxa", effects: &[(GrossBeatFx, 100.0), (RecolorFx, 70.0), (Vignette, 40.0)], params: &[(0, [27.59, 45.0, 100.0]), (1, [75.0, 70.0, 100.0])] },
        Preset { name: "Scratch CRT", desc: "arranhando o tempo no tubo", effects: &[(GrossBeatFx, 100.0), (Crt, 70.0), (Scanlines, 40.0), (RgbSplit, 30.0)], params: &[(0, [24.14, 50.0, 100.0])] },
        Preset { name: "Caos no Tempo", desc: "gross beat caos + glitch total", effects: &[(GrossBeatFx, 100.0), (Glitch, 70.0), (RgbSplit, 55.0), (Grain, 45.0)], params: &[(0, [100.0, 40.0, 100.0])] },
        // --- extremos Keylight: mesmos 20 do Gross Beat, pilha reforçada ---
        // params[0] = 105..200 (preset interno 30..49), ciclo no params[1]
        Preset { name: "Início ↔ Fim", desc: "início e final do vídeo ao mesmo tempo", effects: &[(GrossBeatFx, 100.0), (GhostBlend, 65.0), (Echo, 55.0), (RgbSplit, 40.0)], params: &[(0, [105.0, 70.0, 100.0])] },
        Preset { name: "Viagem no Tempo", desc: "atravessa 5 ciclos num ciclo só", effects: &[(GrossBeatFx, 100.0), (FeedbackZoom, 60.0), (MotionBlur, 55.0), (HueRotate, 35.0)], params: &[(0, [110.0, 80.0, 100.0])] },
        Preset { name: "Paradoxo", desc: "reverso gigante com fantasma", effects: &[(GrossBeatFx, 100.0), (GhostBlend, 70.0), (Datamosh, 50.0), (Grain, 40.0)], params: &[(0, [115.0, 75.0, 100.0])] },
        Preset { name: "Futuro Atrasado", desc: "começa no futuro e despenca", effects: &[(GrossBeatFx, 100.0), (Echo, 60.0), (VhsJitter, 55.0), (RgbSplit, 35.0)], params: &[(0, [120.0, 65.0, 100.0])] },
        Preset { name: "Passado Acelerado", desc: "flashback acelerando pro futuro", effects: &[(GrossBeatFx, 100.0), (ZoomBlur, 55.0), (Echo, 50.0), (FilmGrain, 40.0)], params: &[(0, [125.0, 70.0, 100.0])] },
        Preset { name: "Ping-Pong Violento", desc: "vai e volta entre tempos distantes", effects: &[(GrossBeatFx, 100.0), (Glitch, 65.0), (Shake, 45.0), (Neon, 45.0)], params: &[(0, [130.0, 55.0, 100.0])] },
        Preset { name: "Reverse Warp", desc: "fatias reversas fora do tempo", effects: &[(GrossBeatFx, 100.0), (Datamosh, 60.0), (TemporalSlitscan, 55.0), (RgbSplit, 40.0)], params: &[(0, [135.0, 60.0, 100.0])] },
        Preset { name: "Salto Quântico", desc: "teleporta entre passado e futuro", effects: &[(GrossBeatFx, 100.0), (Glitch, 70.0), (ChannelSwap, 45.0), (Strobe, 35.0)], params: &[(0, [140.0, 50.0, 100.0])] },
        Preset { name: "Déjà Vu Extremo", desc: "o mesmo trecho de novo, depois o futuro", effects: &[(GrossBeatFx, 100.0), (Echo, 70.0), (GhostBlend, 55.0), (Vignette, 45.0)], params: &[(0, [145.0, 75.0, 100.0])] },
        Preset { name: "Linha do Tempo Quebrada", desc: "fatias do vídeo fora de ordem", effects: &[(GrossBeatFx, 100.0), (Interlace, 55.0), (Glitch, 55.0), (Grain, 45.0)], params: &[(0, [150.0, 60.0, 100.0])] },
        Preset { name: "Espaço-Tempo", desc: "o tempo oscila como onda", effects: &[(GrossBeatFx, 100.0), (Wave, 50.0), (FeedbackZoom, 55.0), (HueRotate, 40.0)], params: &[(0, [155.0, 85.0, 100.0])] },
        Preset { name: "Teleporte Temporal", desc: "freeze pulando de tempo em tempo", effects: &[(GrossBeatFx, 100.0), (Strobe, 45.0), (RgbSplit, 50.0), (Glitch, 45.0)], params: &[(0, [160.0, 55.0, 100.0])] },
        Preset { name: "Eco do Futuro", desc: "o futuro ecoando no passado", effects: &[(GrossBeatFx, 100.0), (Echo, 75.0), (DuotonePurple, 50.0), (FilmGrain, 35.0)], params: &[(0, [165.0, 70.0, 100.0])] },
        Preset { name: "Flashback Stutter", desc: "stutter no passado e no futuro", effects: &[(GrossBeatFx, 100.0), (Vhs, 60.0), (VhsJitter, 50.0), (Grain, 40.0)], params: &[(0, [170.0, 45.0, 100.0])] },
        Preset { name: "Buraco de Minhoca", desc: "lançado do passado pro futuro", effects: &[(GrossBeatFx, 100.0), (FeedbackZoom, 70.0), (Kaleidoscope, 40.0), (ZoomPulse, 45.0)], params: &[(0, [175.0, 80.0, 100.0])] },
        Preset { name: "Relógio Quebrado", desc: "freezes em tempos irregulares", effects: &[(GrossBeatFx, 100.0), (Flicker, 50.0), (Sepia, 45.0), (DustScratches, 45.0)], params: &[(0, [180.0, 60.0, 100.0])] },
        Preset { name: "Dois Tempos", desc: "início e fim piscando juntos", effects: &[(GrossBeatFx, 100.0), (GhostBlend, 75.0), (Strobe, 40.0), (RgbSplit, 45.0)], params: &[(0, [185.0, 65.0, 100.0])] },
        Preset { name: "Vai-Vem Insano", desc: "ping-pong rápido demais", effects: &[(GrossBeatFx, 100.0), (Shake, 55.0), (Glitch, 60.0), (EdgeNeon, 45.0)], params: &[(0, [190.0, 50.0, 100.0])] },
        Preset { name: "Freeze Warp", desc: "congela, atravessa o tempo, congela", effects: &[(GrossBeatFx, 100.0), (TemporalSlitscan, 60.0), (MotionBlur, 50.0), (Vignette, 40.0)], params: &[(0, [195.0, 75.0, 100.0])] },
        Preset { name: "Fim do Mundo", desc: "caos total no espaço-tempo", effects: &[(GrossBeatFx, 100.0), (Glitch, 85.0), (Datamosh, 65.0), (RgbSplit, 60.0), (Grain, 50.0)], params: &[(0, [200.0, 45.0, 100.0])] },
    ]
}


/// Normaliza trechos de corte: clamp em [0, dur], ordena e
/// funde sobrepostos. Trecho menor que 0,05s não corta.
fn merged_ranges(ranges: &[(f64, f64)], dur: f64) -> Vec<(f64, f64)> {
    let mut cuts: Vec<(f64, f64)> = ranges
        .iter()
        .map(|(a, b)| (a.clamp(0.0, dur), b.clamp(0.0, dur)))
        .filter(|(a, b)| b - a > 0.05)
        .collect();
    cuts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut merged: Vec<(f64, f64)> = Vec::new();
    for c in cuts {
        if let Some(last) = merged.last_mut() {
            if c.0 <= last.1 + 0.01 {
                last.1 = last.1.max(c.1);
                continue;
            }
        }
        merged.push(c);
    }
    merged
}

/// Onde um tempo absoluto da timeline cai depois de remover os
/// trechos (ripple): desconta o que foi cortado antes dele;
/// tempo dentro do corte cai no começo do corte já compactado.
fn ripple_map(t: f64, abs_cuts: &[(f64, f64)]) -> f64 {
    let mut removed = 0.0;
    for (a, b) in abs_cuts {
        removed += (t.min(*b) - a).clamp(0.0, b - a);
    }
    (t - removed).max(0.0)
}

/// Pedaços de um clipe depois de remover os trechos locais
/// (segundos de timeline do clipe). None se não há corte ou se
/// não sobra pedaço de pelo menos 0,1s. Áudio embutido corta
/// junto porque in/out de cada pedaço é o trecho exato da
/// fonte; reverso e loop mantêm a fase de cada pedaço.
/// `start_abs`/`abs_cuts` posicionam os pedaços de trilha
/// extra já compactados na timeline nova.
fn cut_clip_pieces(
    clip: &Clip,
    ranges: &[(f64, f64)],
    start_abs: f64,
    abs_cuts: &[(f64, f64)],
    next_id: &mut u64,
) -> Option<Vec<Clip>> {
    let dur = clip.duration();
    let merged = merged_ranges(ranges, dur);
    if merged.is_empty() {
        return None;
    }
    // pedaços que ficam (complemento), mínimo de 0,1s cada
    let mut keeps: Vec<(f64, f64)> = Vec::new();
    let mut cursor = 0.0;
    for (a, b) in &merged {
        if a - cursor >= 0.1 {
            keeps.push((cursor, *a));
        }
        cursor = cursor.max(*b);
    }
    if dur - cursor >= 0.1 {
        keeps.push((cursor, dur));
    }
    if keeps.is_empty() {
        return None;
    }
    let seg = clip.loop_segment_len();
    let mut pieces: Vec<Clip> = Vec::with_capacity(keeps.len());
    for (n, (a, b)) in keeps.iter().enumerate() {
        let mut piece = clip.clone();
        if n > 0 {
            piece.id = *next_id;
            *next_id += 1;
        }
        // começo cortado: nada de fade/transição/overlap do
        // começo original no meio da frase
        if *a > 0.01 {
            piece.fade_in = 0.0;
            piece.transition = Transition::None;
            piece.join_transition = Transition::None;
            piece.overlap_prev = 0.0;
        }
        if *b < dur - 0.01 {
            piece.fade_out = 0.0;
        }
        // trecho da fonte deste pedaço (curva de velocidade
        // vira a velocidade média do pedaço, sem curva)
        let ea = clip.source_elapsed_at(*a);
        let eb = clip.source_elapsed_at(*b);
        let src_len = (eb - ea).max(0.01);
        piece.speed = (src_len / (b - a)).max(0.05);
        piece.speed_curve.clear();
        if clip.loop_active() {
            // mesmo trecho repetindo, fase deslocada pro ponto
            // onde este pedaço começa
            piece.in_sec = clip.in_sec;
            piece.out_sec = clip.in_sec + src_len;
            piece.loop_phase = (clip.loop_phase + ea).rem_euclid(seg.unwrap());
        } else if clip.reverse {
            piece.in_sec = clip.out_sec - eb;
            piece.out_sec = clip.out_sec - ea;
            piece.loop_phase = 0.0;
        } else {
            piece.in_sec = clip.in_sec + ea;
            piece.out_sec = clip.in_sec + eb;
            piece.loop_phase = 0.0;
        }
        // keyframes do pedaço, tempos locais dele
        piece.keyframes = clip
            .keyframes
            .iter()
            .filter(|kf| kf.t >= *a - 0.001 && kf.t <= *b + 0.001)
            .map(|kf| {
                let mut kf = kf.clone();
                kf.t = (kf.t - a).clamp(0.0, b - a);
                kf
            })
            .collect();
        if piece.track > 0 {
            piece.start_time = ripple_map(start_abs + a, abs_cuts);
        }
        pieces.push(piece);
    }
    Some(pieces)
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
    "3gp", "3gpp", "3g2", "ogv", "ogx", "vob", "f4v", "rmvb", "rm", "asf", "divx", "mxf", "y4m",
    "m2v", "mp2", "mpv", "m4p", "qt", "wtv", "av1", "ivf", "h264", "h265", "hevc", "vp9", "swf",
];
pub const IMAGE_EXTS: &[&str] = &[
    "jpg", "jpeg", "png", "webp", "bmp", "tif", "tiff", "tga", "avif", "heic", "heif", "jfif",
    "ico", "psd", "exr", "hdr", "qoi", "ppm", "pgm", "pbm", "pam", "pnm", "dds", "pcx", "xbm",
    "xpm", "svg", "jp2", "jxl",
];
pub const AUDIO_EXTS: &[&str] = &[
    "mp3", "wav", "ogg", "oga", "flac", "m4a", "aac", "opus", "wma", "aiff", "aif", "ape",
    "mka", "amr", "ac3", "dts", "mpc", "shn", "tta", "wv", "mid", "midi", "caf", "ra", "m4b",
    "3ga", "aa", "aax", "w64", "au", "snd", "voc", "gsm", "mp1", "eac3", "mlp", "thd",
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
    fn tamanho_personalizado_exporta_exato_e_preve_proporcional() {
        let mut p = Project::default();
        p.format = CanvasFormat::Custom;
        p.custom_width = 1000;
        p.custom_height = 500;
        // exato, HD ou não
        assert_eq!(p.canvas_export_size(true), (1000, 500));
        assert_eq!(p.canvas_export_size(false), (1000, 500));
        assert_eq!(p.canvas_preview_size(), (480, 240));
        assert_eq!(p.canvas_label(), "Personalizado 1000×500");
        // ímpar arredonda pra par (H.264), extremos limitam
        p.custom_width = 1001;
        p.custom_height = 8;
        assert_eq!(p.canvas_export_size(true), (1000, 16));
        assert_eq!(normalize_custom_size(99999, 17), (7680, 16));
        // projeto antigo sem os campos abre no padrão
        let old: Project =
            serde_json::from_str(r#"{"version":1,"format":"Wide","clips":[]}"#).unwrap();
        assert_eq!((old.custom_width, old.custom_height), (1920, 1080));
        // roundtrip preserva
        let back: Project = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(back.format, CanvasFormat::Custom);
        assert_eq!((back.custom_width, back.custom_height), (1001, 8));
        assert!(CanvasFormat::all().contains(&CanvasFormat::Custom));
    }


    #[test]
    fn edicao_dinamica_remove_pausas_e_compacta() {
        let mut p = Project::default();
        p.clips = vec![clip(1, 20.0), clip(2, 5.0)];
        let mut next_id = 100;
        // pausa de 4s no meio do primeiro clipe
        let removed = p.remove_ranges_from_clip(0, &[(6.0, 10.0)], &mut next_id);
        assert_eq!(removed, 1);
        assert_eq!(p.clips.len(), 3);
        assert!((p.clips[0].duration() - 6.0).abs() < 1e-9);
        assert!((p.clips[1].in_sec - 10.0).abs() < 1e-9);
        assert!((p.clips[1].duration() - 10.0).abs() < 1e-9);
        // timeline compacta: total 25 -> 21, segundo clipe encosta
        assert!((p.total_duration() - 21.0).abs() < 1e-9);
        assert!((p.clip_start(2) - 16.0).abs() < 1e-9);
        // ids novos únicos, primeiro pedaço mantém o id
        assert_eq!(p.clips[0].id, 1);
        assert_ne!(p.clips[1].id, 1);
        // velocidade: trecho local vira trecho de fonte x2
        let mut p2 = Project::default();
        let mut fast = clip(1, 20.0);
        fast.speed = 2.0;
        p2.clips = vec![fast];
        assert_eq!(p2.remove_ranges_from_clip(0, &[(3.0, 5.0)], &mut next_id), 1);
        assert!((p2.clips[1].in_sec - 10.0).abs() < 1e-9);
        assert!((p2.total_duration() - 8.0).abs() < 1e-9);
        // áudio desvinculado (A2, mesmo arquivo) corta junto e
        // clipe extra depois compacta
        let mut p4 = Project::default();
        let mut vid = clip(1, 20.0);
        vid.has_audio = false;
        let mut aud = clip(2, 20.0);
        aud.path = vid.path.clone();
        aud.kind = MediaKind::Audio;
        aud.track = 3;
        aud.start_time = 0.0;
        let mut later = clip(3, 5.0);
        later.track = 1;
        later.start_time = 20.0;
        p4.clips = vec![vid, aud, later];
        assert_eq!(p4.remove_ranges_timeline(0, &[(6.0, 10.0)], &mut next_id), 1);
        let aud_pieces: Vec<&Clip> = p4.clips.iter().filter(|c| c.track == 3).collect();
        assert_eq!(aud_pieces.len(), 2);
        assert!((aud_pieces[1].in_sec - 10.0).abs() < 1e-9);
        assert!((aud_pieces[1].start_time - 6.0).abs() < 1e-9);
        assert!((p4.clips.iter().find(|c| c.id == 3).unwrap().start_time - 16.0).abs() < 1e-9);
        // não apaga tudo nem mexe em reverso
        let mut p3 = Project::default();
        p3.clips = vec![clip(1, 10.0)];
        assert_eq!(p3.remove_ranges_from_clip(0, &[(0.0, 10.0)], &mut next_id), 0);
        assert_eq!(p3.clips.len(), 1);
    }

    #[test]
    fn edicao_dinamica_corta_todas_as_trilhas() {
        // V1 com áudio EMBUTIDO (sem clipe A separado), V2 de
        // outro arquivo, A2 de outro arquivo, A3 inteiro dentro
        // da pausa e clipe depois compactando
        let mut p = Project::default();
        let vid = clip(1, 20.0); // has_audio = true
        let mut v2 = clip(2, 20.0);
        v2.path = PathBuf::from("overlay.mp4");
        v2.track = 1;
        let mut a2 = clip(3, 12.0);
        a2.path = PathBuf::from("musica.mp3");
        a2.kind = MediaKind::Audio;
        a2.track = 3;
        a2.start_time = 4.0; // 4..16, cruza a pausa 6..10
        let mut a3 = clip(4, 2.0);
        a3.path = PathBuf::from("efeito.wav");
        a3.kind = MediaKind::Audio;
        a3.track = 4;
        a3.start_time = 7.0; // inteiro dentro da pausa
        let mut later = clip(5, 5.0);
        later.track = 3;
        later.start_time = 20.0;
        let mut v5 = clip(6, 20.0);
        v5.path = PathBuf::from("topo.mp4");
        v5.track = 6; // V5
        let mut a5 = clip(7, 2.0);
        a5.kind = MediaKind::Audio;
        a5.track = 8; // A5, inteiro dentro da pausa
        a5.start_time = 7.0;
        p.clips = vec![vid, v2, a2, a3, later, v5, a5];
        let mut next_id = 100;
        assert_eq!(p.remove_ranges_timeline(0, &[(6.0, 10.0)], &mut next_id), 1);
        // base: 2 pedaços, áudio embutido nos dois, in/out exatos
        let base: Vec<&Clip> = p.clips.iter().filter(|c| c.track == 0).collect();
        assert_eq!(base.len(), 2);
        assert!(base.iter().all(|c| c.has_audio));
        assert!((base[0].out_sec - 6.0).abs() < 1e-9);
        assert!((base[1].in_sec - 10.0).abs() < 1e-9);
        assert!((p.base_duration() - 16.0).abs() < 1e-9);
        // V2 outro arquivo: cortou nos mesmos pontos
        let v2p: Vec<&Clip> = p.clips.iter().filter(|c| c.track == 1).collect();
        assert_eq!(v2p.len(), 2);
        assert!((v2p[1].in_sec - 10.0).abs() < 1e-9);
        assert!((v2p[1].start_time - 6.0).abs() < 1e-9);
        // A2 outro arquivo começando antes: 4..6 e 10..16 -> 4..6, 6..12
        let a2p: Vec<&Clip> = p
            .clips
            .iter()
            .filter(|c| c.track == 3 && c.path.ends_with("musica.mp3"))
            .collect();
        assert_eq!(a2p.len(), 2);
        assert!((a2p[0].start_time - 4.0).abs() < 1e-9);
        assert!((a2p[0].duration() - 2.0).abs() < 1e-9);
        assert!((a2p[1].in_sec - 6.0).abs() < 1e-9); // fonte 4+2.. pula a pausa
        assert!((a2p[1].start_time - 6.0).abs() < 1e-9);
        assert!((a2p[1].duration() - 6.0).abs() < 1e-9);
        // V5 cortou nos mesmos pontos; A5 inteiro na pausa saiu
        let v5p: Vec<&Clip> = p.clips.iter().filter(|c| c.track == 6).collect();
        assert_eq!(v5p.len(), 2);
        assert!((v5p[1].start_time - 6.0).abs() < 1e-9);
        assert!(p.clips.iter().all(|c| c.id != 7));
        // A3 inteiro na pausa saiu; depois compactou 20 -> 16
        assert!(p.clips.iter().all(|c| c.id != 4));
        assert!((p.clips.iter().find(|c| c.id == 5).unwrap().start_time - 16.0).abs() < 1e-9);
        // clipe começando DENTRO da pausa: sobra a parte de
        // depois, já compactada pra emenda
        let mut p2 = Project::default();
        let mut a = clip(1, 4.0);
        a.kind = MediaKind::Audio;
        a.track = 3;
        a.start_time = 8.0; // 8..12, pausa 6..10
        p2.clips = vec![clip(2, 20.0), a];
        assert_eq!(p2.remove_ranges_timeline(0, &[(6.0, 10.0)], &mut next_id), 1);
        let piece = p2.clips.iter().find(|c| c.track == 3).unwrap();
        assert!((piece.start_time - 6.0).abs() < 1e-9);
        assert!((piece.in_sec - 2.0).abs() < 1e-9);
        assert!((piece.duration() - 2.0).abs() < 1e-9);
    }

    #[test]
    fn edicao_dinamica_pedacos_com_ids_unicos() {
        // next_id atrasado (ex.: projeto recarregado): pedaço
        // novo não pode repetir o id do primeiro, senão o
        // preview de áudio acha que é o mesmo trecho e repete
        // a primeira parte em vez de tocar o pedaço seguinte
        let mut p = Project::default();
        let mut a2 = clip(1, 20.0);
        a2.kind = MediaKind::Audio;
        a2.track = 3;
        p.clips = vec![clip(2, 20.0), a2];
        let mut next_id = 1; // atrasado de propósito
        assert_eq!(p.remove_ranges_timeline(0, &[(6.0, 10.0), (14.0, 16.0)], &mut next_id), 2);
        let mut ids: Vec<u64> = p.clips.iter().map(|c| c.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), p.clips.len(), "ids repetidos: {:?}", p.clips.iter().map(|c| c.id).collect::<Vec<_>>());
        // pedaços da base em ordem, in/out de cada trecho
        let base: Vec<&Clip> = p.clips.iter().filter(|c| c.track == 0).collect();
        assert_eq!(base.len(), 3);
        assert!((base[1].in_sec - 10.0).abs() < 1e-9);
        assert!((base[2].in_sec - 16.0).abs() < 1e-9);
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
    fn overlap_crossfade_estilo_fl() {
        // matemática das curvas em X: 1->0 e 0->1, soma 1
        assert_eq!(crossfade_gains(0.0), (1.0, 0.0));
        assert_eq!(crossfade_gains(1.0), (0.0, 1.0));
        let (out, inn) = crossfade_gains(0.25);
        assert!((out - 0.75).abs() < 1e-9 && (inn - 0.25).abs() < 1e-9);
        assert!((out + inn - 1.0).abs() < 1e-9);
        assert_eq!(crossfade_gains(-1.0), (1.0, 0.0));
        assert_eq!(crossfade_gains(2.0), (0.0, 1.0));

        // V1: segundo clipe sobrepõe 2s do primeiro
        let mut p = Project::default();
        p.clips = vec![clip(1, 10.0), clip(2, 10.0), clip(3, 10.0)];
        assert_eq!(p.set_overlap_prev(0, 2.0), 0.0); // primeiro não tem anterior
        assert!((p.set_overlap_prev(1, 2.0) - 2.0).abs() < 1e-9);
        // crossfade sincronizado com o tamanho do overlap
        assert_eq!(p.clips[1].join_transition, Transition::Fade);
        assert!((p.clips[1].join_transition_dur - 2.0).abs() < 1e-9);
        // posições: entra em 8, total encurta 2
        assert!((p.clip_start(1) - 8.0).abs() < 1e-9);
        assert!((p.clip_start(2) - 18.0).abs() < 1e-9);
        assert!((p.base_duration() - 28.0).abs() < 1e-9);
        // na região sobreposta quem manda é quem entra
        let (idx, _, local) = p.clip_at(9.0).unwrap();
        assert_eq!(idx, 1);
        assert!((local - 1.0).abs() < 1e-9);
        assert_eq!(p.clip_at(7.0).unwrap().0, 0);
        // progresso do crossfade no meio do overlap
        assert!((p.join_transition_progress(1, 1.0).unwrap() - 0.5).abs() < 1e-6);
        // região pra desenhar o X
        let regions = p.overlap_regions();
        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0].0, 0);
        assert!((regions[0].1 - 8.0).abs() < 1e-9);
        assert!((regions[0].2 - 10.0).abs() < 1e-9);
        // overlap não engole o clipe menor
        assert!(p.set_overlap_prev(1, 99.0) <= 9.5 + 1e-9);
        // zerar desfaz o Fade automático e volta o corte seco
        assert_eq!(p.set_overlap_prev(1, 0.0), 0.0);
        assert_eq!(p.clips[1].join_transition, Transition::None);
        assert!((p.base_duration() - 30.0).abs() < 1e-9);

        // trilha sobreposta: interseção vira região de X
        let mut a = clip(4, 6.0);
        a.track = 3;
        a.start_time = 0.0;
        let mut b = clip(5, 6.0);
        b.track = 3;
        b.start_time = 4.0;
        p.clips = vec![a, b];
        let regions = p.overlap_regions();
        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0], (3, 4.0, 6.0));
    }

    #[test]
    fn blade_splits_overlay_at_exact_time() {
        let mut p = Project::default();
        let mut a = clip(1, 10.0);
        a.track = 3; // A2
        a.start_time = 2.0;
        a.speed = 2.0; // dura 5s na timeline: 2..7
        p.clips = vec![a];
        let idx = p.split_clip_at(0, 4.0, 99).unwrap();
        assert_eq!(idx, 1);
        assert!((p.clips[0].duration() - 2.0).abs() < 1e-9);
        assert!((p.clips[1].start_time - 4.0).abs() < 1e-9);
        assert!((p.clips[1].in_sec - 4.0).abs() < 1e-9); // 2s locais a 2x
        assert!(p.split_clip_at(0, 2.01, 100).is_none()); // colado na borda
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
    fn presets_com_gross_beat() {
        let gb: Vec<_> = presets()
            .into_iter()
            .filter(|p| p.effects.iter().any(|(k, _)| *k == EffectKind::GrossBeatFx))
            .collect();
        assert!(gb.len() >= 28, "só {} presets com Gross Beat", gb.len());
        // cada um escolhe um preset interno diferente via params[0]
        let mut internos: Vec<i32> = gb
            .iter()
            .map(|p| {
                let idx = p.effects.iter().position(|(k, _)| *k == EffectKind::GrossBeatFx).unwrap();
                let params = p.params.iter().find(|(i, _)| *i == idx).unwrap().1;
                crate::effects::gross_beat_index(params[0]) as i32
            })
            .collect();
        internos.sort_unstable();
        internos.dedup();
        assert_eq!(internos.len(), gb.len());
        assert!(EffectKind::GrossBeatFx.is_stateful());
    }

    #[test]
    fn effect_blend_default_normal_projeto_antigo() {
        // projeto antigo: EffectInstance sem o campo blend
        let old = r#"{"kind":"Glitch","intensity":50.0,"enabled":true,"params":[50.0,50.0,100.0]}"#;
        let e: EffectInstance = serde_json::from_str(old).unwrap();
        assert_eq!(e.blend, BlendMode::Normal);
        let mut e2 = EffectInstance::new(EffectKind::Vhs, 80.0);
        e2.blend = BlendMode::Screen;
        let round: EffectInstance =
            serde_json::from_str(&serde_json::to_string(&e2).unwrap()).unwrap();
        assert_eq!(round.blend, BlendMode::Screen);
    }

    #[test]
    fn image_clip_defaults_5s() {
        let c = Clip::new(1, PathBuf::from("capa.png"), MediaKind::Image, 0.0, 1000, 1000, false);
        assert!((c.duration() - 5.0).abs() < 1e-9);
        assert_eq!(c.source_duration, 60.0);
    }

    #[test]
    fn a3_extra_audio_and_free_track() {
        let mut p = Project::default();
        let mut a2 = clip(2, 5.0);
        a2.track = 3;
        a2.start_time = 0.0;
        let mut a3 = clip(3, 5.0);
        a3.track = 4;
        a3.start_time = 1.0;
        let mut muted = clip(4, 5.0);
        muted.track = 4;
        muted.muted = true;
        p.clips = vec![clip(1, 10.0), a2, a3, muted];
        assert_eq!(p.extra_audio_at(2.0), vec![1, 2]);
        // A2/A3 ocupadas no trecho: vai pra A4
        assert_eq!(p.free_audio_track(0.0, 5.0), 7);
        assert_eq!(p.free_audio_track(6.0, 2.0), 3);
        assert!((p.total_duration() - 10.0).abs() < 1e-9);
    }

    #[test]
    fn old_project_without_muted_opens() {
        let mut p = Project::default();
        p.clips = vec![clip(1, 5.0)];
        let mut v: serde_json::Value = serde_json::to_value(&p).unwrap();
        v["clips"][0].as_object_mut().unwrap().remove("muted");
        let back: Project = serde_json::from_value(v).unwrap();
        assert!(!back.clips[0].muted);
    }

    #[test]
    fn linked_duplicate_syncs_edit_not_position() {
        let mut p = Project::default();
        let mut a = clip(1, 6.0);
        a.track = 1;
        a.start_time = 10.0;
        p.clips = vec![a];
        let idx = p.duplicate_clip(0, 2, true).unwrap();
        assert_eq!(idx, 1);
        assert_ne!(p.clips[0].link_id, 0);
        assert_eq!(p.clips[0].link_id, p.clips[1].link_id);
        assert_eq!(p.linked_count(0), 2);
        // cópia em outro lugar, com outro corte
        p.clips[1].start_time = 30.0;
        p.clips[1].track = 2;
        p.clips[1].in_sec = 1.0;
        p.clips[1].out_sec = 4.0;
        // edita o original: vale pra cópia, sem mexer na posição dela
        p.clips[0].effects.push(EffectInstance::new(EffectKind::Glitch, 70.0));
        p.clips[0].text = "oi".into();
        p.clips[0].speed = 2.0;
        p.clips[0].volume = 0.5;
        p.clips[0].muted = true;
        p.clips[0].opacity = 0.4;
        p.clips[0].brightness = 20.0;
        p.sync_linked_from(0);
        let c = &p.clips[1];
        assert!(c.has_effect(EffectKind::Glitch));
        assert_eq!(c.text, "oi");
        assert_eq!(c.speed, 2.0);
        assert_eq!(c.volume, 0.5);
        assert!(c.muted);
        assert_eq!(c.opacity, 0.4);
        assert_eq!(c.brightness, 20.0);
        assert_eq!(c.start_time, 30.0);
        assert_eq!(c.track, 2);
        assert_eq!(c.in_sec, 1.0);
        assert_eq!(c.out_sec, 4.0);
        // duplicar normal: independente
        let idx = p.duplicate_clip(0, 3, false).unwrap();
        assert_eq!(p.clips[idx].link_id, 0);
        // duplicar vinculado de quem já tem vínculo: entra no mesmo
        let idx = p.duplicate_clip(0, 4, true).unwrap();
        assert_eq!(p.clips[idx].link_id, p.clips[0].link_id);
        assert_eq!(p.linked_count(0), 3);
    }

    #[test]
    fn duplicate_overlay_goes_right_after_original() {
        // V2: cópia começa no fim do original, não em cima dele
        let mut p = Project::default();
        let mut a = clip(1, 12.0);
        a.track = 1; // V2
        a.start_time = 10.0;
        a.speed = 2.0; // dura 6s na timeline: 10..16
        let mut vizinho = clip(2, 4.0);
        vizinho.track = 1;
        vizinho.start_time = 16.0; // colado no fim do original
        let mut seguinte = clip(3, 4.0);
        seguinte.track = 1;
        seguinte.start_time = 20.0;
        let mut outra_trilha = clip(4, 4.0);
        outra_trilha.track = 2; // V3, mesmo trecho: não mexe
        outra_trilha.start_time = 16.0;
        let mut longe = clip(5, 4.0);
        longe.track = 1;
        longe.start_time = 40.0; // sem colisão: não mexe
        p.clips = vec![a, vizinho, seguinte, outra_trilha, longe];
        let idx = p.duplicate_clip(0, 99, true).unwrap(); // vinculado
        assert_eq!(idx, 1);
        assert_eq!(p.clips[1].track, 1);
        assert!((p.clips[1].start_time - 16.0).abs() < 1e-9);
        assert_eq!(p.clips[1].link_id, p.clips[0].link_id);
        // vizinho empurrado pra depois da cópia, seguinte em cascata
        assert!((p.clips[2].start_time - 22.0).abs() < 1e-9);
        assert!((p.clips[3].start_time - 26.0).abs() < 1e-9);
        // outra trilha e clipe longe ficam onde estavam
        assert!((p.clips[4].start_time - 16.0).abs() < 1e-9);
        assert!((p.clips[5].start_time - 40.0).abs() < 1e-9);

        // duplicar normal em A2, sem vizinho: só vai pro próximo
        let mut p = Project::default();
        let mut a = clip(1, 6.0);
        a.track = 3; // A2
        a.start_time = 3.0;
        p.clips = vec![a];
        let idx = p.duplicate_clip(0, 2, false).unwrap();
        assert!((p.clips[idx].start_time - 9.0).abs() < 1e-9);
        assert_eq!(p.clips[idx].link_id, 0);
    }

    #[test]
    fn media_library_dedupes_by_path() {
        // duplicar (vinculado ou não) não repete a mídia na biblioteca
        let mut p = Project::default();
        let img = Clip::new(1, PathBuf::from("capa.png"), MediaKind::Image, 0.0, 100, 100, false);
        p.clips = vec![img, clip(2, 6.0)];
        p.duplicate_clip(0, 3, true); // vinculada, mesmo path
        p.duplicate_clip(0, 4, false); // independente, mesmo path
        p.duplicate_clip(3, 5, true); // vídeo duplicado vinculado
        assert_eq!(p.clips.len(), 5);
        // uma entrada por arquivo, primeira ocorrência representa
        assert_eq!(p.media_library_indices(), vec![0, 3]);
        // arquivo diferente com o mesmo nome em outra pasta é outra mídia
        let mut outra = clip(6, 6.0);
        outra.path = PathBuf::from("outra/v2.mp4");
        p.clips.push(outra);
        assert_eq!(p.media_library_indices(), vec![0, 3, 5]);
        // projeto vazio: biblioteca vazia
        assert!(Project::default().media_library_indices().is_empty());
    }

    #[test]
    fn loop_wrap_source_time() {
        // vídeo de 6s esticado até 20s: repete o trecho [0,6)
        let mut c = clip(1, 6.0);
        c.out_sec = 20.0;
        assert!(c.is_looping());
        assert!((c.duration() - 20.0).abs() < 1e-9);
        assert!((c.source_time_at(0.0) - 0.0).abs() < 1e-9);
        assert!((c.source_time_at(5.5) - 5.5).abs() < 1e-9);
        assert!((c.source_time_at(6.0) - 0.0).abs() < 1e-9);
        assert!((c.source_time_at(13.0) - 1.0).abs() < 1e-9);
        assert!((c.source_time_at(19.9) - 1.9).abs() < 1e-9);
        assert_eq!(c.loop_boundaries(), vec![6.0, 12.0, 18.0]);
        // com in=2: repete [2,6), ciclo de 4s
        c.in_sec = 2.0;
        c.out_sec = 14.0;
        assert!((c.source_time_at(3.0) - 5.0).abs() < 1e-9);
        assert!((c.source_time_at(4.0) - 2.0).abs() < 1e-9);
        assert!((c.source_time_at(9.0) - 3.0).abs() < 1e-9);
        // velocidade 2x: ciclo dura metade na timeline
        c.speed = 2.0;
        assert!((c.source_time_at(2.0) - 2.0).abs() < 1e-9);
        assert_eq!(c.loop_boundaries(), vec![2.0, 4.0]);
        // sem esticar: sem loop, tempo normal
        let mut d = clip(2, 6.0);
        d.out_sec = 4.0;
        assert!(!d.is_looping());
        assert!((d.source_time_at(3.0) - 3.0).abs() < 1e-9);
        assert!(d.loop_boundaries().is_empty());
        // imagem nunca entra em loop (é estática)
        let mut img = Clip::new(3, PathBuf::from("c.png"), MediaKind::Image, 0.0, 10, 10, false);
        img.out_sec = 120.0;
        assert!(!img.is_looping());
    }

    #[test]
    fn split_looping_clip_keeps_duration() {
        let mut p = Project::default();
        let mut a = clip(1, 6.0);
        a.out_sec = 20.0; // loop
        p.clips = vec![a];
        let idx = p.split_at(10.0, 99).unwrap();
        assert!((p.total_duration() - 20.0).abs() < 1e-9);
        // segunda metade mantém o trecho e guarda a fase (10 mod 6 = 4)
        assert!((p.clips[idx].in_sec - 0.0).abs() < 1e-9);
        assert!((p.clips[idx].loop_phase - 4.0).abs() < 1e-9);
        assert!(p.clips[idx].is_looping());
        assert!((p.clips[idx].source_time_at(0.0) - 4.0).abs() < 1e-9);
        assert!((p.clips[idx].source_time_at(2.0) - 0.0).abs() < 1e-9);
    }

    #[test]
    fn old_project_without_link_id_opens() {
        let mut p = Project::default();
        p.clips = vec![clip(1, 5.0)];
        let mut v: serde_json::Value = serde_json::to_value(&p).unwrap();
        v["clips"][0].as_object_mut().unwrap().remove("link_id");
        let back: Project = serde_json::from_value(v).unwrap();
        assert_eq!(back.clips[0].link_id, 0);
    }

    #[test]
    fn join_transition_needs_previous_and_progresses() {
        let mut p = Project::default();
        p.clips = vec![clip(1, 4.0), clip(2, 4.0)];
        // primeiro da V1: vira transição de entrada (início)
        assert!(p.set_join_transition(0, Transition::Fade, 0.5));
        assert_eq!(p.clips[0].transition, Transition::Fade);
        assert_eq!(p.clips[0].transition_dur, 0.5);
        assert_eq!(p.clips[0].join_transition, Transition::None);
        assert!(p.set_join_transition(0, Transition::None, 0.5));
        assert_eq!(p.clips[0].transition, Transition::None);
        assert!(p.set_join_transition(1, Transition::Wipe, 1.0));
        assert_eq!(p.prev_base_clip(1), Some(0));
        assert_eq!(p.join_transition_progress(1, 0.0), Some(0.0));
        assert_eq!(p.join_transition_progress(1, 0.5), Some(0.5));
        assert_eq!(p.join_transition_progress(1, 1.0), None);
        // tirar sempre pode
        assert!(p.set_join_transition(1, Transition::None, 0.5));
        assert_eq!(p.join_transition_progress(1, 0.2), None);
        // overlay não entra na junção da base
        let mut over = clip(3, 4.0);
        over.track = 1;
        p.clips.push(over);
        assert!(!p.set_join_transition(2, Transition::Fade, 0.5));
    }

    #[test]
    fn old_project_without_join_or_font_opens() {
        let mut p = Project::default();
        p.clips = vec![clip(1, 5.0), clip(2, 5.0)];
        let mut v: serde_json::Value = serde_json::to_value(&p).unwrap();
        for c in v["clips"].as_array_mut().unwrap() {
            let o = c.as_object_mut().unwrap();
            o.remove("join_transition");
            o.remove("join_transition_dur");
            o.remove("transition_dur");
            o.remove("text_font");
            o.remove("text_preset");
            o.remove("text_transparent_bg");
            o.remove("brat_mode");
            o.remove("brat_curve");
        }
        let back: Project = serde_json::from_value(v).unwrap();
        assert_eq!(back.clips[1].join_transition, Transition::None);
        assert_eq!(back.clips[1].join_transition_dur, 0.5);
        assert_eq!(back.clips[1].transition_dur, 0.45);
        assert!(back.clips[1].text_font.is_empty());
        assert_eq!(back.clips[1].text_preset, TextPreset::None);
        assert!(!back.clips[1].text_transparent_bg);
        assert_eq!(back.clips[1].brat_mode, BratMode::WordByWord);
        assert!(back.clips[1].brat_curve.is_empty());
    }

    #[test]
    fn brat_curve_muda_o_instante_das_palavras() {
        // curva vazia = ritmo reto
        assert_eq!(brat_words_shown(&[], 0.5, 6), 4);
        // rápido no começo, devagar depois: mais palavras cedo
        let fast_first = [[0.0, 3.0], [0.5, 3.0], [1.0, 0.2]];
        assert!(brat_words_shown(&fast_first, 0.4, 6) > brat_words_shown(&[], 0.4, 6));
        // devagar no começo: segura as palavras
        let slow_first = [[0.0, 0.2], [0.5, 0.2], [1.0, 3.0]];
        assert!(brat_words_shown(&slow_first, 0.25, 6) < brat_words_shown(&[], 0.25, 6));
        // sempre completa até o fim
        assert_eq!(brat_words_shown(&slow_first, 1.0, 6), 6);
        assert_eq!(brat_words_shown(&fast_first, 0.0, 6), 1);
    }

    #[test]
    fn nearest_transition_target_includes_start_without_tolerance() {
        let mut p = Project::default();
        // V1: [0..4) [4..8) [8..12); overlay não é alvo
        p.clips = vec![clip(1, 4.0), clip(2, 4.0), clip(3, 4.0)];
        let mut over = clip(4, 4.0);
        over.track = 1;
        over.start_time = 6.0;
        p.clips.push(over);
        // início (e antes dele) cai no primeiro clipe
        assert_eq!(p.nearest_transition_target(0.0), Some(0));
        assert_eq!(p.nearest_transition_target(-3.0), Some(0));
        assert_eq!(p.nearest_transition_target(1.9), Some(0));
        // junções, sem limite de distância
        assert_eq!(p.nearest_transition_target(2.1), Some(1));
        assert_eq!(p.nearest_transition_target(6.0), Some(1));
        assert_eq!(p.nearest_transition_target(6.1), Some(2));
        assert_eq!(p.nearest_transition_target(100.0), Some(2));
        // um clipe só: alvo é o início dele
        let mut solo = Project::default();
        solo.clips = vec![clip(1, 4.0)];
        assert_eq!(solo.nearest_transition_target(9.0), Some(0));
        // sem V1: nada
        let mut empty = Project::default();
        let mut o = clip(1, 4.0);
        o.track = 1;
        empty.clips = vec![o];
        assert_eq!(empty.nearest_transition_target(0.0), None);
    }

    #[test]
    fn free_overlay_track_v2_ate_v5_then_none() {
        let mut p = Project::default();
        p.clips = vec![clip(1, 10.0)];
        assert_eq!(p.free_overlay_track(2.0, 4.0), Some(1));
        // V2 ocupada no trecho: vai pra V3
        let mut v2 = clip(2, 4.0);
        v2.track = 1;
        v2.start_time = 1.0;
        p.clips.push(v2);
        assert_eq!(p.free_overlay_track(2.0, 4.0), Some(2));
        // V2 ocupada mas fora do trecho: V2 livre
        assert_eq!(p.free_overlay_track(6.0, 4.0), Some(1));
        // V2/V3 ocupadas: vai pra V4, depois V5, depois nenhuma
        let mut v3 = clip(3, 4.0);
        v3.track = 2;
        v3.start_time = 3.0;
        p.clips.push(v3);
        assert_eq!(p.free_overlay_track(2.0, 4.0), Some(5));
        let mut v4 = clip(4, 4.0);
        v4.track = 5;
        v4.start_time = 3.0;
        p.clips.push(v4);
        assert_eq!(p.free_overlay_track(2.0, 4.0), Some(6));
        let mut v5 = clip(5, 4.0);
        v5.track = 6;
        v5.start_time = 3.0;
        p.clips.push(v5);
        assert_eq!(p.free_overlay_track(2.0, 4.0), None);
        // empilhamento: V2 embaixo ... V5 no topo
        let order: Vec<u8> = p
            .overlays_at(3.5)
            .iter()
            .map(|&i| p.clips[i].track)
            .collect();
        assert_eq!(order, vec![1, 2, 5, 6]);
        // encostando na borda não sobrepõe
        assert_eq!(p.free_overlay_track(5.0, 2.0), Some(1));
    }

    #[test]
    fn new_text_clip_defaults() {
        let c = Clip::new_text(7, TextPreset::Typewriter, 1, 2.5, true);
        assert_eq!(c.kind, MediaKind::Text);
        assert_eq!(c.track, 1);
        assert_eq!(c.start_time, 2.5);
        assert_eq!(c.duration(), 4.0);
        assert!(c.text_transparent_bg);
        assert!(!c.has_audio);
        assert_eq!(c.text_preset, TextPreset::Typewriter);
        assert_eq!(c.link_id, 0);
        assert_eq!(c.group, 0);
        // trava final: nem pedindo V1 o texto nasce na base
        let c = Clip::new_text(10, TextPreset::Typewriter, 0, 0.0, true);
        assert_eq!(c.track, 1);
        // toggle desligado: fundo opaco
        let c = Clip::new_text(8, TextPreset::Scroll, 2, 0.0, false);
        assert!(!c.text_transparent_bg);
        // Brat é a capa: verde sempre, toggle não manda
        let c = Clip::new_text(9, TextPreset::Brat, 1, 0.0, true);
        assert!(!c.text_transparent_bg);
        assert_eq!(c.text, "brat");
        // texto não entra na biblioteca de mídia
        let mut p = Project::default();
        p.clips = vec![clip(1, 5.0), Clip::new_text(2, TextPreset::Scroll, 1, 0.0, true)];
        assert_eq!(p.media_library_indices(), vec![0]);
    }

    #[test]
    fn cover_timeline_stretches_to_last_content() {
        let mut p = Project::default();
        p.clips = vec![clip(1, 10.0)];
        // texto na V2 começando em 2s com 4s: cobre até 10s
        p.clips.push(Clip::new_text(2, TextPreset::Scroll, 1, 2.0, true));
        assert!(p.cover_timeline(1));
        assert_eq!(p.clips[1].duration(), 8.0);
        // já cobrindo: não mexe de novo
        assert!(!p.cover_timeline(1));
        // overlay mais longo que a base manda no fim
        let mut v3 = clip(3, 4.0);
        v3.track = 2;
        v3.start_time = 9.0;
        p.clips.push(v3);
        assert!(p.cover_timeline(1));
        assert_eq!(p.clips[1].duration(), 11.0);
        // sozinho na timeline: nada pra cobrir
        let mut solo = Project::default();
        solo.clips = vec![Clip::new_text(1, TextPreset::Scroll, 1, 0.0, true)];
        assert!(!solo.cover_timeline(0));
        assert_eq!(solo.clips[0].duration(), 4.0);
        // índice inválido
        assert!(!p.cover_timeline(99));
    }

    #[test]
    fn speed_curve_ramp_duration_and_source() {
        let mut c = clip(1, 10.0);
        assert_eq!(c.duration(), 10.0);
        // curva 2x o trecho inteiro: dura metade
        c.speed_curve = vec![[0.0, 2.0], [1.0, 2.0]];
        assert!((c.duration() - 5.0).abs() < 0.05, "{}", c.duration());
        assert!((c.source_elapsed_at(2.5) - 5.0).abs() < 0.1);
        // ramp: começa 0.5x, termina 2x — meio do tempo local
        // ainda não chegou no meio da fonte
        c.speed_curve = vec![[0.0, 0.5], [1.0, 2.0]];
        let dur = c.duration();
        assert!(dur > 5.0 && dur < 20.0, "{dur}");
        assert!(c.source_elapsed_at(dur / 2.0) < 5.0);
        assert!((c.source_elapsed_at(dur) - 10.0).abs() < 0.2);
        assert!((c.effective_speed() - 10.0 / dur).abs() < 0.01);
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
