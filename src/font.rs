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
