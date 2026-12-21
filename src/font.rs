//! Fonte bitmap 5x7 desenhada direto no frame (legenda estilo CapCut,
//! sem depender de fonte do sistema). Acentos viram a letra base.

fn glyph(c: char) -> [u8; 7] {
    match c {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x0A, 0x04, 0x04, 0x04, 0x0A, 0x11],
        'Y' => [0x11, 0x0A, 0x04, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x02, 0x04, 0x08, 0x10, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        '?' => [0x0E, 0x11, 0x01, 0x06, 0x04, 0x00, 0x04],
        '.' => [0, 0, 0, 0, 0, 0x0C, 0x0C],
        ',' => [0, 0, 0, 0, 0x0C, 0x04, 0x08],
        '\'' => [0x04, 0x04, 0x08, 0, 0, 0, 0],
        '-' => [0, 0, 0, 0x0E, 0, 0, 0],
        ':' => [0, 0x0C, 0x0C, 0, 0x0C, 0x0C, 0],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '+' => [0, 0x04, 0x04, 0x0E, 0x04, 0x04, 0],
        '*' => [0, 0x15, 0x0E, 0x1F, 0x0E, 0x15, 0],
        '#' => [0x0A, 0x0A, 0x1F, 0x0A, 0x1F, 0x0A, 0x0A],
        '@' => [0x0E, 0x11, 0x17, 0x15, 0x17, 0x10, 0x0E],
        _ => [0; 7],
    }
}

fn normalize(c: char) -> char {
    let up = c.to_uppercase().next().unwrap_or(c);
    match up {
        'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => 'A',
        'É' | 'È' | 'Ê' | 'Ë' => 'E',
        'Í' | 'Ì' | 'Î' => 'I',
        'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'O',
        'Ú' | 'Ù' | 'Û' | 'Ü' => 'U',
        'Ç' => 'C',
        'Ñ' => 'N',
        other => other,
    }
}

/// Desenha `text` centralizado horizontalmente, com o topo em `y_top`.
/// `size` = altura da letra em px (na resolução do frame).
pub fn draw_text(data: &mut [u8], w: u32, h: u32, text: &str, y_top: f32, size: f32) {
    draw_text_styled(data, w, h, text, y_top, size, [255, 255, 255], false, 0.0)
}

/// Igual, com cor, fundo opcional e deslocamento horizontal (animação).
#[allow(clippy::too_many_arguments)]
pub fn draw_text_styled(
    data: &mut [u8],
    w: u32,
    h: u32,
    text: &str,
    y_top: f32,
    size: f32,
    color: [u8; 3],
    bg: bool,
    x_offset: f32,
) {
    let lines: Vec<String> = text.lines().map(|l| l.chars().map(normalize).collect()).collect();
    if lines.iter().all(|l| l.trim().is_empty()) {
        return;
    }
    let max_chars = lines.iter().map(|l| l.chars().count()).max().unwrap_or(1) as f32;
    // encolhe pra caber em 92% da largura
    let mut scale = (size / 7.0).max(1.0);
    let needed = max_chars * 6.0 * scale;
    let max_w = w as f32 * 0.92;
    if needed > max_w {
        scale *= max_w / needed;
    }
    let line_h = 9.0 * scale;
    if bg {
        let bw = (max_chars * 6.0 * scale + scale * 4.0).min(w as f32);
        let bh = lines.len() as f32 * line_h + scale * 2.0;
        let bx = (w as f32 - bw) / 2.0 + x_offset;
        let by = y_top - scale;
        for yy in by.max(0.0) as i32..((by + bh) as i32).min(h as i32) {
            for xx in bx.max(0.0) as i32..((bx + bw) as i32).min(w as i32) {
                let i = ((yy as u32 * w + xx as u32) * 4) as usize;
                if i + 2 < data.len() {
                    data[i] = (data[i] as f32 * 0.25) as u8;
                    data[i + 1] = (data[i + 1] as f32 * 0.25) as u8;
                    data[i + 2] = (data[i + 2] as f32 * 0.25) as u8;
                    // faixa escura precisa de alpha próprio no
                    // clipe de texto transparente
                    data[i + 3] = data[i + 3].max(200);
                }
            }
        }
    }
    for (li, line) in lines.iter().enumerate() {
        let text_w = line.chars().count() as f32 * 6.0 * scale - scale;
        let x0 = (w as f32 - text_w) / 2.0 + x_offset;
        let y0 = y_top + li as f32 * line_h;
        // sombra preta + fantasma magenta + cor por cima (cara cybergrunge)
        for (dx, dy, rgb) in [
            (scale * 0.7, scale * 0.7, [0u8, 0, 0]),
            (-scale * 0.45, 0.0, [255u8, 46, 166]),
            (0.0, 0.0, color),
        ] {
            for (ci, ch) in line.chars().enumerate() {
                let g = glyph(ch);
                for row in 0..7 {
                    for col in 0..5 {
                        if g[row] & (1 << (4 - col)) == 0 {
                            continue;
                        }
                        let px = x0 + dx + (ci as f32 * 6.0 + col as f32) * scale;
                        let py = y0 + dy + row as f32 * scale;
                        fill_rect(data, w, h, px, py, scale.ceil(), rgb);
                    }
                }
            }
        }
    }
}

fn fill_rect(data: &mut [u8], w: u32, h: u32, x: f32, y: f32, size: f32, rgb: [u8; 3]) {
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let s = size.max(1.0) as i32;
    for yy in y0..y0 + s {
        if yy < 0 || yy >= h as i32 {
            continue;
        }
        for xx in x0..x0 + s {
            if xx < 0 || xx >= w as i32 {
                continue;
            }
            let i = ((yy as u32 * w + xx as u32) * 4) as usize;
            if i + 2 < data.len() {
                data[i] = rgb[0];
                data[i + 1] = rgb[1];
                data[i + 2] = rgb[2];
                data[i + 3] = 255;
            }
        }
    }
}

/// Altura total que o texto ocupa (pra posicionar embaixo/centro).
pub fn text_height(text: &str, w: u32, size: f32) -> f32 {
    let lines: Vec<&str> = text.lines().collect();
    let max_chars = lines.iter().map(|l| l.chars().count()).max().unwrap_or(1) as f32;
    let mut scale = (size / 7.0).max(1.0);
    let needed = max_chars * 6.0 * scale;
    let max_w = w as f32 * 0.92;
    if needed > max_w && needed > 0.0 {
        scale *= max_w / needed;
    }
    lines.len().max(1) as f32 * 9.0 * scale
}

/// Desenha um caractere solto (efeito ASCII).
pub fn draw_char(data: &mut [u8], w: u32, h: u32, ch: char, x: f32, y: f32, scale: f32, rgb: [u8; 3]) {
    let g = glyph(normalize(ch));
    for row in 0..7 {
        for col in 0..5 {
            if g[row] & (1 << (4 - col)) == 0 {
                continue;
            }
            fill_rect(data, w, h, x + col as f32 * scale, y + row as f32 * scale, scale.ceil(), rgb);
        }
    }
}

// ---------------------------------------------------------- fontes reais
// Fontes instaladas no computador (0.38): lista os arquivos de
// fonte das pastas do sistema e rasteriza com ab_glyph, com
// cobertura (antialiasing) e acentos de verdade. A fonte bitmap
// acima continua sendo a opção "cybergrunge".

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

/// Uma fonte instalada: nome pra mostrar + caminho do arquivo.
#[derive(Clone, Debug)]
pub struct SystemFont {
    pub name: String,
    pub path: PathBuf,
}

fn font_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(windir) = std::env::var("WINDIR") {
        dirs.push(PathBuf::from(windir).join("Fonts"));
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        dirs.push(
            PathBuf::from(local)
                .join("Microsoft")
                .join("Windows")
                .join("Fonts"),
        );
    }
    for d in [
        "/usr/share/fonts",
        "/usr/local/share/fonts",
        "/System/Library/Fonts",
        "/Library/Fonts",
    ] {
        dirs.push(PathBuf::from(d));
    }
    if let Ok(home) = std::env::var("HOME") {
        dirs.push(PathBuf::from(&home).join(".fonts"));
        dirs.push(PathBuf::from(home).join("Library").join("Fonts"));
    }
    dirs
}

fn collect_fonts(dir: &std::path::Path, depth: u8, out: &mut Vec<SystemFont>) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_fonts(&path, depth + 1, out);
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(ext.as_str(), "ttf" | "otf" | "ttc") {
            continue;
        }
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        if stem.is_empty() {
            continue;
        }
        // "DejaVuSans-Bold" -> "DejaVuSans Bold" (nome legível)
        let name = stem.replace(['-', '_'], " ");
        out.push(SystemFont { name, path });
    }
}

/// Fontes do sistema, uma por arquivo, ordenadas pelo nome.
/// Escaneia uma vez e guarda (a pasta Fonts do Windows é grande).
pub fn system_fonts() -> &'static [SystemFont] {
    static FONTS: OnceLock<Vec<SystemFont>> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut fonts = Vec::new();
        for dir in font_dirs() {
            collect_fonts(&dir, 0, &mut fonts);
        }
        fonts.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
                .then_with(|| a.path.cmp(&b.path))
        });
        fonts.dedup_by(|a, b| a.path == b.path);
        fonts
    })
}

fn load_font(path: &str) -> Option<Arc<ab_glyph::FontArc>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<Arc<ab_glyph::FontArc>>>>> =
        OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = cache.lock().ok()?;
    if let Some(hit) = guard.get(path) {
        return hit.clone();
    }
    let loaded = std::fs::read(path)
        .ok()
        .and_then(|bytes| ab_glyph::FontArc::try_from_vec(bytes).ok())
        .map(Arc::new);
    guard.insert(path.to_string(), loaded.clone());
    loaded
}

/// Altura do texto numa fonte real (linhas * tamanho * 1.25).
pub fn text_height_real(text: &str, size: f32) -> f32 {
    text.lines().count().max(1) as f32 * size * 1.25
}

/// Desenha o texto com uma fonte instalada. Devolve false se a
/// fonte não carregar (arquivo sumiu/formato inválido) — quem
/// chama cai pra fonte bitmap cybergrunge.
#[allow(clippy::too_many_arguments)]
pub fn draw_text_real(
    data: &mut [u8],
    w: u32,
    h: u32,
    text: &str,
    font_path: &str,
    y_top: f32,
    size: f32,
    color: [u8; 3],
    bg: bool,
    x_offset: f32,
) -> bool {
    use ab_glyph::{point, Font, PxScale, ScaleFont};
    let Some(font) = load_font(font_path) else {
        return false;
    };
    let lines: Vec<&str> = text.lines().collect();
    if lines.iter().all(|l| l.trim().is_empty()) {
        return true;
    }
    // encolhe pra caber em 92% da largura, igual à bitmap
    let mut px = size.max(8.0);
    let measure = |px: f32| -> f32 {
        let scaled = font.as_scaled(PxScale::from(px));
        lines
            .iter()
            .map(|line| {
                line.chars()
                    .map(|c| scaled.h_advance(scaled.glyph_id(c)))
                    .sum::<f32>()
            })
            .fold(0.0f32, f32::max)
    };
    let max_w = w as f32 * 0.92;
    let needed = measure(px);
    if needed > max_w && needed > 0.0 {
        px *= max_w / needed;
    }
    let scaled = font.as_scaled(PxScale::from(px));
    let line_h = px * 1.25;
    if bg {
        let bw = (measure(px) + px * 0.8).min(w as f32);
        let bh = lines.len() as f32 * line_h + px * 0.4;
        let bx = (w as f32 - bw) / 2.0 + x_offset;
        let by = y_top - px * 0.2;
        for yy in by.max(0.0) as i32..((by + bh) as i32).min(h as i32) {
            for xx in bx.max(0.0) as i32..((bx + bw) as i32).min(w as i32) {
                let i = ((yy as u32 * w + xx as u32) * 4) as usize;
                if i + 2 < data.len() {
                    data[i] = (data[i] as f32 * 0.25) as u8;
                    data[i + 1] = (data[i + 1] as f32 * 0.25) as u8;
                    data[i + 2] = (data[i + 2] as f32 * 0.25) as u8;
                    // faixa escura precisa de alpha próprio no
                    // clipe de texto transparente
                    data[i + 3] = data[i + 3].max(200);
                }
            }
        }
    }
    for (li, line) in lines.iter().enumerate() {
        let line_w: f32 = line
            .chars()
            .map(|c| scaled.h_advance(scaled.glyph_id(c)))
            .sum();
        let mut caret = (w as f32 - line_w) / 2.0 + x_offset;
        // baseline: topo da linha + ascendente da fonte
        let baseline = y_top + li as f32 * line_h + scaled.ascent();
        let mut prev: Option<ab_glyph::GlyphId> = None;
        for ch in line.chars() {
            let id = scaled.glyph_id(ch);
            if let Some(p) = prev {
                caret += scaled.kern(p, id);
            }
            let glyph = id.with_scale_and_position(PxScale::from(px), point(caret, baseline));
            if let Some(outlined) = font.outline_glyph(glyph) {
                let bounds = outlined.px_bounds();
                // sombra preta deslocada + cor por cima
                for (dx, dy, rgb) in [(2.0f32, 2.0f32, [0u8, 0, 0]), (0.0, 0.0, color)] {
                    outlined.draw(|gx, gy, coverage| {
                        let x = bounds.min.x as i32 + gx as i32 + dx as i32;
                        let y = bounds.min.y as i32 + gy as i32 + dy as i32;
                        if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
                            return;
                        }
                        let i = ((y as u32 * w + x as u32) * 4) as usize;
                        if i + 2 >= data.len() {
                            return;
                        }
                        for c in 0..3 {
                            data[i + c] = (data[i + c] as f32 * (1.0 - coverage)
                                + rgb[c] as f32 * coverage)
                                .clamp(0.0, 255.0) as u8;
                        }
                        data[i + 3] = 255;
                    });
                }
            }
            caret += scaled.h_advance(id);
            prev = Some(id);
        }
    }
    true
}

#[cfg(test)]
mod real_font_tests {
    use super::*;

    #[test]
    fn lista_fontes_do_sistema_e_rasteriza() {
        let fonts = system_fonts();
        // na VM de teste há fontes em /usr/share/fonts; no Windows
        // do Victor, em C:\Windows\Fonts. Sem fonte nenhuma o
        // seletor mostra só a cybergrunge — não é erro.
        if fonts.is_empty() {
            return;
        }
        assert!(fonts.windows(2).all(|p| {
            p[0].name.to_ascii_lowercase() <= p[1].name.to_ascii_lowercase()
        }));
        // acha uma .ttf que rasterize e confere que pintou pixel
        let mut painted = false;
        for f in fonts.iter().filter(|f| {
            f.path.extension().map(|e| e == "ttf").unwrap_or(false)
        }).take(40) {
            let mut data = vec![0u8; (320 * 120 * 4) as usize];
            for i in (3..data.len()).step_by(4) {
                data[i] = 255;
            }
            let ok = draw_text_real(
                &mut data,
                320,
                120,
                "Ação É",
                &f.path.to_string_lossy(),
                20.0,
                48.0,
                [255, 255, 255],
                false,
                0.0,
            );
            if ok && data.chunks(4).any(|p| p[0] > 40) {
                painted = true;
                break;
            }
        }
        assert!(painted, "nenhuma fonte do sistema rasterizou");
        // fonte inexistente devolve false (fallback bitmap)
        let mut data = vec![0u8; (64 * 64 * 4) as usize];
        assert!(!draw_text_real(
            &mut data, 64, 64, "oi", "/nao/existe.ttf", 0.0, 32.0, [255; 3], false, 0.0
        ));
    }
}
