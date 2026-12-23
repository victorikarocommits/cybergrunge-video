//! Efeitos de distorção aplicados direto nos pixels (RGBA), animados
//! pelo tempo. Servem igual pra prévia e pra exportação.

use crate::font;
use crate::model::{
    b64_encode, BlendMode, ChromaBgMode, Clip, EffectInstance, EffectKind, MediaKind, PaletteRef,
    TextAnim, TextPos, TextPreset, Transition,
};
use std::collections::VecDeque;
use rayon::prelude::*;

#[derive(Clone)]
pub struct Frame {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>, // RGBA
}

impl Frame {
    pub fn new(w: u32, h: u32) -> Self {
        Self { w, h, data: vec![0; (w * h * 4) as usize] }
    }
    pub fn px(&self, x: i32, y: i32) -> [u8; 4] {
        let x = x.clamp(0, self.w as i32 - 1) as u32;
        let y = y.clamp(0, self.h as i32 - 1) as u32;
        let i = ((y * self.w + x) * 4) as usize;
        [self.data[i], self.data[i + 1], self.data[i + 2], self.data[i + 3]]
    }
}

/// Hash determinístico 0..1 (ruído estável entre prévia e exportação).
fn hash01(a: i64, b: i64, c: i64) -> f32 {
    let mut x = (a as u64).wrapping_mul(0x9E3779B97F4A7C15)
        ^ (b as u64).wrapping_mul(0xC2B2AE3D27D4EB4F)
        ^ (c as u64).wrapping_mul(0x165667B19E3779F9);
    x ^= x >> 29;
    x = x.wrapping_mul(0xBF58476D1CE4E5B9);
    x ^= x >> 32;
    (x >> 40) as f32 * (1.0 / 16_777_216.0)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn clamp255(v: f32) -> u8 {
    v.clamp(0.0, 255.0) as u8
}
fn lum(r: f32, g: f32, b: f32) -> f32 {
    0.299 * r + 0.587 * g + 0.114 * b
}

thread_local! {
    /// Fator de tamanho/detalhe do efeito sendo aplicado (param 2).
    static DETAIL: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
    static PARAMS: std::cell::Cell<[f32; 3]> = const { std::cell::Cell::new([50.0, 50.0, 100.0]) };
    /// Referência do Copy Color Grading sendo aplicado (vem do
    /// EffectInstance, igual ao PARAMS). None = sem referência,
    /// efeito não faz nada.
    static PALETTE_REF: std::cell::RefCell<Option<PaletteRef>> =
        const { std::cell::RefCell::new(None) };
}
fn detail() -> f32 {
    DETAIL.with(|d| d.get())
}

/// Estado temporal dos efeitos que dependem de frames anteriores
/// (eco, feedback, stutter, slitscan temporal). Um por clipe na
/// exportação; na prévia, reseta ao buscar/trocar de clipe.
#[derive(Clone, Default)]
pub struct FxState {
    pub prev: Option<Frame>,
    pub history: VecDeque<Frame>,
    /// Frames limpos (antes da pilha) — fonte do corte seco do Gross Beat.
    pub raw_history: VecDeque<Frame>,
    pub count: u64,
    pub held: Option<Frame>,
    /// Último t visto e dt entre frames (p/ converter segundos de
    /// atraso do Gross Beat em frames na fps real, não fixa em 30).
    pub last_t: Option<f64>,
    pub frame_dt: f64,
}

impl FxState {
    pub fn reset(&mut self) {
        self.prev = None;
        self.history.clear();
        self.raw_history.clear();
        self.count = 0;
        self.held = None;
        self.last_t = None;
        self.frame_dt = 0.0;
    }
}

/// Aplica uma lista de efeitos na ordem da pilha (usado no clipe e na demo).
pub fn apply_effects(frame: &mut Frame, effects: &[EffectInstance], t: f64, state: &mut FxState) {
    if let Some(prev_t) = state.last_t {
        let dt = t - prev_t;
        if dt > 0.0001 && dt < 1.0 {
            state.frame_dt = dt;
        }
    }
    state.last_t = Some(t);
    let gross_extreme = effects
        .iter()
        .any(|e| e.enabled && e.kind == EffectKind::GrossBeatFx && gross_beat_extreme(e.params[0]));
    if effects.iter().any(|e| e.enabled && e.kind == EffectKind::GrossBeatFx) {
        state.raw_history.push_back(frame.clone());
        // extremos alcançam até 6 ciclos atrás: histórico maior
        let cap = if gross_extreme { 300 } else { 90 };
        while state.raw_history.len() > cap {
            state.raw_history.pop_front();
        }
    }
    for e in effects {
        if e.enabled && e.intensity > 0.5 {
            // ajustes próprios: velocidade (tempo), detalhe (fator
            // guardado p/ efeitos de tamanho), mistura com o original
            // Gross Beat extremo: params[0] é o preset (105..200),
            // não velocidade — tempo real, ciclo manda no params[1]
            let speed = if e.kind == EffectKind::GrossBeatFx && gross_beat_extreme(e.params[0]) {
                1.0
            } else {
                0.25 + (e.params[0] / 100.0) * 2.75
            };
            let detail = 0.3 + (e.params[1] / 100.0) * 1.7;
            let mix_amt = (e.params[2] / 100.0).clamp(0.0, 1.0);
            DETAIL.with(|d| d.set(detail));
            PARAMS.with(|p| p.set(e.params));
            PALETTE_REF.with(|p| *p.borrow_mut() = e.palette.clone());
            // transparência do clipe (CD 3D/Disco sem fundo, PNG,
            // WebM alpha): guarda o alpha de entrada pra efeito
            // nenhum achatar ele em 255 e virar fundo preto.
            // Chroma Key é a exceção: ele é quem cria o alpha.
            let alpha_cap: Option<Vec<u8>> = if e.kind != EffectKind::ChromaKey
                && frame.data.chunks_exact(4).any(|p| p[3] < 255)
            {
                Some(frame.data.chunks_exact(4).map(|p| p[3]).collect())
            } else {
                None
            };
            if e.blend != BlendMode::Normal {
                // mesclagem dentro do efeito: compõe o resultado sobre
                // o frame de entrada. A "Mistura" (params[2]) vira a
                // opacidade da composição — exceto Gross Beat (corte
                // seco, params[2] ignorado) e Chroma Key (params[2] é
                // suavidade), que compõem a 100%.
                let before = frame.clone();
                apply_one(frame, e.kind, (e.intensity / 100.0).clamp(0.0, 1.0), t * speed as f64, state);
                let result = frame.clone();
                *frame = before;
                let opacity = if e.kind == EffectKind::GrossBeatFx
                    || e.kind == EffectKind::ChromaKey
                {
                    1.0
                } else {
                    mix_amt
                };
                blend_frames(frame, &result, e.blend, opacity, (t * 24.0) as i64);
                // blend_frames força alpha 255: restaura o alpha do
                // resultado (chroma/máscara não vazam transparência)
                frame.data.par_chunks_mut(1 << 16).zip(result.data.par_chunks(1 << 16)).for_each(|(dst, src)| {
                    for i in (3..dst.len()).step_by(4) {
                        dst[i] = src[i];
                    }
                });
            } else if mix_amt < 0.999 && e.kind != EffectKind::GrossBeatFx && e.kind != EffectKind::ChromaKey {
                let before = frame.clone();
                apply_one(frame, e.kind, (e.intensity / 100.0).clamp(0.0, 1.0), t * speed as f64, state);
                frame.data.par_chunks_mut(1 << 16).zip(before.data.par_chunks(1 << 16)).for_each(|(dst, src)| {
                    for i in 0..dst.len() {
                        dst[i] = mix(src[i] as f32, dst[i] as f32, mix_amt) as u8;
                    }
                });
            } else {
                apply_one(frame, e.kind, (e.intensity / 100.0).clamp(0.0, 1.0), t * speed as f64, state);
            }
            if let Some(cap) = &alpha_cap {
                frame
                    .data
                    .par_chunks_mut(4)
                    .zip(cap.par_iter())
                    .for_each(|(px, &a)| {
                        if px[3] > a {
                            px[3] = a;
                        }
                    });
            }
        }
    }
    // guarda o resultado pros efeitos temporais do próximo frame
    if effects.iter().any(|e| e.enabled && e.kind.is_stateful()) {
        // um clone só: prev e history guardam o mesmo frame;
        // quem usa history (slitscan) e quem usa prev (eco)
        // leem o mesmo conteúdo
        state.history.push_back(frame.clone());
        state.prev = state.history.back().cloned();
        let cap = if gross_extreme {
            300
        } else if effects.iter().any(|e| e.enabled && e.kind == EffectKind::GrossBeatFx) {
            90
        } else {
            16
        };
        while state.history.len() > cap {
            state.history.pop_front();
        }
    }
    state.count += 1;
}

fn sample_bilinear_rgba(frame: &Frame, u: f32, v: f32) -> [f32; 4] {
    let x = (u * frame.w as f32 - 0.5).clamp(0.0, frame.w as f32 - 1.0);
    let y = (v * frame.h as f32 - 0.5).clamp(0.0, frame.h as f32 - 1.0);
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let p00 = frame.px(x0, y0);
    let p10 = frame.px(x0 + 1, y0);
    let p01 = frame.px(x0, y0 + 1);
    let p11 = frame.px(x0 + 1, y0 + 1);
    let mut out = [0f32; 4];
    for c in 0..4 {
        out[c] = mix(
            mix(p00[c] as f32, p10[c] as f32, fx),
            mix(p01[c] as f32, p11[c] as f32, fx),
            fy,
        );
    }
    out
}

fn sample_bilinear(frame: &Frame, u: f32, v: f32) -> [f32; 3] {
    let x = (u * frame.w as f32 - 0.5).clamp(0.0, frame.w as f32 - 1.0);
    let y = (v * frame.h as f32 - 0.5).clamp(0.0, frame.h as f32 - 1.0);
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let p00 = frame.px(x0, y0);
    let p10 = frame.px(x0 + 1, y0);
    let p01 = frame.px(x0, y0 + 1);
    let p11 = frame.px(x0 + 1, y0 + 1);
    let mut out = [0f32; 3];
    for c in 0..3 {
        out[c] = mix(
            mix(p00[c] as f32, p10[c] as f32, fx),
            mix(p01[c] as f32, p11[c] as f32, fx),
            fy,
        );
    }
    out
}

/// Capa de álbum girando em 3D COM PROFUNDIDADE: é uma caixa de
/// verdade — frente, verso, lombada e laterais com espessura —
/// girando no eixo vertical, perspectiva leve e sombreamento por
/// face. `angle` em radianos (0 = frente reta pra câmera).
pub fn render_cover3d(
    front: &Frame,
    back: &Frame,
    spine_tex: Option<&Frame>,
    angle: f32,
    size: u32,
    cover_frac: f32,
    bg: [u8; 3],
) -> Frame {
    let mut out = Frame::new(size, size);
    for i in 0..(size * size) as usize {
        out.data[i * 4] = bg[0];
        out.data[i * 4 + 1] = bg[1];
        out.data[i * 4 + 2] = bg[2];
        out.data[i * 4 + 3] = 255;
    }
    let half = size as f32 * cover_frac / 2.0;
    let depth = half * 0.09; // espessura da capa (profundidade)
    let cx = size as f32 / 2.0;
    let cy = size as f32 / 2.0;
    let focal = size as f32 * 2.2;
    let (sin, cos) = angle.sin_cos();

    // projeta ponto 3D -> (x, y, z na câmera; menor = mais perto)
    let project = |x: f32, y: f32, z: f32| -> (f32, f32, f32) {
        let xr = x * cos - z * sin;
        let zr = x * sin + z * cos;
        let s = focal / (focal + zr);
        (cx + xr * s, cy + y * s, zr)
    };

    let mut zbuf = vec![f32::INFINITY; (size * size) as usize];

    // face: 4 cantos 3D (u,v), textura opcional, cor sólida, brilho
    struct Face<'a> {
        corners: [(f32, f32, f32); 4], // (0,0) (1,0) (1,1) (0,1)
        tex: Option<&'a Frame>,
        solid: [f32; 3],
        shade: f32,
    }
    let d = depth / 2.0;
    let spine = [38.0, 30.0, 52.0]; // lombada grafite violeta
    let pages = [205.0, 200.0, 190.0]; // lateral clara (páginas/encarte)
    let faces = [
        // frente (z=-d, virada pra câmera no ângulo 0)
        Face {
            corners: [(-half, -half, -d), (half, -half, -d), (half, half, -d), (-half, half, -d)],
            tex: Some(front),
            solid: [0.0; 3],
            shade: 0.5 + 0.5 * cos.abs(),
        },
        // verso (z=+d, textura espelhada pra ler certo)
        Face {
            corners: [(half, -half, d), (-half, -half, d), (-half, half, d), (half, half, d)],
            tex: Some(back),
            solid: [0.0; 3],
            shade: 0.5 + 0.5 * cos.abs(),
        },
        // lombada (x=-half), imagem definida pelo usuário
        Face {
            corners: [(-half, -half, d), (-half, -half, -d), (-half, half, -d), (-half, half, d)],
            tex: spine_tex,
            solid: spine,
            shade: 0.45 + 0.55 * sin.abs(),
        },
        // lateral direita (x=+half, páginas)
        Face {
            corners: [(half, -half, -d), (half, -half, d), (half, half, d), (half, half, -d)],
            tex: None,
            solid: pages,
            shade: 0.4 + 0.6 * sin.abs(),
        },
        // topo (y=-half)
        Face {
            corners: [(-half, -half, d), (half, -half, d), (half, -half, -d), (-half, -half, -d)],
            tex: None,
            solid: pages,
            shade: 0.55,
        },
        // base (y=+half)
        Face {
            corners: [(-half, half, -d), (half, half, -d), (half, half, d), (-half, half, d)],
            tex: None,
            solid: spine,
            shade: 0.4,
        },
    ];

    for face in &faces {
        let pts: Vec<(f32, f32, f32)> = face
            .corners
            .iter()
            .map(|&(x, y, z)| project(x, y, z))
            .collect();
        let min_x = pts.iter().map(|p| p.0).fold(f32::INFINITY, f32::min).floor().max(0.0) as i32;
        let max_x = pts.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max).ceil().min(size as f32 - 1.0) as i32;
        let min_y = pts.iter().map(|p| p.1).fold(f32::INFINITY, f32::min).floor().max(0.0) as i32;
        let max_y = pts.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max).ceil().min(size as f32 - 1.0) as i32;
        if max_x < min_x || max_y < min_y {
            continue;
        }
        // dois triângulos, interpolação com correção de perspectiva
        let uvs = [(0.0f32, 0.0f32), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
        for tri in [[0usize, 1, 2], [0, 2, 3]] {
            let (ax, ay, az) = pts[tri[0]];
            let (bx, by, bz) = pts[tri[1]];
            let (cx2, cy2, cz) = pts[tri[2]];
            let area = (bx - ax) * (cy2 - ay) - (by - ay) * (cx2 - ax);
            if area.abs() < 0.001 {
                continue;
            }
            for y in min_y..=max_y {
                for x in min_x..=max_x {
                    let px = x as f32 + 0.5;
                    let py = y as f32 + 0.5;
                    let w0 = ((bx - px) * (cy2 - py) - (by - py) * (cx2 - px)) / area;
                    let w1 = ((cx2 - px) * (ay - py) - (cy2 - py) * (ax - px)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < -0.001 || w1 < -0.001 || w2 < -0.001 {
                        continue;
                    }
                    // perspectiva: interpola 1/(focal+z)
                    let iw = w0 / (focal + az) + w1 / (focal + bz) + w2 / (focal + cz);
                    if iw <= 0.0 {
                        continue;
                    }
                    let z = 1.0 / iw - focal;
                    let idx = (y as u32 * size + x as u32) as usize;
                    if z >= zbuf[idx] {
                        continue;
                    }
                    let u = (w0 * uvs[tri[0]].0 / (focal + az)
                        + w1 * uvs[tri[1]].0 / (focal + bz)
                        + w2 * uvs[tri[2]].0 / (focal + cz))
                        / iw;
                    let v = (w0 * uvs[tri[0]].1 / (focal + az)
                        + w1 * uvs[tri[1]].1 / (focal + bz)
                        + w2 * uvs[tri[2]].1 / (focal + cz))
                        / iw;
                    let rgb = match face.tex {
                        Some(tex) => sample_bilinear(tex, u.clamp(0.0, 1.0), v.clamp(0.0, 1.0)),
                        None => face.solid,
                    };
                    zbuf[idx] = z;
                    let i = idx * 4;
                    out.data[i] = clamp255(rgb[0] * face.shade);
                    out.data[i + 1] = clamp255(rgb[1] * face.shade);
                    out.data[i + 2] = clamp255(rgb[2] * face.shade);
                }
            }
        }
    }
    out
}

/// CD 3D (jewel case) girando INCLINADO: caixa de CD de verdade —
/// moldura clara de plástico ao redor da capa, lombada preta à
/// esquerda, brilho especular forte varrendo a capa conforme o
/// ângulo (luz fixa, igual ao vídeo de referência), fundo escuro
/// roxo/magenta com estrelas. Inclinação em radianos nos dois
/// eixos: `tilt_v` vertical (topo pra trás, perspectiva de cima)
/// e `tilt_h` horizontal (tomba de lado); 0/0 = giro reto igual
/// à Capa 3D. `transparent_bg` deixa o fundo com
/// alpha 0 (pra gerar WebM com transparência). Verso `None`
/// desenha a bandeja escura com o disco do CD.
#[allow(clippy::too_many_arguments)]
pub fn render_cd3d(
    front: &Frame,
    back: Option<&Frame>,
    spine_tex: Option<&Frame>,
    angle: f32,
    tilt_v: f32,
    tilt_h: f32,
    size: u32,
    cover_frac: f32,
    transparent_bg: bool,
) -> Frame {
    let mut out = Frame::new(size, size);
    // fundo: degradê roxo escuro -> magenta no horizonte + estrelas
    if !transparent_bg {
        let s = size as f32;
        for y in 0..size {
            let v = y as f32 / s;
            for x in 0..size {
                let u = x as f32 / s;
                // brilho magenta atrás da caixa, mais forte no meio-baixo
                let glow = (-(((u - 0.5) * 1.6).powi(2) + ((v - 0.62) * 1.9).powi(2))).exp();
                let mut r = mix(16.0, 46.0, v) + glow * 105.0;
                let mut g = mix(6.0, 10.0, v) + glow * 14.0;
                let mut b = mix(34.0, 58.0, v) + glow * 78.0;
                // vinheta
                let vig = 1.0 - 0.45 * (((u - 0.5) * 2.0).powi(2) + ((v - 0.5) * 2.0).powi(2)).min(1.0);
                r *= vig;
                g *= vig;
                b *= vig;
                // estrelinhas determinísticas (não piscam: loop limpo)
                let cell = 7i64;
                let (cx, cy) = (x as i64 / cell, y as i64 / cell);
                if hash01(cx, cy, 77) > 0.965 {
                    let sx = (hash01(cx, cy, 78) * cell as f32) as i64;
                    let sy = (hash01(cx, cy, 79) * cell as f32) as i64;
                    if x as i64 % cell == sx && y as i64 % cell == sy {
                        let tw = 120.0 + hash01(cx, cy, 80) * 135.0;
                        r += tw;
                        g += tw;
                        b += tw;
                    }
                }
                let i = ((y * size + x) * 4) as usize;
                out.data[i] = clamp255(r);
                out.data[i + 1] = clamp255(g);
                out.data[i + 2] = clamp255(b);
                out.data[i + 3] = 255;
            }
        }
    }
    let half = size as f32 * cover_frac / 2.0;
    let depth = half * 0.13; // jewel case é mais grossa que a capa
    let cx = size as f32 / 2.0;
    let cy = size as f32 / 2.0;
    let focal = size as f32 * 2.2;
    let (sin, cos) = angle.sin_cos();
    let (tsin, tcos) = tilt_v.sin_cos();
    // horizontal: tomba de lado (roll no eixo da tela)
    let (rsin, rcos) = tilt_h.sin_cos();

    // giro no eixo vertical -> inclina pra trás (X) -> tomba (Z)
    let project = |x: f32, y: f32, z: f32| -> (f32, f32, f32) {
        let xr = x * cos - z * sin;
        let zr = x * sin + z * cos;
        // topo pra trás: gira em X (y pra cima afasta)
        let yr = y * tcos - zr * tsin;
        let zr2 = y * tsin + zr * tcos;
        let x2 = xr * rcos - yr * rsin;
        let y2 = xr * rsin + yr * rcos;
        let s = focal / (focal + zr2);
        (cx + x2 * s, cy + y2 * s, zr2)
    };

    let mut zbuf = vec![f32::INFINITY; (size * size) as usize];

    // kind: 0 frente, 1 verso, 2 lombada, 3 lateral plástica
    struct Face<'a> {
        corners: [(f32, f32, f32); 4],
        tex: Option<&'a Frame>,
        solid: [f32; 3],
        shade: f32,
        kind: u8,
    }
    let d = depth / 2.0;
    let plastic = [215.0, 218.0, 225.0]; // plástico claro da caixa
    let faces = [
        Face {
            corners: [(-half, -half, -d), (half, -half, -d), (half, half, -d), (-half, half, -d)],
            tex: Some(front),
            solid: [0.0; 3],
            shade: 0.55 + 0.45 * cos.abs(),
            kind: 0,
        },
        Face {
            corners: [(half, -half, d), (-half, -half, d), (-half, half, d), (half, half, d)],
            tex: back,
            solid: [18.0, 16.0, 24.0], // bandeja escura (sem verso)
            shade: 0.55 + 0.45 * cos.abs(),
            kind: 1,
        },
        // lombada preta (x=-half), imagem do usuário se houver
        Face {
            corners: [(-half, -half, d), (-half, -half, -d), (-half, half, -d), (-half, half, d)],
            tex: spine_tex,
            solid: [8.0, 8.0, 10.0],
            shade: 0.5 + 0.5 * sin.abs(),
            kind: 2,
        },
        // lateral direita: plástico transparente claro
        Face {
            corners: [(half, -half, -d), (half, -half, d), (half, half, d), (half, half, -d)],
            tex: None,
            solid: plastic,
            shade: 0.45 + 0.55 * sin.abs(),
            kind: 3,
        },
        // topo: plástico claro (a inclinação mostra ele)
        Face {
            corners: [(-half, -half, d), (half, -half, d), (half, -half, -d), (-half, -half, -d)],
            tex: None,
            solid: plastic,
            shade: 0.75,
            kind: 3,
        },
        // base: plástico claro sombreado
        Face {
            corners: [(-half, half, -d), (half, half, -d), (half, half, d), (-half, half, d)],
            tex: None,
            solid: plastic,
            shade: 0.45,
            kind: 3,
        },
    ];

    // brilho especular: luz fixa em cima; a faixa de brilho varre
    // a capa conforme o ângulo (pico quando a face reflete a luz)
    let facing = cos.abs();
    let sweep = 0.5 + 0.85 * sin; // posição da faixa em u (sai da capa nas pontas)

    for face in &faces {
        let pts: Vec<(f32, f32, f32)> = face
            .corners
            .iter()
            .map(|&(x, y, z)| project(x, y, z))
            .collect();
        let min_x = pts.iter().map(|p| p.0).fold(f32::INFINITY, f32::min).floor().max(0.0) as i32;
        let max_x = pts.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max).ceil().min(size as f32 - 1.0) as i32;
        let min_y = pts.iter().map(|p| p.1).fold(f32::INFINITY, f32::min).floor().max(0.0) as i32;
        let max_y = pts.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max).ceil().min(size as f32 - 1.0) as i32;
        if max_x < min_x || max_y < min_y {
            continue;
        }
        let uvs = [(0.0f32, 0.0f32), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
        for tri in [[0usize, 1, 2], [0, 2, 3]] {
            let (ax, ay, az) = pts[tri[0]];
            let (bx, by, bz) = pts[tri[1]];
            let (cx2, cy2, cz) = pts[tri[2]];
            let area = (bx - ax) * (cy2 - ay) - (by - ay) * (cx2 - ax);
            if area.abs() < 0.001 {
                continue;
            }
            for y in min_y..=max_y {
                for x in min_x..=max_x {
                    let px = x as f32 + 0.5;
                    let py = y as f32 + 0.5;
                    let w0 = ((bx - px) * (cy2 - py) - (by - py) * (cx2 - px)) / area;
                    let w1 = ((cx2 - px) * (ay - py) - (cy2 - py) * (ax - px)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < -0.001 || w1 < -0.001 || w2 < -0.001 {
                        continue;
                    }
                    let iw = w0 / (focal + az) + w1 / (focal + bz) + w2 / (focal + cz);
                    if iw <= 0.0 {
                        continue;
                    }
                    let z = 1.0 / iw - focal;
                    let idx = (y as u32 * size + x as u32) as usize;
                    if z >= zbuf[idx] {
                        continue;
                    }
                    let u = ((w0 * uvs[tri[0]].0 / (focal + az)
                        + w1 * uvs[tri[1]].0 / (focal + bz)
                        + w2 * uvs[tri[2]].0 / (focal + cz))
                        / iw)
                        .clamp(0.0, 1.0);
                    let v = ((w0 * uvs[tri[0]].1 / (focal + az)
                        + w1 * uvs[tri[1]].1 / (focal + bz)
                        + w2 * uvs[tri[2]].1 / (focal + cz))
                        / iw)
                        .clamp(0.0, 1.0);
                    let mut rgb = match face.kind {
                        0 | 1 => {
                            // jewel case: lombada preta à esquerda,
                            // moldura clara ao redor, capa dentro
                            if u < 0.055 {
                                [10.0, 10.0, 12.0] // lombada preta
                            } else if u < 0.075 || u > 0.975 || v < 0.025 || v > 0.975 {
                                plastic // borda branca da caixa
                            } else if face.kind == 1 && face.tex.is_none() {
                                // bandeja com o disco do CD
                                let du = u - 0.52;
                                let dv = v - 0.5;
                                let dist = (du * du + dv * dv).sqrt();
                                if dist < 0.34 && dist > 0.055 {
                                    let ang = dv.atan2(du);
                                    let rainbow = 0.5 + 0.5 * (ang * 3.0 + dist * 22.0).sin();
                                    [
                                        150.0 + rainbow * 70.0,
                                        155.0 + (1.0 - rainbow) * 55.0,
                                        175.0 + rainbow * 45.0,
                                    ]
                                } else if dist <= 0.055 {
                                    [30.0, 30.0, 36.0] // furo do meio
                                } else {
                                    face.solid
                                }
                            } else {
                                let tu = (u - 0.075) / 0.90;
                                let tv = (v - 0.025) / 0.95;
                                match face.tex {
                                    Some(tex) => sample_bilinear(tex, tu.clamp(0.0, 1.0), tv.clamp(0.0, 1.0)),
                                    None => face.solid,
                                }
                            }
                        }
                        _ => match face.tex {
                            Some(tex) => sample_bilinear(tex, u, v),
                            None => face.solid,
                        },
                    };
                    for c in 0..3 {
                        rgb[c] *= face.shade;
                    }
                    // plástico: brilho especular varrendo + véu leve
                    if (face.kind == 0 || face.kind == 1) && u > 0.075 {
                        let band = (-((u * 0.85 + v * 0.30 - sweep) * 2.6).powi(2)).exp();
                        let spec = band * facing.powf(1.5) * if face.kind == 0 { 235.0 } else { 80.0 };
                        let veil = 14.0 * facing;
                        for c in 0..3 {
                            rgb[c] += spec + veil;
                        }
                    } else if face.kind == 3 {
                        // filete de luz na lateral plástica
                        let spec = (-((v - 0.25) * 3.0).powi(2)).exp() * 60.0 * sin.abs();
                        for c in 0..3 {
                            rgb[c] += spec;
                        }
                    }
                    zbuf[idx] = z;
                    let i = idx * 4;
                    out.data[i] = clamp255(rgb[0]);
                    out.data[i + 1] = clamp255(rgb[1]);
                    out.data[i + 2] = clamp255(rgb[2]);
                    out.data[i + 3] = 255;
                }
            }
        }
    }
    out
}

/// Transformação livre (Ctrl+T): escala a mídia em torno do centro
/// (deslocado por ox/oy, em fração do canvas) com amostragem
/// bilinear; fora da mídia fica preto. Igual na prévia e na
/// exportação, porque os dois passam por process_clip_frame.
/// Tipo de disco do gerador "Disco na capa".
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DiscKind {
    Vinyl,
    Cd,
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

type V3 = [f32; 3];

fn v_dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn v_add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn v_sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn v_scale(a: V3, s: f32) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn v_norm(a: V3) -> V3 {
    let l = v_dot(a, a).sqrt().max(1e-6);
    v_scale(a, 1.0 / l)
}
fn v_reflect(d: V3, n: V3) -> V3 {
    v_sub(d, v_scale(n, 2.0 * v_dot(d, n)))
}

/// Cor espectral aproximada de um comprimento de onda (nm),
/// 0..1 por canal. Fora do visível volta preto.
fn wavelength_rgb(lambda: f32) -> [f32; 3] {
    if !(380.0..=720.0).contains(&lambda) {
        return [0.0; 3];
    }
    // mistura de gaussianas centradas no violeta/azul/verde/
    // amarelo/vermelho — espectro suave, sem degrau de paleta
    let g = |c: f32, w: f32| (-((lambda - c) / w).powi(2)).exp();
    let r = g(650.0, 62.0) + 0.55 * g(590.0, 34.0) + 0.28 * g(410.0, 26.0);
    let gg = g(535.0, 52.0) + 0.45 * g(585.0, 36.0);
    let b = g(455.0, 44.0) + 0.65 * g(405.0, 30.0);
    let m = r.max(gg).max(b).max(1e-4);
    [r / m, gg / m, b / m]
}

/// Ambiente de estúdio procedural refletido nas superfícies:
/// sala escura azulada, softbox grande em cima-esquerda atrás da
/// câmera, faixa de luz à direita e rebatimento quente do chão.
/// É isso que dá o brilho "de verdade" no disco e no plástico —
/// reflexo de ambiente, não gradiente pintado.
fn studio_env(dir: V3) -> [f32; 3] {
    let t = (0.5 - dir[1] * 0.55).clamp(0.0, 1.0);
    let mut col = [
        mix(16.0, 74.0, t),
        mix(18.0, 80.0, t),
        mix(26.0, 96.0, t),
    ];
    let softbox = v_norm([-0.42, -0.52, -0.74]);
    let d = v_dot(dir, softbox).max(0.0);
    let glow = d.powi(14) * 120.0 + d.powi(70) * 230.0;
    let strip = v_norm([0.68, -0.08, -0.73]);
    let d2 = v_dot(dir, strip).max(0.0);
    let glow2 = d2.powi(26) * 95.0 + d2.powi(120) * 130.0;
    // janela baixa atrás (horizonte claro refletido na parte de baixo)
    let horizon = (-((dir[1] - 0.34) * 4.2).powi(2)).exp()
        * smoothstep(0.1, -0.5, dir[2])
        * 42.0;
    for c in 0..3 {
        col[c] += glow + glow2 + horizon;
    }
    col[0] += smoothstep(0.25, 0.9, dir[1]) * 14.0; // chão quente
    col
}

/// Distância com sinal até um polígono convexo (negativo dentro).
fn polygon_signed_distance(p: (f32, f32), poly: &[(f32, f32)]) -> f32 {
    let mut d2_min = f32::INFINITY;
    let mut inside = false;
    let n = poly.len();
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        let ab = (b.0 - a.0, b.1 - a.1);
        let ap = (p.0 - a.0, p.1 - a.1);
        let t = ((ap.0 * ab.0 + ap.1 * ab.1) / (ab.0 * ab.0 + ab.1 * ab.1).max(1e-6))
            .clamp(0.0, 1.0);
        let dx = ap.0 - ab.0 * t;
        let dy = ap.1 - ab.1 * t;
        d2_min = d2_min.min(dx * dx + dy * dy);
        if (a.1 > p.1) != (b.1 > p.1) {
            let x_int = a.0 + (p.1 - a.1) / (b.1 - a.1) * (b.0 - a.0);
            if p.0 < x_int {
                inside = !inside;
            }
        }
    }
    let d = d2_min.sqrt();
    if inside { -d } else { d }
}

/// Gerador "Disco na capa": caixa de CD (jewel case) MEIO 3D —
/// profundidade, lombada, moldura de plástico com brilho,
/// leve perspectiva/inclinação igual ao CD 3D — com o disco
/// saindo por trás dela pela direita, girando no sentido
/// horário (`angle` crescente = horário na tela) e sombra de
/// contato da caixa caindo no disco. Fundo transparente
/// (alpha 0) ou chroma verde.
///
/// Brilho do disco é shader de luz, não gradiente:
/// - CD: prata metálica refletindo o ambiente + difração de
///   verdade nos sulcos (rede de difração radial: a cor sai do
///   comprimento de onda que a geometria luz/olho/sulco manda,
///   ordens 2 e 3, várias luzes) + especular anisotrópico,
///   miolo transparente, anel de empilhamento e borda de
///   policarbonato com chanfro.
/// - Vinil: preto brilhante com sulcos concêntricos,
///   separadores de faixa, reflexo anisotrópico ao longo dos
///   sulcos (Kajiya-Kay) + ambiente refletido com a normal
///   perturbada pelo sulco, rótulo fosco.
/// Rótulo central gira junto: imagem da capa ou cor sólida.
/// Com voltas inteiras o loop é perfeito. Renderiza em 2x e
/// reduz (anti-alias nas bordas da caixa e do disco).
#[allow(clippy::too_many_arguments)]
pub fn render_disc_overlay(
    cover: &Frame,
    angle: f32,
    size: u32,
    cover_frac: f32,
    kind: DiscKind,
    label_use_cover: bool,
    label_color: [u8; 3],
    chroma_green: bool,
) -> Frame {
    // ---------- geometria da cena (unidades de objeto) ----------
    // capa centrada em x=-0.16, disco com centro na borda direita
    // da capa (x=+0.16), metade escondida atrás da caixa
    let half = 0.32f32; // metade do lado da capa
    let cover_cx = -0.16f32;
    let disc_cx = cover_cx + half;
    let disc_r = half * 1.0;
    let depth = 0.072f32; // espessura da jewel case
    let disc_z = depth / 2.0 + 0.020; // disco atrás da caixa
    let focal = 3.1f32;
    // inclinação meio 3D igual ao CD 3D: yaw + pitch + tombinho
    let yaw = -15.0f32.to_radians();
    let pitch = 9.0f32.to_radians();
    let roll = -1.6f32.to_radians();
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let (sr, cr) = roll.sin_cos();
    // objeto -> câmera (yaw Y, pitch X, roll Z)
    let rotate = |p: V3| -> V3 {
        let x1 = p[0] * cy + p[2] * sy;
        let z1 = -p[0] * sy + p[2] * cy;
        let y2 = p[1] * cp - z1 * sp;
        let z2 = p[1] * sp + z1 * cp;
        [x1 * cr - y2 * sr, x1 * sr + y2 * cr, z2]
    };
    // câmera -> objeto (inversa)
    let unrotate = |p: V3| -> V3 {
        let x1 = p[0] * cr + p[1] * sr;
        let y2 = -p[0] * sr + p[1] * cr;
        let y1 = y2 * cp + p[2] * sp;
        let z1 = -y2 * sp + p[2] * cp;
        [x1 * cy - z1 * sy, y1, x1 * sy + z1 * cy]
    };

    // supersampling 4/3: anti-alias nas bordas sem custar 4x
    let s2 = (size * 4 / 3).max(size);
    let ss_ratio = s2 as f32 / size as f32;
    let side = size as f32 * cover_frac.clamp(0.2, 0.68);
    let unit = side * ss_ratio / (2.0 * half); // px internos por unidade
    let center = s2 as f32 / 2.0;
    let project = |p: V3| -> (f32, f32, f32) {
        let c = rotate(p);
        let k = unit * focal / (focal + c[2]);
        (center + c[0] * k, center + c[1] * k, c[2])
    };

    // cantos da caixa projetados + silhueta (pra sombra no disco)
    let mut corners2d: Vec<(f32, f32)> = Vec::new();
    for &x in &[cover_cx - half, cover_cx + half] {
        for &y in &[-half, half] {
            for &z in &[-depth / 2.0, depth / 2.0] {
                let (px, py, _) = project([x, y, z]);
                corners2d.push((px, py));
            }
        }
    }
    // convex hull (monotone chain)
    let silhouette: Vec<(f32, f32)> = {
        let mut pts = corners2d.clone();
        pts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.partial_cmp(&b.1).unwrap()));
        pts.dedup();
        let cross = |o: (f32, f32), a: (f32, f32), b: (f32, f32)| {
            (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
        };
        let mut lower: Vec<(f32, f32)> = Vec::new();
        for &p in &pts {
            while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
                lower.pop();
            }
            lower.push(p);
        }
        let mut upper: Vec<(f32, f32)> = Vec::new();
        for &p in pts.iter().rev() {
            while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
                upper.pop();
            }
            upper.push(p);
        }
        lower.pop();
        upper.pop();
        lower.extend(upper);
        lower
    };

    // luzes pontuais fixas no espaço da câmera (o disco gira embaixo)
    let cam_pos: V3 = [0.0, 0.0, -focal];
    let key_pos: V3 = [-1.15, -1.35, -1.7];
    let strip_pos: V3 = [1.45, -0.35, -1.15];
    let fill_pos: V3 = [0.25, 1.25, -1.5];
    // luzes virtuais do ambiente pra difração (softbox tem área:
    // amostrar os cantos espalha o arco-íris igual na vida real)
    let diff_lights: [V3; 4] = [
        key_pos,
        [-0.55, -1.15, -1.9],
        [-1.5, -0.75, -1.5],
        strip_pos,
    ];
    let (sin_a, cos_a) = angle.sin_cos();
    // base da rotação e direções de luz/olho constantes (a partir
    // do centro do disco): variação por pixel é mínima e custa caro
    let basis_x = rotate([1.0, 0.0, 0.0]);
    let basis_y = rotate([0.0, 1.0, 0.0]);
    let n_flat_c = rotate([0.0, 0.0, -1.0]);
    let disc_center_cam = rotate([disc_cx, 0.0, disc_z]);
    let view_c = v_norm(v_sub(cam_pos, disc_center_cam));
    let l_key_c = v_norm(v_sub(key_pos, disc_center_cam));
    let l_strip_c = v_norm(v_sub(strip_pos, disc_center_cam));
    let l_fill_c = v_norm(v_sub(fill_pos, disc_center_cam));
    let h_key_c = v_norm(v_add(l_key_c, view_c));
    let h_strip_c = v_norm(v_add(l_strip_c, view_c));
    let diff_dirs: [V3; 4] = diff_lights.map(|lp| v_norm(v_sub(lp, disc_center_cam)));
    // caixa envolvente da silhueta (pula SDF longe da caixa)
    let sil_max_x = silhouette.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max);
    let sil_min_y = silhouette.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
    let sil_max_y = silhouette.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max);
    // LUT do espectro (380..720nm de 2 em 2) — difração sem exp por pixel
    let lambda_lut: Vec<[f32; 3]> = (0..=170)
        .map(|i| wavelength_rgb(380.0 + i as f32 * 2.0))
        .collect();
    let disc_center_px = project([disc_cx, 0.0, disc_z]);
    let disc_radius_px = unit * disc_r * 1.06;

    let mut out2 = Frame::new(s2, s2);
    let row_bytes = s2 as usize * 4;
    out2.data
        .par_chunks_mut(row_bytes)
        .enumerate()
        .for_each(|(y, row)| {
            let py = y as f32 + 0.5;
            for x in 0..s2 {
                let px = x as f32 + 0.5;
                let mut dst: [f32; 4] = if chroma_green {
                    [0.0, 255.0, 0.0, 255.0]
                } else {
                    [0.0, 0.0, 0.0, 0.0]
                };
                // fora do alcance do disco: só fundo (a caixa é
                // desenhada depois, por cima)
                let ddx = px - disc_center_px.0;
                let ddy = py - disc_center_px.1;
                if ddx * ddx + ddy * ddy < disc_radius_px * disc_radius_px {
                    // raio da câmera até o plano do disco
                    let qx = (px - center) / (unit * focal);
                    let qy = (py - center) / (unit * focal);
                    let origin_obj = unrotate(cam_pos);
                    let dir_obj = unrotate([qx, qy, 1.0]);
                    if dir_obj[2].abs() > 1e-6 {
                        let t = (disc_z - origin_obj[2]) / dir_obj[2];
                        let hit = v_add(origin_obj, v_scale(dir_obj, t));
                        let dx = (hit[0] - disc_cx) / disc_r;
                        let dy = hit[1] / disc_r;
                        let r2 = dx * dx + dy * dy;
                        if r2 < 1.03 {
                            let r = r2.sqrt();
                            let aa = 1.2 / (unit * disc_r);
                            let mut alpha = 1.0 - smoothstep(1.0 - aa, 1.0 + aa, r);
                            // furo central (com parede interna sombreada)
                            alpha *= smoothstep(0.042 - aa, 0.042 + aa, r);
                            // atrás da caixa não precisa sombrear:
                            // a caixa cobre por cima depois
                            let near_box = px < sil_max_x + 0.14 * unit
                                && py > sil_min_y - 0.14 * unit
                                && py < sil_max_y + 0.14 * unit;
                            let d_edge = if near_box {
                                polygon_signed_distance((px, py), &silhouette)
                            } else {
                                1.0e6
                            };
                            if alpha > 0.0 && d_edge > -1.0 {
                                let (rad_x, rad_y) = if r > 1e-4 {
                                    (dx / r, dy / r)
                                } else {
                                    (1.0, 0.0)
                                };
                                // material gira com o disco (horário)
                                let mx = dx * cos_a + dy * sin_a;
                                let my = -dx * sin_a + dy * cos_a;
                                // vetores no espaço da câmera
                                let n_flat = n_flat_c;
                                let radial_cam = v_add(
                                    v_scale(basis_x, rad_x),
                                    v_scale(basis_y, rad_y),
                                );
                                let tangent_cam = v_add(
                                    v_scale(basis_x, -rad_y),
                                    v_scale(basis_y, rad_x),
                                );
                                let view = view_c;
                                let l_key = l_key_c;
                                let _l_strip = l_strip_c;
                                let l_fill = l_fill_c;
                                let h_key = h_key_c;
                                let h_strip = h_strip_c;
                                let fresnel = (1.0 - v_dot(n_flat, view).abs())
                                    .clamp(0.0, 1.0)
                                    .powi(3);

                                let label_r = if kind == DiscKind::Cd { 0.52 } else { 0.34 };
                                let mut rgb: [f32; 3];
                                if kind == DiscKind::Vinyl && r < label_r {
                                    // ----- rótulo de papel fosco -----
                                    let base = if label_use_cover {
                                        sample_bilinear(
                                            cover,
                                            (mx / label_r * 0.5 + 0.5).clamp(0.0, 1.0),
                                            (my / label_r * 0.5 + 0.5).clamp(0.0, 1.0),
                                        )
                                    } else {
                                        [
                                            label_color[0] as f32,
                                            label_color[1] as f32,
                                            label_color[2] as f32,
                                        ]
                                    };
                                    let diffuse = 0.68
                                        + 0.32 * v_dot(n_flat, l_key).max(0.0)
                                        + 0.10 * v_dot(n_flat, l_fill).max(0.0);
                                    // anel impresso + textura de papel girando
                                    let ring = smoothstep(0.014, 0.0, (r - label_r * 0.88).abs())
                                        * 0.28;
                                    let paper = (hash01(
                                        (mx * 220.0) as i64,
                                        (my * 220.0) as i64,
                                        41,
                                    ) - 0.5)
                                        * 0.05;
                                    let dot_d = ((mx - 0.21).powi(2) + my.powi(2)).sqrt();
                                    let dot = smoothstep(0.04, 0.022, dot_d)
                                        * if label_use_cover { 0.0 } else { 0.55 };
                                    // sulco de saída (lead-out) brilhando na borda do rótulo
                                    let leadout = smoothstep(0.02, 0.0, (r - label_r).abs()) * 26.0;
                                    rgb = [
                                        base[0] * diffuse * (1.0 - ring + paper) + 255.0 * dot + leadout,
                                        base[1] * diffuse * (1.0 - ring + paper) + 255.0 * dot + leadout,
                                        base[2] * diffuse * (1.0 - ring + paper) + 255.0 * dot + leadout,
                                    ];
                                } else if kind == DiscKind::Vinyl {
                                    // ----- vinil: sulcos + anisotropia -----
                                    let mut groove_amp = 1.0f32;
                                    let mut separator = 0.0f32;
                                    for sep in [0.45f32, 0.58, 0.70, 0.81, 0.905] {
                                        separator = separator
                                            .max(smoothstep(0.018, 0.005, (r - sep).abs()));
                                    }
                                    groove_amp *= 1.0 - 0.88 * separator;
                                    groove_amp *= smoothstep(0.99, 0.962, r); // lead-in liso
                                    groove_amp *= smoothstep(label_r + 0.004, label_r + 0.045, r);
                                    // parede do sulco perturba a normal
                                    // (frequência filtrada pra não moirar)
                                    let groove_phase = r * 620.0;
                                    let slope = groove_phase.cos() * 0.30 * groove_amp;
                                    let n = v_norm(v_add(n_flat, v_scale(radial_cam, slope)));
                                    // ambiente refletido (arcos de luz nos sulcos)
                                    let env = studio_env(v_reflect(v_scale(view, -1.0), n));
                                    // anisotropia Kajiya-Kay ao longo do sulco
                                    let aniso = |h: V3| {
                                        let th = v_dot(tangent_cam, h);
                                        (1.0 - th * th).max(0.0).sqrt()
                                    };
                                    let sheen = aniso(h_key).powi(26) * 0.15
                                        + aniso(h_key).powi(150) * 0.72
                                        + aniso(h_strip).powi(40) * 0.10
                                        + aniso(h_strip).powi(200) * 0.45;
                                    // especular direto nas paredes do sulco
                                    let spec = v_dot(n, h_key).max(0.0).powi(90) * 0.55
                                        + v_dot(n, h_strip).max(0.0).powi(70) * 0.30;
                                    // micro-riscos girando com o material
                                    let streak = (0.5
                                        + 0.5 * ((mx * 64.0 + my * 23.0) + r * 34.0).sin())
                                    .powi(60)
                                        * 14.0
                                        * groove_amp;
                                    let base = 9.0
                                        + 10.0 * v_dot(n_flat, l_key).max(0.0)
                                        + separator * 6.0;
                                    let shine = (0.30 + 0.70 * groove_amp.max(separator * 0.8))
                                        * (sheen + spec);
                                    rgb = [
                                        base + env[0] * 0.055 + shine * 235.0 + streak + fresnel * 26.0,
                                        base + env[1] * 0.055 + shine * 240.0 + streak + fresnel * 27.0,
                                        base * 1.15 + env[2] * 0.07 + shine * 255.0 + streak + fresnel * 34.0,
                                    ];
                                } else {
                                    // ----- CD: prata + difração de verdade -----
                                    // máscaras das zonas do CD
                                    let hub = smoothstep(0.185, 0.165, r); // miolo transparente
                                    let stack_ring = smoothstep(0.012, 0.0, (r - 0.145).abs());
                                    let printed = smoothstep(0.175, 0.20, r)
                                        * smoothstep(label_r + 0.02, label_r - 0.02, r);
                                    let data_zone = smoothstep(label_r - 0.01, label_r + 0.03, r)
                                        * smoothstep(0.985, 0.955, r);
                                    let rim = smoothstep(0.955, 0.995, r);
                                    // sulcos finíssimos: só modulam o reflexo
                                    let groove_phase = r * 900.0;
                                    let slope = groove_phase.cos() * 0.16 * data_zone;
                                    let n = v_norm(v_add(n_flat, v_scale(radial_cam, slope)));
                                    let env = studio_env(v_reflect(v_scale(view, -1.0), n));
                                    // prata metálica: ambiente + difuso leve
                                    let silver = 46.0
                                        + 34.0 * v_dot(n_flat, l_key).max(0.0)
                                        + 16.0 * v_dot(n_flat, l_fill).max(0.0);
                                    let mut col = [
                                        silver + env[0] * 0.44,
                                        silver + env[1] * 0.45,
                                        silver + 4.0 + env[2] * 0.50,
                                    ];
                                    // arte impressa no CD (metalizada)
                                    if printed > 0.0 {
                                        let art = if label_use_cover {
                                            sample_bilinear(
                                                cover,
                                                (mx / label_r * 0.5 + 0.5).clamp(0.0, 1.0),
                                                (my / label_r * 0.5 + 0.5).clamp(0.0, 1.0),
                                            )
                                        } else {
                                            [
                                                label_color[0] as f32,
                                                label_color[1] as f32,
                                                label_color[2] as f32,
                                            ]
                                        };
                                        let ink = 0.82 * printed;
                                        for c in 0..3 {
                                            col[c] = mix(col[c], art[c] * 0.92 + env[c] * 0.22, ink);
                                        }
                                    }
                                    // difração: rede radial de passo 1,6 µm.
                                    // λ = passo * |componente radial de (L+V)| / ordem
                                    let mut diff = [0.0f32; 3];
                                    let mut diff_w = 0.0f32;
                                    if data_zone + printed > 0.01 {
                                    for l in diff_dirs {
                                        let q = v_dot(radial_cam, v_add(l, view)).abs();
                                        for (order, weight) in [(2.0f32, 1.0f32), (3.0, 0.55), (4.0, 0.3)] {
                                            let lambda = 1600.0 * q / order;
                                            if (390.0..=690.0).contains(&lambda) {
                                                let env_l = smoothstep(390.0, 440.0, lambda)
                                                    * smoothstep(690.0, 630.0, lambda);
                                                let w = weight * env_l;
                                                let spec_rgb = lambda_lut[(((lambda - 380.0) / 2.0) as usize).min(170)];
                                                for c in 0..3 {
                                                    diff[c] += spec_rgb[c] * w;
                                                }
                                                diff_w += w;
                                            }
                                        }
                                    }
                                    }
                                    if diff_w > 0.0 {
                                        // normaliza e aplica com força conforme
                                        // a zona (dados difrata forte, impresso fraco)
                                        let strength = (diff_w * 0.85).clamp(0.0, 1.0)
                                            * (data_zone * 0.88 + printed * 0.30)
                                            * (0.45 + 0.55 * fresnel.max(0.35));
                                        for c in 0..3 {
                                            let target = diff[c] / diff_w * 248.0;
                                            col[c] = mix(col[c], target, strength * 0.82)
                                                + diff[c] * 26.0 * data_zone;
                                        }
                                    }
                                    // especular anisotrópico (faixas radiais de luz)
                                    let aniso = |h: V3| {
                                        let th = v_dot(tangent_cam, h);
                                        (1.0 - th * th).max(0.0).sqrt()
                                    };
                                    let sheen = aniso(h_key).powi(30) * 0.30
                                        + aniso(h_key).powi(180) * 0.90
                                        + aniso(h_strip).powi(46) * 0.22
                                        + aniso(h_strip).powi(220) * 0.55;
                                    let spec = v_dot(n, h_key).max(0.0).powi(110) * 0.7
                                        + v_dot(n, h_strip).max(0.0).powi(90) * 0.4;
                                    // miolo transparente: plástico claro com
                                    // anel de empilhamento e parede do furo
                                    let hub_col = 150.0
                                        + 60.0 * v_dot(n_flat, l_key).max(0.0)
                                        + stack_ring * 70.0
                                        + smoothstep(0.02, 0.0, (r - 0.052).abs()) * -55.0;
                                    for c in 0..3 {
                                        col[c] = mix(col[c], hub_col, hub * 0.92);
                                        col[c] += (sheen + spec) * 225.0
                                            * (data_zone + printed * 0.5 + hub * 0.6);
                                        // borda de policarbonato: chanfro claro
                                        // do lado da luz, escuro do outro
                                        let bevel = rim
                                            * (0.5 + 0.5 * v_dot(radial_cam, l_key))
                                            * 90.0;
                                        col[c] = mix(col[c], 196.0 + bevel, rim * 0.55);
                                        col[c] += fresnel * 30.0;
                                    }
                                    rgb = col;
                                }

                                // ----- sombra da caixa caindo no disco -----
                                // luz em cima-esquerda: sombra deslocada
                                // pra baixo-direita, penumbra suave +
                                // oclusão de contato junto da borda
                                let shadow_off = (0.020 * unit, 0.030 * unit);
                                let penumbra = 0.055 * unit;
                                let shadow = if d_edge < penumbra * 2.2 {
                                    let d_shadow = polygon_signed_distance(
                                        (px - shadow_off.0, py - shadow_off.1),
                                        &silhouette,
                                    );
                                    (1.0 - smoothstep(-penumbra, penumbra * 1.6, d_shadow))
                                        * 0.38
                                } else {
                                    0.0
                                };
                                let ao = (-d_edge.max(0.0) / (0.018 * unit)).exp() * 0.18;
                                let dark = (1.0 - shadow) * (1.0 - ao);
                                for c in 0..3 {
                                    rgb[c] *= dark;
                                    if rgb[c] > 205.0 {
                                        rgb[c] = 205.0
                                            + 50.0 * (1.0 - (-(rgb[c] - 205.0) / 50.0).exp());
                                    }
                                }

                                // compõe sobre o fundo
                                let a = alpha.clamp(0.0, 1.0);
                                let da = dst[3] / 255.0;
                                let oa = a + da * (1.0 - a);
                                if oa > 0.0 {
                                    for c in 0..3 {
                                        dst[c] = (rgb[c] * a + dst[c] * da * (1.0 - a)) / oa;
                                    }
                                }
                                dst[3] = oa * 255.0;
                            }
                        }
                    }
                }
                let i = x as usize * 4;
                row[i] = clamp255(dst[0]);
                row[i + 1] = clamp255(dst[1]);
                row[i + 2] = clamp255(dst[2]);
                row[i + 3] = clamp255(dst[3]);
            }
        });

    // ---------- caixa jewel case 3D por cima do disco ----------
    // faces: 0 frente, 1 lombada (esquerda), 2 direita,
    // 3 topo, 4 base. Só as viradas pra câmera.
    struct Face {
        corners: [V3; 4], // (0,0) (1,0) (1,1) (0,1)
        kind: u8,
    }
    let (x0, x1) = (cover_cx - half, cover_cx + half);
    let (y0, y1) = (-half, half);
    let (zf, zb) = (-depth / 2.0, depth / 2.0);
    let faces = [
        Face { corners: [[x0, y0, zf], [x1, y0, zf], [x1, y1, zf], [x0, y1, zf]], kind: 0 },
        Face { corners: [[x0, y0, zb], [x0, y0, zf], [x0, y1, zf], [x0, y1, zb]], kind: 1 },
        Face { corners: [[x1, y0, zf], [x1, y0, zb], [x1, y1, zb], [x1, y1, zf]], kind: 2 },
        Face { corners: [[x0, y0, zb], [x1, y0, zb], [x1, y0, zf], [x0, y0, zf]], kind: 3 },
        Face { corners: [[x0, y1, zf], [x1, y1, zf], [x1, y1, zb], [x0, y1, zb]], kind: 4 },
    ];
    // normal de cada face no espaço da câmera (pra luz do plástico)
    let face_normal = |kind: u8| -> V3 {
        let n = match kind {
            0 => [0.0, 0.0, -1.0],
            1 => [-1.0, 0.0, 0.0],
            2 => [1.0, 0.0, 0.0],
            3 => [0.0, -1.0, 0.0],
            _ => [0.0, 1.0, 0.0],
        };
        rotate(n)
    };
    let mut draw_order: Vec<&Face> = faces
        .iter()
        .filter(|f| f.kind == 0 || face_normal(f.kind)[2] < 0.02)
        .collect();
    // trás pra frente (frente por último)
    draw_order.sort_by(|a, b| {
        let za: f32 = a.corners.iter().map(|c| rotate(*c)[2]).sum();
        let zb2: f32 = b.corners.iter().map(|c| rotate(*c)[2]).sum();
        zb2.partial_cmp(&za).unwrap()
    });

    // prepara faces (projeção, normal, ambiente constante por face)
    struct Prepared {
        kind: u8,
        corners: [V3; 4],
        pts: Vec<(f32, f32, f32)>,
        n_cam: V3,
        env: [f32; 3],
        diffuse: f32,
        spec: f32,
        min_x: i32,
        max_x: i32,
        min_y: i32,
        max_y: i32,
    }
    let prepared: Vec<Prepared> = draw_order
        .iter()
        .map(|face| {
            let pts: Vec<(f32, f32, f32)> = face.corners.iter().map(|c| project(*c)).collect();
            let n_cam = face_normal(face.kind);
            let center_obj = [
                face.corners.iter().map(|c| c[0]).sum::<f32>() / 4.0,
                face.corners.iter().map(|c| c[1]).sum::<f32>() / 4.0,
                face.corners.iter().map(|c| c[2]).sum::<f32>() / 4.0,
            ];
            let p_cam = rotate(center_obj);
            let view = v_norm(v_sub(cam_pos, p_cam));
            let env = studio_env(v_reflect(v_scale(view, -1.0), n_cam));
            let l_key = v_norm(v_sub(key_pos, p_cam));
            let h_key = v_norm(v_add(l_key, view));
            let diffuse = v_dot(n_cam, l_key).max(0.0);
            let spec = v_dot(n_cam, h_key).max(0.0).powi(70);
            Prepared {
                kind: face.kind,
                corners: face.corners,
                min_x: pts.iter().map(|p| p.0).fold(f32::INFINITY, f32::min).floor().max(0.0) as i32,
                max_x: pts.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max).ceil().min(s2 as f32 - 1.0) as i32,
                min_y: pts.iter().map(|p| p.1).fold(f32::INFINITY, f32::min).floor().max(0.0) as i32,
                max_y: pts.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max).ceil().min(s2 as f32 - 1.0) as i32,
                pts,
                n_cam,
                env,
                diffuse,
                spec,
            }
        })
        .collect();

    // rasteriza a caixa em paralelo por linha (trás pra frente)
    out2.data
        .par_chunks_mut(row_bytes)
        .enumerate()
        .for_each(|(yy_usize, row)| {
            let yy = yy_usize as i32;
            let py = yy as f32 + 0.5;
            for face in &prepared {
                if yy < face.min_y || yy > face.max_y {
                    continue;
                }
                let pts = &face.pts;
                let env = face.env;
                let uvs = [(0.0f32, 0.0f32), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
                for tri in [[0usize, 1, 2], [0, 2, 3]] {
                    let (ax, ay, az) = pts[tri[0]];
                    let (bx, by, bz) = pts[tri[1]];
                    let (cx2, cy2, cz) = pts[tri[2]];
                    let area = (bx - ax) * (cy2 - ay) - (by - ay) * (cx2 - ax);
                    if area.abs() < 0.001 {
                        continue;
                    }
                    for xx in face.min_x..=face.max_x {
                        let px = xx as f32 + 0.5;
                        let w0 = ((bx - px) * (cy2 - py) - (by - py) * (cx2 - px)) / area;
                        let w1 = ((cx2 - px) * (ay - py) - (cy2 - py) * (ax - px)) / area;
                        let w2 = 1.0 - w0 - w1;
                        if w0 < -0.001 || w1 < -0.001 || w2 < -0.001 {
                            continue;
                        }
                        let iw = w0 / (focal + az) + w1 / (focal + bz) + w2 / (focal + cz);
                        if iw <= 0.0 {
                            continue;
                        }
                        let u = ((w0 * uvs[tri[0]].0 / (focal + az)
                            + w1 * uvs[tri[1]].0 / (focal + bz)
                            + w2 * uvs[tri[2]].0 / (focal + cz))
                            / iw)
                            .clamp(0.0, 1.0);
                        let v = ((w0 * uvs[tri[0]].1 / (focal + az)
                            + w1 * uvs[tri[1]].1 / (focal + bz)
                            + w2 * uvs[tri[2]].1 / (focal + cz))
                            / iw)
                            .clamp(0.0, 1.0);
                        // luz do plástico constante por face
                        // (difuso/especular/ambiente do centro)
                        let diffuse = face.diffuse;
                        let spec = face.spec;

                        let mut rgb: [f32; 3] = match face.kind {
                            0 => {
                                // frente: lombada preta à esquerda, moldura
                                // de plástico, arte recuada dentro
                                if u < 0.052 {
                                    // lombada/dobradiça preta com filetes
                                    let ridge = smoothstep(0.006, 0.0, (u - 0.012).abs()) * 46.0
                                        + smoothstep(0.006, 0.0, (u - 0.044).abs()) * 34.0;
                                    // presilhas da dobradiça (topo/base)
                                    let hinge = if (0.06..0.16).contains(&v) || (0.84..0.94).contains(&v) {
                                        16.0
                                    } else {
                                        0.0
                                    };
                                    let base = 13.0 + diffuse * 16.0 + ridge + hinge;
                                    [base, base, base + 3.0]
                                } else if u < 0.078 || u > 0.972 || v < 0.028 || v > 0.972 {
                                    // moldura de plástico transparente
                                    let edge = u.min(1.0 - u).min(v).min(1.0 - v);
                                    let bevel = smoothstep(0.012, 0.0, (edge - 0.006).abs()) * 52.0
                                        - smoothstep(0.010, 0.0, (edge - 0.026).abs()) * 30.0;
                                    let base = 148.0 + diffuse * 48.0 + bevel;
                                    [
                                        base + env[0] * 0.16 + spec * 120.0,
                                        base + env[1] * 0.16 + spec * 122.0,
                                        base + 6.0 + env[2] * 0.18 + spec * 128.0,
                                    ]
                                } else {
                                    // arte dentro da caixa, com sombra do
                                    // rebaixo e brilho do plástico por cima
                                    let tu = (u - 0.078) / 0.894;
                                    let tv = (v - 0.028) / 0.944;
                                    let art = sample_bilinear(
                                        cover,
                                        tu.clamp(0.0, 1.0),
                                        tv.clamp(0.0, 1.0),
                                    );
                                    let inset = tu.min(1.0 - tu).min(tv).min(1.0 - tv);
                                    let recess = 0.80 + 0.20 * smoothstep(0.0, 0.035, inset);
                                    // faixa do softbox refletida no plástico
                                    let band = (-((u * 0.72 + v * 0.48 - 0.52) * 2.9).powi(2)).exp();
                                    let gloss = band * 30.0 + spec * 90.0;
                                    let shade = (0.90 + diffuse * 0.16) * recess;
                                    [
                                        art[0] * shade + gloss + env[0] * 0.045,
                                        art[1] * shade + gloss + env[1] * 0.045,
                                        art[2] * shade + gloss + env[2] * 0.055,
                                    ]
                                }
                            }
                            1 => {
                                // lateral da lombada: plástico escuro com nervuras
                                let ridge = (0.5 + 0.5 * (u * 46.0).sin()) * 12.0;
                                let base = 22.0 + diffuse * 30.0 + ridge + spec * 70.0;
                                [base, base, base + 4.0]
                            }
                            2 => {
                                // lateral direita: borda transparente da tampa
                                let base = 120.0 + diffuse * 70.0 + spec * 130.0;
                                [
                                    base + env[0] * 0.20,
                                    base + env[1] * 0.20,
                                    base + 8.0 + env[2] * 0.22,
                                ]
                            }
                            3 => {
                                // topo: plástico claro pegando a luz
                                let base = 150.0 + diffuse * 66.0 + spec * 150.0;
                                [
                                    base + env[0] * 0.18,
                                    base + env[1] * 0.18,
                                    base + 6.0 + env[2] * 0.20,
                                ]
                            }
                            _ => {
                                // base: plástico sombreado
                                let base = 74.0 + diffuse * 40.0 + spec * 60.0;
                                [base, base, base + 5.0]
                            }
                        };
                        for c in 0..3 {
                            rgb[c] = rgb[c].clamp(0.0, 255.0);
                        }
                        let i = xx as usize * 4;
                        row[i] = clamp255(rgb[0]);
                        row[i + 1] = clamp255(rgb[1]);
                        row[i + 2] = clamp255(rgb[2]);
                        row[i + 3] = 255;
                    }
                }
            }
        });

    // ---------- reduz do supersample (premultiplicado) ----------
    let mut out = Frame::new(size, size);
    out.data
        .par_chunks_mut(size as usize * 4)
        .enumerate()
        .for_each(|(y, row)| {
            let fy = ((y as f32 + 0.5) * ss_ratio - 0.5).clamp(0.0, s2 as f32 - 1.0);
            let y0 = fy.floor() as u32;
            let y1 = (y0 + 1).min(s2 - 1);
            let ty = fy - y0 as f32;
            for x in 0..size {
                let fx = ((x as f32 + 0.5) * ss_ratio - 0.5).clamp(0.0, s2 as f32 - 1.0);
                let x0 = fx.floor() as u32;
                let x1 = (x0 + 1).min(s2 - 1);
                let tx = fx - x0 as f32;
                let mut acc = [0.0f32; 4];
                for (yy, wy) in [(y0, 1.0 - ty), (y1, ty)] {
                    for (xx, wx) in [(x0, 1.0 - tx), (x1, tx)] {
                        let w = wx * wy;
                        if w <= 0.0 {
                            continue;
                        }
                        let i = ((yy * s2 + xx) * 4) as usize;
                        let a = out2.data[i + 3] as f32 / 255.0;
                        acc[0] += out2.data[i] as f32 * a * w;
                        acc[1] += out2.data[i + 1] as f32 * a * w;
                        acc[2] += out2.data[i + 2] as f32 * a * w;
                        acc[3] += a * w;
                    }
                }
                let i = (x * 4) as usize;
                if acc[3] > 0.001 {
                    row[i] = clamp255(acc[0] / acc[3]);
                    row[i + 1] = clamp255(acc[1] / acc[3]);
                    row[i + 2] = clamp255(acc[2] / acc[3]);
                }
                row[i + 3] = clamp255(acc[3] * 255.0);
            }
        });
    out
}

pub fn apply_transform(frame: &mut Frame, scale: f32, ox: f32, oy: f32) {
    let scale = scale.clamp(0.05, 8.0);
    if (scale - 1.0).abs() < 0.001 && ox.abs() < 0.001 && oy.abs() < 0.001 {
        return;
    }
    let src = frame.clone();
    let (w, h) = (frame.w as f32, frame.h as f32);
    let cx = w / 2.0 + ox * w;
    let cy = h / 2.0 + oy * h;
    let sample = |sx: f32, sy: f32| -> [u8; 4] {
        if sx < -0.5 || sy < -0.5 || sx > w - 0.5 || sy > h - 0.5 {
            return [0, 0, 0, 0];
        }
        let x0 = sx.floor();
        let y0 = sy.floor();
        let fx = sx - x0;
        let fy = sy - y0;
        let (x0, y0) = (x0 as i32, y0 as i32);
        let c00 = src.px(x0, y0);
        let c10 = src.px(x0 + 1, y0);
        let c01 = src.px(x0, y0 + 1);
        let c11 = src.px(x0 + 1, y0 + 1);
        let mut out = [0u8; 4];
        for i in 0..4 {
            let top = mix(c00[i] as f32, c10[i] as f32, fx);
            let bot = mix(c01[i] as f32, c11[i] as f32, fx);
            out[i] = clamp255(mix(top, bot, fy));
        }
        out
    };
    let width = frame.w as usize;
    frame
        .data
        .par_chunks_mut(width * 4)
        .enumerate()
        .for_each(|(y, row)| {
            let sy = (y as f32 + 0.5 - cy) / scale + h / 2.0 - 0.5;
            for x in 0..width {
                let sx = (x as f32 + 0.5 - cx) / scale + w / 2.0 - 0.5;
                let px = sample(sx, sy);
                row[x * 4..x * 4 + 4].copy_from_slice(&px);
            }
        });
}

/// Processa um frame de clipe: transformação, ajustes, efeitos,
/// transição, fade e legenda.

/// Preenche o frame com uma cor sólida (fundo dos geradores).
fn fill_solid(frame: &mut Frame, rgb: [u8; 3]) {
    for px in frame.data.chunks_exact_mut(4) {
        px[0] = rgb[0];
        px[1] = rgb[1];
        px[2] = rgb[2];
        px[3] = 255;
    }
}

/// Borra o frame (box blur 2 passadas) — o "borradinho" do Brat.
fn blur_frame(frame: &mut Frame, radius: i32) {
    let (w, h) = (frame.w as i32, frame.h as i32);
    if radius < 1 || w < 2 || h < 2 {
        return;
    }
    for horizontal in [true, false] {
        let src = frame.data.clone();
        frame
            .data
            .par_chunks_mut((frame.w * 4) as usize)
            .enumerate()
            .for_each(|(y, row)| {
                for x in 0..w {
                    let mut acc = [0f32; 3];
                    let mut n = 0f32;
                    for d in -radius..=radius {
                        let (sx, sy) = if horizontal {
                            ((x + d).clamp(0, w - 1), y as i32)
                        } else {
                            (x, (y as i32 + d).clamp(0, h - 1))
                        };
                        let i = ((sy * w + sx) * 4) as usize;
                        acc[0] += src[i] as f32;
                        acc[1] += src[i + 1] as f32;
                        acc[2] += src[i + 2] as f32;
                        n += 1.0;
                    }
                    let i = (x * 4) as usize;
                    row[i] = clamp255(acc[0] / n);
                    row[i + 1] = clamp255(acc[1] / n);
                    row[i + 2] = clamp255(acc[2] / n);
                }
            });
    }
}

/// Fonte estilo Arial Narrow pro Brat: procura uma "narrow"
/// instalada, depois Arial/Helvetica/DejaVu Sans.
fn brat_font_path() -> Option<String> {
    let fonts = font::system_fonts();
    for needle in ["narrow", "arial", "helvetica", "liberationsans", "dejavusans"] {
        if let Some(f) = fonts.iter().find(|f| {
            f.name.to_lowercase().replace(' ', "").contains(needle)
        }) {
            return Some(f.path.to_string_lossy().into_owned());
        }
    }
    None
}

/// Brat: texto CENTRALIZADO com quebra de linha. Conforme as
/// palavras entram, a fonte diminui um pouco (gradual, até
/// ~62% do tamanho) pra continuar cabendo numa linha; quando
/// nem assim cabe, quebra pra linha de baixo (wrap) em vez de
/// ficar minúsculo. Devolve (texto com \n, tamanho ajustado).
/// O bloco continua centralizado: quem desenha centraliza cada
/// linha e a altura total entra no cálculo do y.
fn brat_wrap(text: &str, frame_w: u32, size: f32) -> (String, f32) {
    let max_w = frame_w as f32 * 0.86;
    // largura estimada por caractere na fonte narrow do Brat
    let char_w = |sz: f32| sz * 0.5;
    let width = |t: &str, sz: f32| t.chars().count() as f32 * char_w(sz);
    // redução gradual: maior tamanho (de 100% até 62%) em que
    // a frase ainda cabe numa linha só
    let mut factor = 1.0f32;
    while factor > 0.62 && width(text, size * factor) > max_w {
        factor -= 0.02;
    }
    if width(text, size * factor) <= max_w {
        return (text.to_string(), size * factor);
    }
    // não cabe nem reduzido: quebra em linhas nesse tamanho
    // legível, palavra a palavra
    let sz = size * factor.max(0.62);
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let candidate = if line.is_empty() {
            word.to_string()
        } else {
            format!("{line} {word}")
        };
        if width(&candidate, sz) <= max_w || line.is_empty() {
            line = candidate;
        } else {
            lines.push(std::mem::take(&mut line));
            line = word.to_string();
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    // palavra única gigante: reduz mais um pouco pra caber
    let longest = lines.iter().map(|l| width(l, sz)).fold(0.0f32, f32::max);
    let sz = if longest > max_w {
        (sz * max_w / longest).max(size * 0.4)
    } else {
        sz
    };
    (lines.join("\n"), sz)
}

/// Compõe o fundo do Chroma Key atrás do recorte: onde o
/// chroma deixou transparente (alpha baixo) entra a mídia de
/// fundo (frame já decodificado no tamanho do canvas) ou a cor
/// sólida; onde a pessoa ficou, ela manda. Transparente não
/// mexe — a camada de baixo aparece na composição de trilhas.
/// Sem frame de mídia (arquivo sumiu), fica transparente.
pub fn composite_chroma_background(frame: &mut Frame, clip: &Clip, bg: Option<&Frame>) {
    if !clip.has_effect(EffectKind::ChromaKey) {
        return;
    }
    match clip.chroma_bg_mode {
        ChromaBgMode::Transparent => {}
        ChromaBgMode::Color => {
            let c = clip.chroma_bg_color;
            for px in frame.data.chunks_exact_mut(4) {
                let a = px[3] as f32 / 255.0;
                if a < 0.999 {
                    for i in 0..3 {
                        px[i] = clamp255(px[i] as f32 * a + c[i] as f32 * (1.0 - a));
                    }
                    px[3] = 255;
                }
            }
        }
        ChromaBgMode::Media => {
            let Some(bg) = bg else { return };
            if bg.w == 0 || bg.h == 0 {
                return;
            }
            let (w, h) = (frame.w, frame.h);
            frame
                .data
                .par_chunks_mut((w * 4) as usize)
                .enumerate()
                .for_each(|(y, row)| {
                    // fundo em outro tamanho: amostra proporcional
                    let by = ((y as u32 * bg.h) / h.max(1)).min(bg.h - 1);
                    for x in 0..w {
                        let i = (x * 4) as usize;
                        let a = row[i + 3] as f32 / 255.0;
                        if a < 0.999 {
                            let bx = ((x * bg.w) / w.max(1)).min(bg.w - 1);
                            let bi = ((by * bg.w + bx) * 4) as usize;
                            for c in 0..3 {
                                row[i + c] = clamp255(
                                    row[i + c] as f32 * a
                                        + bg.data[bi + c] as f32 * (1.0 - a),
                                );
                            }
                            row[i + 3] = 255;
                        }
                    }
                });
        }
    }
}

pub fn process_clip_frame(
    frame: &mut Frame,
    clip: &Clip,
    local_t: f64,
    timeline_t: f64,
    state: &mut FxState,
) {
    process_clip_frame_bg(frame, clip, local_t, timeline_t, state, None)
}

/// Igual ao process_clip_frame, com o frame da mídia de fundo
/// do Chroma Key (prévia e exportação decodificam o fundo em
/// stream e passam aqui; cor sólida não precisa de frame).
pub fn process_clip_frame_bg(
    frame: &mut Frame,
    clip: &Clip,
    local_t: f64,
    timeline_t: f64,
    state: &mut FxState,
    chroma_bg: Option<&Frame>,
) {
    // visualizer desenhado em Rust substitui o frame do FFmpeg
    // (prévia e exportação passam por aqui)
    if clip.kind == crate::model::MediaKind::Audio && clip.audio_visual.is_custom() {
        // com loop, o offset dá wrap dentro do trecho que repete
        let src_offset = clip.source_time_at(local_t) - clip.in_sec;
        let (amp, bands) = crate::media::visualizer_levels(
            &clip.path,
            clip.in_sec,
            clip.loop_segment_len().unwrap_or(clip.out_sec - clip.in_sec),
            src_offset,
        );
        draw_visualizer(frame, clip.audio_visual, src_offset, amp, &bands);
    }
    // clipe de texto gerado: o frame que vem do decoder é só um
    // placeholder preto — o fundo é transparente (só o texto
    // sobre o vídeo de baixo) ou escuro opaco, conforme o toggle
    // do painel TEXTO. Brat preenche o verde no desenho do texto.
    let is_text = clip.kind == MediaKind::Text;
    if is_text {
        frame.data.fill(0);
        if !clip.text_transparent_bg && clip.text_preset != TextPreset::Brat {
            fill_solid(frame, [18, 18, 24]);
        }
    }
    // recorte livre (crop) antes de tudo
    if !is_text && clip.crop.iter().any(|v| *v > 0.001) {
        apply_crop(frame, clip.crop);
    }
    // keyframes animam escala/posição/opacidade
    let (mut scale, mut tx, mut ty, mut kf_opacity) = (
        clip.transform_scale,
        clip.transform_x,
        clip.transform_y,
        clip.opacity,
    );
    if !clip.keyframes.is_empty() {
        let mut kfs = clip.keyframes.clone();
        kfs.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap());
        let (a, b) = if local_t <= kfs[0].t {
            (kfs[0], kfs[0])
        } else if local_t >= kfs[kfs.len() - 1].t {
            (kfs[kfs.len() - 1], kfs[kfs.len() - 1])
        } else {
            let mut pair = (kfs[0], kfs[0]);
            for w in kfs.windows(2) {
                if local_t >= w[0].t && local_t <= w[1].t {
                    pair = (w[0], w[1]);
                    break;
                }
            }
            pair
        };
        let span = (b.t - a.t).max(0.0001);
        let k = ((local_t - a.t) / span).clamp(0.0, 1.0) as f32;
        scale = mix(a.scale, b.scale, k);
        tx = mix(a.x, b.x, k);
        ty = mix(a.y, b.y, k);
        kf_opacity = mix(a.opacity, b.opacity, k);
    }
    if !is_text && ((scale - 1.0).abs() > 0.001 || tx.abs() > 0.001 || ty.abs() > 0.001) {
        apply_transform(frame, scale, tx, ty);
    }
    if !is_text && clip.adjustments_active() {
        adjust(frame, clip);
    }
    if !is_text {
        apply_effects(frame, &clip.effects, timeline_t, state);
        // fundo do chroma atrás do recorte (antes de transição,
        // fade, máscara e texto, que valem pra composição toda)
        composite_chroma_background(frame, clip, chroma_bg);
    }

    // transição de entrada (início do clipe, duração ajustável;
    // no primeiro da V1 revela a partir do preto)
    let entry_dur = clip.transition_dur.clamp(0.05, 3.0);
    if !is_text && clip.transition != Transition::None && local_t < entry_dur {
        let k = (1.0 - local_t / entry_dur) as f32; // 1 -> 0
        match clip.transition {
            Transition::Fade => fade_to_black(frame, 1.0 - k),
            Transition::Flash => {
                let f = k;
                color(frame, |_x, _y, rgb| rgb.map(|v| v + (255.0 - v) * f));
            }
            Transition::Zoom => {
                let mut st = FxState::default();
                apply_one(frame, EffectKind::ZoomPulse, k, 0.25, &mut st);
            }
            Transition::Glitch => {
                let mut st = FxState::default();
                apply_one(frame, EffectKind::Glitch, k, timeline_t, &mut st);
                apply_one(frame, EffectKind::RgbSplit, k * 0.8, timeline_t, &mut st);
            }
            Transition::Slide => {
                let w = frame.w as f32;
                let off = k * w;
                remap(frame, |x, y| (x + off, y));
            }
            Transition::Wipe => {
                let edge = (1.0 - k) * frame.w as f32;
                let width = frame.w as usize;
                frame.data.par_chunks_mut(width * 4).for_each(|row| {
                    for x in 0..width {
                        if (x as f32) > edge {
                            let i = x * 4;
                            row[i] = 0;
                            row[i + 1] = 0;
                            row[i + 2] = 0;
                        }
                    }
                });
            }
            Transition::None => {}
            // transições Movie Maker também servem de entrada:
            // revelam o clipe a partir do preto
            kind => {
                let black = Frame::new(frame.w, frame.h);
                compose_join_transition(frame, &black, kind, 1.0 - k);
            }
        }
    }

    let dur = clip.duration();
    let mut f = 1.0f64;
    if clip.fade_in > 0.01 && local_t < clip.fade_in {
        f = f.min(local_t / clip.fade_in);
    }
    if clip.fade_out > 0.01 && local_t > dur - clip.fade_out {
        f = f.min(((dur - local_t) / clip.fade_out).max(0.0));
    }
    if !is_text && f < 0.999 {
        fade_to_black(frame, f as f32);
    }

    // opacidade (keyframe manda) sobre o fundo preto; a mesclagem
    // de verdade acontece na composição de trilhas (blend_frames).
    // No clipe de texto, fade/opacidade viram alpha de verdade
    // depois do desenho (mais abaixo).
    let op = kf_opacity.clamp(0.0, 1.0);
    if !is_text && clip.track == 0 && op < 0.999 {
        fade_to_black(frame, op);
    }

    if !is_text && clip.mask_shape != 0 {
        apply_mask(frame, clip.mask_shape, clip.mask_size, clip.mask_feather);
    }

    if !clip.text.trim().is_empty() {
        let mut size = clip.text_size * (frame.h as f32 / 720.0).max(0.35);
        let mut text = clip.text.clone();
        let mut x_off = 0.0f32;
        let mut y_off = 0.0f32;
        let mut color = clip.text_color;
        let mut bg = clip.text_bg;
        let mut font_path = clip.text_font.clone();
        let progress = if dur > 0.01 {
            (local_t / dur).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        // geradores de texto estilo Movie Maker + Brat
        let mut text_alpha = 1.0f32;
        let mut layered = false;
        let mut exploding = false;
        let ease_out = |k: f32| 1.0 - (1.0 - k.clamp(0.0, 1.0)).powi(3);
        match clip.text_preset {
            TextPreset::None => {}
            TextPreset::Typewriter => {
                let n = (local_t * 12.0) as usize;
                text = text.chars().take(n).collect::<String>()
                    + if (local_t * 2.0) as i64 % 2 == 0 { "_" } else { " " };
            }
            TextPreset::Flashing => {
                if (local_t * 2.5) as i64 % 2 == 1 {
                    text_alpha = 0.0;
                }
            }
            TextPreset::ExplodingOutline => {
                exploding = true;
            }
            TextPreset::FlyInTopLeft => {
                let e = ease_out((local_t / 0.8) as f32);
                x_off = (1.0 - e) * -(frame.w as f32) * 0.6;
                y_off = (1.0 - e) * -(frame.h as f32) * 0.45;
            }
            TextPreset::FlyInFades => {
                let e = ease_out((local_t / 0.8) as f32);
                x_off = (1.0 - e) * frame.w as f32 * 0.6;
                // voa pra dentro e desaparece suave no fim
                text_alpha = if progress > 0.75 {
                    1.0 - (progress - 0.75) / 0.25
                } else {
                    e
                };
            }
            TextPreset::FlyOut => {
                let k = ((progress - 0.45) / 0.55).clamp(0.0, 1.0);
                let e = k * k;
                x_off = e * frame.w as f32 * 0.85;
                y_off = e * -(frame.h as f32) * 0.3;
            }
            TextPreset::FlyInFlyOut => {
                if progress < 0.35 {
                    let e = ease_out(progress / 0.35);
                    x_off = (1.0 - e) * -(frame.w as f32) * 0.75;
                } else if progress > 0.65 {
                    let k = (progress - 0.65) / 0.35;
                    x_off = k * k * frame.w as f32 * 0.85;
                }
            }
            TextPreset::TickerTape | TextPreset::NewsBanner => {
                // tarja vermelha embaixo; Ticker corre, Banner
                // sobe, fica e desce sumindo
                let band_h = (size * 1.7) as i32;
                let slide = if clip.text_preset == TextPreset::NewsBanner {
                    let up = ease_out((local_t / 0.5) as f32);
                    let down = if progress > 0.8 {
                        (progress - 0.8) / 0.2
                    } else {
                        0.0
                    };
                    (1.0 - up + down) * band_h as f32
                } else {
                    0.0
                };
                let y0 = frame.h as i32 - band_h + slide as i32;
                for yy in y0.max(0)..frame.h as i32 {
                    for xx in 0..frame.w as i32 {
                        let i = ((yy * frame.w as i32 + xx) * 4) as usize;
                        frame.data[i] = 180;
                        frame.data[i + 1] = 16;
                        frame.data[i + 2] = 32;
                        frame.data[i + 3] = 255;
                    }
                }
                if clip.text_preset == TextPreset::TickerTape {
                    let text_w = text.chars().count() as f32 * size * 0.62;
                    x_off = frame.w as f32 * 0.55
                        - progress * (frame.w as f32 + text_w);
                }
                y_off = frame.h as f32 * 0.045 + slide;
                color = [255, 255, 255];
                bg = false;
            }
            TextPreset::ScrollPerspective => {
                // sobe encolhendo, igual abertura em perspectiva
                y_off = frame.h as f32 * (0.55 - 1.1 * progress);
                size *= 1.15 - 0.75 * progress;
            }
            TextPreset::MovingTitlesLayered => {
                layered = true;
                x_off = (progress - 0.5) * frame.w as f32 * 0.25;
            }
            TextPreset::FadeInOut => {
                text_alpha = (progress / 0.25).min(1.0)
                    * ((1.0 - progress) / 0.25).min(1.0);
            }
            TextPreset::Scroll => {
                y_off = frame.h as f32 * (0.62 - 1.35 * progress);
            }
            TextPreset::Brat => {
                fill_solid(frame, [138, 206, 0]);
                // trend Brat: as palavras surgem uma a uma ao
                // longo do clipe, acumulando na tela
                let words: Vec<&str> = text.split_whitespace().collect();
                text = if words.is_empty() {
                    text.to_lowercase()
                } else {
                    // ritmo pela curva de automação (vazia = reto)
                    let n = crate::model::brat_words_shown(
                        &clip.brat_curve, progress, words.len(),
                    );
                    match clip.brat_mode {
                        // acumula uma a uma, recentrando
                        crate::model::BratMode::WordByWord => {
                            words[..n].join(" ").to_lowercase()
                        }
                        // cada palavra sozinha na tela; quando a
                        // última entra, todas se juntam na frase
                        crate::model::BratMode::Joining => {
                            if n >= words.len() {
                                words.join(" ").to_lowercase()
                            } else {
                                words[n - 1].to_lowercase()
                            }
                        }
                    }
                };
                // centralizado sempre: fonte diminui um pouco
                // conforme as palavras entram e quebra de linha
                // quando não cabe — nada de bloco descendo
                let (wrapped, wrapped_size) = brat_wrap(&text, frame.w, size);
                text = wrapped;
                size = wrapped_size;
                color = [0, 0, 0];
                bg = false;
                if font_path.trim().is_empty() {
                    if let Some(path) = brat_font_path() {
                        font_path = path;
                    }
                }
            }
        }
        match clip.text_anim {
            TextAnim::None => {}
            TextAnim::Pulse => {
                size *= 1.0 + 0.12 * (timeline_t as f32 * 6.0).sin();
            }
            TextAnim::Glitch => {
                let step = (timeline_t * 14.0).floor() as i64;
                x_off = (hash01(step, 1, 3) - 0.5) * size * 0.35;
                y_off = (hash01(step, 2, 3) - 0.5) * size * 0.12;
            }
            TextAnim::SlideUp => {
                let k = (local_t / 0.5).clamp(0.0, 1.0) as f32;
                y_off = (1.0 - k) * frame.h as f32 * 0.12;
            }
            TextAnim::Typewriter => {
                let n = (local_t * 14.0) as usize;
                text = text.chars().take(n.max(1)).collect();
            }
        }
        let real_font = !font_path.trim().is_empty();
        let th = if real_font {
            font::text_height_real(&text, size)
        } else {
            font::text_height(&text, frame.w, size)
        };
        let y = match if clip.text_preset == TextPreset::Brat {
            TextPos::Center
        } else {
            clip.text_pos
        } {
            TextPos::Top => frame.h as f32 * 0.06,
            TextPos::Center => (frame.h as f32 - th) / 2.0,
            TextPos::Bottom => frame.h as f32 * 0.94 - th,
        } + y_off;
        // fonte instalada escolhida; se o arquivo sumiu, bitmap
        let before = if text_alpha < 0.999 {
            Some(frame.data.clone())
        } else {
            None
        };
        let mut draw_once = |frame: &mut Frame,
                             text: &str,
                             y: f32,
                             size: f32,
                             color: [u8; 3],
                             bg: bool,
                             x_off: f32| {
            let drawn = real_font
                && font::draw_text_real(
                    &mut frame.data, frame.w, frame.h, text, &font_path, y, size,
                    color, bg, x_off,
                );
            if !drawn {
                font::draw_text_styled(
                    &mut frame.data, frame.w, frame.h, text, y, size, color, bg,
                    x_off,
                );
            }
        };
        if exploding {
            // contornos crescendo pra fora, em ciclo
            let cyc = (local_t as f32 * 0.9).fract();
            for (i, rgb) in [[255, 46, 166], [34, 211, 238], [250, 204, 21]]
                .iter()
                .enumerate()
            {
                let grow = 1.0 + cyc * 0.9 + i as f32 * 0.28;
                draw_once(
                    frame,
                    &text,
                    y - size * (grow - 1.0) * 0.5,
                    size * grow,
                    *rgb,
                    false,
                    x_off,
                );
            }
        }
        if layered {
            // camadas sobrepostas se movendo em sentidos opostos
            draw_once(frame, &text, y - size * 0.55, size * 0.8, [255, 46, 166], false, -x_off);
            draw_once(frame, &text, y + size * 0.55, size * 0.8, [34, 211, 238], false, x_off * 0.6);
        }
        draw_once(frame, &text, y, size, color, bg, x_off);
        if let Some(before) = before {
            let a = text_alpha.clamp(0.0, 1.0);
            if is_text {
                // clipe de texto: o fade do gerador é alpha de
                // verdade, não mistura com preto
                for px in frame.data.chunks_exact_mut(4) {
                    px[3] = (px[3] as f32 * a) as u8;
                }
            } else {
                for (px, old) in frame.data.chunks_exact_mut(4).zip(before.chunks_exact(4)) {
                    for c in 0..3 {
                        px[c] = clamp255(mix(old[c] as f32, px[c] as f32, a));
                    }
                }
            }
        }
        if clip.text_preset == TextPreset::Brat {
            // borradinho igual à capa
            blur_frame(frame, (frame.h as i32 / 360).clamp(1, 3));
        }
    }

    if is_text {
        // fade in/out + opacidade (keyframe) como alpha, e a
        // máscara cortando o texto já desenhado
        let a = (f as f32 * op).clamp(0.0, 1.0);
        if a < 0.999 {
            for px in frame.data.chunks_exact_mut(4) {
                px[3] = (px[3] as f32 * a) as u8;
            }
        }
        if clip.mask_shape != 0 {
            apply_mask(frame, clip.mask_shape, clip.mask_size, clip.mask_feather);
        }
    }
}

/// Transição de junção entre dois clipes (0.38): mistura o frame
/// do clipe que sai (`prev`, já processado) com o do que entra
/// (`frame`, já processado) no progresso k (0 = só o anterior,
/// 1 = só o novo). Vale igual na prévia e na exportação.

/// Máscara das transições vibe Movie Maker: true onde o clipe novo
/// já apareceu no progresso k. u/v são 0..1 na tela.
fn join_mask(kind: Transition, u: f32, v: f32, aspect: f32, k: f32) -> bool {
    let (du, dv) = (u - 0.5, v - 0.5);
    match kind {
        Transition::Iris => {
            let d = ((du * aspect).powi(2) + dv.powi(2)).sqrt();
            let max = (0.25 * aspect * aspect + 0.25).sqrt();
            d < k * max
        }
        Transition::StarWipe => {
            // estrela de 5 pontas expandindo do centro
            let d = ((du * aspect).powi(2) + dv.powi(2)).sqrt();
            let ang = dv.atan2(du * aspect);
            // 5 pontas de verdade: onda triangular no ângulo
            let turns = ang / (2.0 * std::f32::consts::PI);
            let phase = (turns * 5.0).rem_euclid(1.0);
            let tri = 1.0 - (2.0 * phase - 1.0).abs();
            let star = 0.52 + 0.48 * tri.powf(1.4);
            d < k * 0.9 * star
        }
        Transition::HeartWipe => {
            // coração expandindo: equação implícita clássica
            let sc = (k * 1.02).max(0.001);
            let (x, y) = (du * aspect / sc, -dv / sc + 0.12);
            let a = x * x + y * y - 1.0;
            a * a * a - x * x * y * y * y < 0.0
        }
        Transition::ClockWipe => {
            // varredura circular igual ponteiro de relógio
            let ang = du.atan2(-dv); // 0 no topo, horário positivo
            let frac = if ang < 0.0 {
                ang / (2.0 * std::f32::consts::PI) + 1.0
            } else {
                ang / (2.0 * std::f32::consts::PI)
            };
            frac < k
        }
        Transition::Blinds => (v * 8.0).fract() < k,
        Transition::Checker => {
            let (cx, cy) = ((u * 8.0) as i64, (v * 6.0) as i64);
            let t = ((cx + cy) % 2) as f32 * 0.5 + hash01(cx, cy, 7) * 0.45;
            k > t
        }
        Transition::Spiral => {
            let d = ((du * aspect).powi(2) + dv.powi(2)).sqrt();
            let ang = dv.atan2(du * aspect) / (2.0 * std::f32::consts::PI) + 0.5;
            (ang + d * 1.6).fract() < k || d < k * 0.12
        }
        _ => true,
    }
}

pub fn compose_join_transition(frame: &mut Frame, prev: &Frame, kind: Transition, k: f32) {
    let k = k.clamp(0.0, 1.0);
    if kind == Transition::None || k >= 0.999 {
        return;
    }
    let (w, h) = (frame.w, frame.h);
    let width = w as usize;
    match kind {
        Transition::Fade => {
            // crossfade de verdade entre os dois clipes
            frame
                .data
                .par_chunks_mut(width * 4)
                .enumerate()
                .for_each(|(y, row)| {
                    for x in 0..width {
                        let p = prev.px(x as i32, y as i32);
                        let i = x * 4;
                        for c in 0..3 {
                            row[i + c] =
                                clamp255(mix(p[c] as f32, row[i + c] as f32, k));
                        }
                        row[i + 3] = 255;
                    }
                });
        }
        Transition::Wipe => {
            // borda vertical varre da esquerda pra direita
            let edge = k * w as f32;
            frame
                .data
                .par_chunks_mut(width * 4)
                .enumerate()
                .for_each(|(y, row)| {
                    for x in 0..width {
                        if (x as f32) > edge {
                            let p = prev.px(x as i32, y as i32);
                            let i = x * 4;
                            row[i] = p[0];
                            row[i + 1] = p[1];
                            row[i + 2] = p[2];
                            row[i + 3] = 255;
                        }
                    }
                });
        }
        Transition::Slide => {
            // o clipe novo entra deslizando da direita sobre o anterior
            let cur = frame.clone();
            let off = (1.0 - k) * w as f32;
            frame
                .data
                .par_chunks_mut(width * 4)
                .enumerate()
                .for_each(|(y, row)| {
                    for x in 0..width {
                        let sx = x as f32 - off;
                        let p = if sx >= 0.0 {
                            cur.px(sx as i32, y as i32)
                        } else {
                            prev.px(x as i32, y as i32)
                        };
                        let i = x * 4;
                        row[i] = p[0];
                        row[i + 1] = p[1];
                        row[i + 2] = p[2];
                        row[i + 3] = 255;
                    }
                });
        }
        Transition::Zoom => {
            // crossfade + o novo chega ampliado e assenta
            let mut zoomed = frame.clone();
            apply_transform(&mut zoomed, 1.0 + (1.0 - k) * 0.6, 0.0, 0.0);
            *frame = zoomed;
            compose_join_transition(frame, prev, Transition::Fade, k);
        }
        Transition::Flash => {
            // mistura com clarão branco no meio da junção
            compose_join_transition(frame, prev, Transition::Fade, k);
            let f = (1.0 - (k - 0.5).abs() * 2.0).clamp(0.0, 1.0) * 0.85;
            if f > 0.01 {
                color(frame, |_x, _y, rgb| rgb.map(|v| v + (255.0 - v) * f));
            }
        }
        Transition::Glitch => {
            // o novo entra glitchado e a mistura resolve no fim
            let mut st = FxState::default();
            let amt = 1.0 - k;
            apply_one(frame, EffectKind::Glitch, amt, k as f64, &mut st);
            apply_one(frame, EffectKind::RgbSplit, amt * 0.8, k as f64, &mut st);
            compose_join_transition(frame, prev, Transition::Fade, k);
        }
        Transition::Iris
        | Transition::StarWipe
        | Transition::HeartWipe
        | Transition::ClockWipe
        | Transition::Blinds
        | Transition::Checker
        | Transition::Spiral => {
            let aspect = w as f32 / h.max(1) as f32;
            frame
                .data
                .par_chunks_mut(width * 4)
                .enumerate()
                .for_each(|(y, row)| {
                    let v = y as f32 / h.max(1) as f32;
                    for x in 0..width {
                        let u = x as f32 / w.max(1) as f32;
                        if !join_mask(kind, u, v, aspect, k) {
                            let p = prev.px(x as i32, y as i32);
                            let i = x * 4;
                            row[i] = p[0];
                            row[i + 1] = p[1];
                            row[i + 2] = p[2];
                            row[i + 3] = 255;
                        }
                    }
                });
        }
        Transition::PageCurl | Transition::PagePeel | Transition::StickerPeel => {
            // página virando: dobra diagonal varre da direita pra
            // esquerda; a parte virada mostra o clipe anterior
            // espelhado e sombreado, o novo aparece atrás da dobra
            let cur = frame.clone();
            let edge = k * 1.6 - 0.2; // posição da dobra
            frame
                .data
                .par_chunks_mut(width * 4)
                .enumerate()
                .for_each(|(y, row)| {
                    let v = y as f32 / h.max(1) as f32;
                    for x in 0..width {
                        let u = x as f32 / w.max(1) as f32;
                        let diag = u + v * 0.35;
                        let i = x * 4;
                        if diag < edge {
                            // já virou: clipe novo
                            let p = cur.px(x as i32, y as i32);
                            row[i] = p[0];
                            row[i + 1] = p[1];
                            row[i + 2] = p[2];
                        } else if diag < edge + 0.22 {
                            // verso da página: anterior espelhado
                            // na dobra, com sombra perto da borda
                            let mx = ((2.0 * (edge + 0.11) - diag) * w as f32) as i32;
                            let p = prev.px(mx, y as i32);
                            let shade = 0.55 + 0.45 * ((diag - edge) / 0.22);
                            if kind == Transition::StickerPeel {
                                // verso do adesivo: branco com sombra
                                let v = clamp255(235.0 * shade);
                                row[i] = v;
                                row[i + 1] = v;
                                row[i + 2] = clamp255(225.0 * shade);
                            } else {
                                row[i] = clamp255(p[0] as f32 * shade);
                                row[i + 1] = clamp255(p[1] as f32 * shade);
                                row[i + 2] = clamp255(p[2] as f32 * shade);
                            }
                        } else {
                            let p = prev.px(x as i32, y as i32);
                            row[i] = p[0];
                            row[i + 1] = p[1];
                            row[i + 2] = p[2];
                        }
                        row[i + 3] = 255;
                    }
                });
        }
        Transition::None => {}
    }
    let _ = h;
}

/// Máscara da camada: retângulo ou círculo central com borda suave.
/// Fora da máscara o alpha cai (blend_frames respeita), então a
/// camada de baixo aparece — vale na prévia e na exportação.
fn apply_mask(frame: &mut Frame, shape: u8, size: f32, feather: f32) {
    let (w, h) = (frame.w as f32, frame.h as f32);
    let size = size.clamp(0.05, 1.0);
    let feather = feather.clamp(0.0, 0.5).max(0.001);
    frame
        .data
        .par_chunks_mut((frame.w * 4) as usize)
        .enumerate()
        .for_each(|(y, row)| {
            for x in 0..frame.w as usize {
                let u = (x as f32 / w - 0.5).abs() * 2.0; // 0 centro, 1 borda
                let v = (y as f32 / h - 0.5).abs() * 2.0;
                let d = if shape == 2 {
                    // círculo (corrige aspecto pra não virar elipse)
                    let aspect = w / h;
                    ((u * aspect).powi(2) + v.powi(2)).sqrt() / aspect.max(1.0)
                } else {
                    u.max(v)
                };
                let a = (1.0 - ((d - size) / feather).clamp(0.0, 1.0)).clamp(0.0, 1.0);
                let i = x * 4;
                row[i + 3] = (row[i + 3] as f32 * a) as u8;
            }
        });
}

/// Recorte livre: corta as bordas (frações) e estica pro canvas.
fn apply_crop(frame: &mut Frame, crop: [f32; 4]) {
    let src = frame.clone();
    let (w, h) = (frame.w as f32, frame.h as f32);
    let x0 = crop[0].clamp(0.0, 0.9) * w;
    let y0 = crop[1].clamp(0.0, 0.9) * h;
    let x1 = w - crop[2].clamp(0.0, 0.9) * w;
    let y1 = h - crop[3].clamp(0.0, 0.9) * h;
    if x1 - x0 < 8.0 || y1 - y0 < 8.0 {
        return;
    }
    remap(frame, |x, y| {
        (
            x0 + (x / w) * (x1 - x0),
            y0 + (y / h) * (y1 - y0),
        )
    });
    let _ = src;
}

pub fn hue_of_rgb(r: u8, g: u8, b: u8) -> f32 {
    rgb_to_hsl(r as f32, g as f32, b as f32).0
}
fn rgb_to_hsl(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let (r, g, b) = (r / 255.0, g / 255.0, b / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < 0.0001 {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } / 6.0;
    (h, s, l)
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> [f32; 3] {
    if s < 0.0001 {
        return [l * 255.0; 3];
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let f = |mut t: f32| {
        t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    [f(h + 1.0 / 3.0) * 255.0, f(h) * 255.0, f(h - 1.0 / 3.0) * 255.0]
}

/// Mescla a camada sobreposta sobre a base (modos estilo Photoshop).
pub fn blend_frames(base: &mut Frame, over: &Frame, mode: BlendMode, opacity: f32, seed: i64) {
    let op = opacity.clamp(0.0, 1.0);
    let (bw, bh) = (base.w, base.h);
    base.data
        .par_chunks_mut((bw * 4) as usize)
        .enumerate()
        .for_each(|(y, row)| {
            for x in 0..bw {
                let o4: [f32; 4] = if over.w == bw && over.h == bh {
                    let p = over.px(x as i32, y as i32);
                    [p[0] as f32, p[1] as f32, p[2] as f32, p[3] as f32]
                } else {
                    sample_bilinear_rgba(over, x as f32 / bw as f32, y as f32 / bh as f32)
                };
                let o = [o4[0], o4[1], o4[2]];
                let over_alpha = (o4[3] / 255.0).clamp(0.0, 1.0);
                let i = (x * 4) as usize;
                let b = [row[i] as f32, row[i + 1] as f32, row[i + 2] as f32];
                let blended: [f32; 3] = match mode {
                    BlendMode::Normal => o,
                    BlendMode::Dissolve => {
                        if hash01(x as i64, y as i64, seed) < op { o } else { b }
                    }
                    BlendMode::Darken => [b[0].min(o[0]), b[1].min(o[1]), b[2].min(o[2])],
                    BlendMode::Multiply => [b[0] * o[0] / 255.0, b[1] * o[1] / 255.0, b[2] * o[2] / 255.0],
                    BlendMode::ColorBurn => b.map(|bv| {
                        let ov = o[b.iter().position(|v| *v == bv).unwrap_or(0)].max(1.0);
                        255.0 - (255.0 - bv) * 255.0 / ov
                    }),
                    BlendMode::LinearBurn => [b[0] + o[0] - 255.0, b[1] + o[1] - 255.0, b[2] + o[2] - 255.0],
                    BlendMode::DarkerColor => {
                        if lum(b[0], b[1], b[2]) <= lum(o[0], o[1], o[2]) { b } else { o }
                    }
                    BlendMode::Lighten => [b[0].max(o[0]), b[1].max(o[1]), b[2].max(o[2])],
                    BlendMode::Screen => [
                        255.0 - (255.0 - b[0]) * (255.0 - o[0]) / 255.0,
                        255.0 - (255.0 - b[1]) * (255.0 - o[1]) / 255.0,
                        255.0 - (255.0 - b[2]) * (255.0 - o[2]) / 255.0,
                    ],
                    BlendMode::ColorDodge => [
                        b[0] * 255.0 / (255.0 - o[0]).max(1.0),
                        b[1] * 255.0 / (255.0 - o[1]).max(1.0),
                        b[2] * 255.0 / (255.0 - o[2]).max(1.0),
                    ],
                    BlendMode::LinearDodge => [b[0] + o[0], b[1] + o[1], b[2] + o[2]],
                    BlendMode::LighterColor => {
                        if lum(b[0], b[1], b[2]) >= lum(o[0], o[1], o[2]) { b } else { o }
                    }
                    BlendMode::Overlay => [0, 1, 2].map(|c| {
                        if b[c] < 128.0 { 2.0 * b[c] * o[c] / 255.0 } else { 255.0 - 2.0 * (255.0 - b[c]) * (255.0 - o[c]) / 255.0 }
                    }),
                    BlendMode::SoftLight => [0, 1, 2].map(|c| {
                        let (bv, ov) = (b[c] / 255.0, o[c] / 255.0);
                        ((1.0 - 2.0 * ov) * bv * bv + 2.0 * ov * bv) * 255.0
                    }),
                    BlendMode::HardLight => [0, 1, 2].map(|c| {
                        if o[c] < 128.0 { 2.0 * b[c] * o[c] / 255.0 } else { 255.0 - 2.0 * (255.0 - b[c]) * (255.0 - o[c]) / 255.0 }
                    }),
                    BlendMode::VividLight => [0, 1, 2].map(|c| {
                        if o[c] < 128.0 {
                            255.0 - (255.0 - b[c]) * 255.0 / (2.0 * o[c]).max(1.0)
                        } else {
                            b[c] * 255.0 / (2.0 * (255.0 - o[c])).max(1.0)
                        }
                    }),
                    BlendMode::LinearLight => [b[0] + 2.0 * o[0] - 255.0, b[1] + 2.0 * o[1] - 255.0, b[2] + 2.0 * o[2] - 255.0],
                    BlendMode::PinLight => [0, 1, 2].map(|c| {
                        if o[c] < 128.0 { b[c].min(2.0 * o[c]) } else { b[c].max(2.0 * o[c] - 255.0) }
                    }),
                    BlendMode::HardMix => [0, 1, 2].map(|c| if b[c] + o[c] < 255.0 { 0.0 } else { 255.0 }),
                    BlendMode::Difference => [(b[0] - o[0]).abs(), (b[1] - o[1]).abs(), (b[2] - o[2]).abs()],
                    BlendMode::Exclusion => [0, 1, 2].map(|c| b[c] + o[c] - 2.0 * b[c] * o[c] / 255.0),
                    BlendMode::Subtract => [b[0] - o[0], b[1] - o[1], b[2] - o[2]],
                    BlendMode::Divide => [
                        b[0] * 255.0 / o[0].max(1.0),
                        b[1] * 255.0 / o[1].max(1.0),
                        b[2] * 255.0 / o[2].max(1.0),
                    ],
                    BlendMode::Hue => {
                        let (_, s, l) = rgb_to_hsl(b[0], b[1], b[2]);
                        let (h, _, _) = rgb_to_hsl(o[0], o[1], o[2]);
                        hsl_to_rgb(h, s, l)
                    }
                    BlendMode::Saturation => {
                        let (h, _, l) = rgb_to_hsl(b[0], b[1], b[2]);
                        let (_, s, _) = rgb_to_hsl(o[0], o[1], o[2]);
                        hsl_to_rgb(h, s, l)
                    }
                    BlendMode::Color => {
                        let (h, s, _) = rgb_to_hsl(o[0], o[1], o[2]);
                        let (_, _, l) = rgb_to_hsl(b[0], b[1], b[2]);
                        hsl_to_rgb(h, s, l)
                    }
                    BlendMode::Luminosity => {
                        let (h, s, _) = rgb_to_hsl(b[0], b[1], b[2]);
                        let (_, _, l) = rgb_to_hsl(o[0], o[1], o[2]);
                        hsl_to_rgb(h, s, l)
                    }
                };
                let a = if mode == BlendMode::Dissolve {
                    if hash01(x as i64, y as i64, seed) < over_alpha { 1.0 } else { 0.0 }
                } else {
                    op * over_alpha
                };
                row[i] = clamp255(mix(b[0], blended[0], a));
                row[i + 1] = clamp255(mix(b[1], blended[1], a));
                row[i + 2] = clamp255(mix(b[2], blended[2], a));
                row[i + 3] = 255;
            }
        });
}

fn fade_to_black(frame: &mut Frame, f: f32) {
    frame.data.par_chunks_mut(4).for_each(|p| {
        p[0] = (p[0] as f32 * f) as u8;
        p[1] = (p[1] as f32 * f) as u8;
        p[2] = (p[2] as f32 * f) as u8;
    });
}

fn adjust(frame: &mut Frame, clip: &Clip) {
    let b = clip.brightness * 1.27;
    let c = (100.0 + clip.contrast) / (100.0 - clip.contrast).max(1.0);
    let sat = 1.0 + clip.saturation / 100.0;
    let exp_gain = 2.0f32.powf(clip.exposure);
    let gamma = 1.0 - clip.gamma / 160.0; // gamma positivo clareia meios-tons
    let temp = clip.temperature / 100.0;
    let tint = clip.tint / 100.0;
    let vib = clip.vibrance / 100.0;
    let shadows = clip.shadows / 100.0;
    let highlights = clip.highlights / 100.0;
    let black = clip.black_point / 100.0 * 128.0;
    let white = 255.0 - clip.white_point / 100.0 * 128.0;
    let hue = clip.hue;
    if hue != 0.0 {
        hue_shift(frame, hue.to_radians());
    }
    frame.data.par_chunks_mut(4).for_each(|p| {
        let mut rgb = [p[0] as f32, p[1] as f32, p[2] as f32];
        for v in &mut rgb {
            *v = ((*v - black) / (white - black).max(1.0) * 255.0).clamp(0.0, 255.0);
            *v = (*v / 255.0).clamp(0.0, 1.0).powf(gamma.max(0.2)) * 255.0;
            *v = ((*v * exp_gain - 128.0) * c + 128.0 + b).clamp(0.0, 255.0);
        }
        // temperatura / tint (balanço de branco)
        rgb[0] *= 1.0 + temp * 0.25;
        rgb[2] *= 1.0 - temp * 0.25;
        rgb[1] *= 1.0 - tint * 0.18;
        rgb[0] *= 1.0 + tint * 0.08;
        rgb[2] *= 1.0 + tint * 0.08;
        // sombras / realces
        let l0 = lum(rgb[0], rgb[1], rgb[2]) / 255.0;
        let lift = shadows * 70.0 * (1.0 - l0).powi(2) + highlights * 70.0 * l0.powi(2);
        for v in &mut rgb {
            *v += lift;
        }
        // saturação + vibração (vibração protege o que já é saturado)
        let l = lum(rgb[0], rgb[1], rgb[2]);
        let maxc = rgb.iter().cloned().fold(0.0f32, f32::max);
        let minc = rgb.iter().cloned().fold(255.0f32, f32::min);
        let sat_amount = (maxc - minc) / 255.0;
        let factor = sat + vib * (1.0 - sat_amount);
        for i in 0..3 {
            p[i] = clamp255(l + (rgb[i] - l) * factor);
        }
    });
}

/// Efeito geométrico: para cada pixel de saída, diz de onde amostrar.
fn remap<F>(frame: &mut Frame, f: F)
where
    F: Fn(f32, f32) -> (f32, f32) + Sync + Send,
{
    let src = frame.clone();
    let (w, h) = (frame.w, frame.h);
    frame
        .data
        .par_chunks_mut((w * 4) as usize)
        .enumerate()
        .for_each(|(y, row)| {
            for x in 0..w {
                let (sx, sy) = f(x as f32, y as f32);
                let p = src.px(sx.round() as i32, sy.round() as i32);
                let i = (x * 4) as usize;
                row[i..i + 4].copy_from_slice(&p);
            }
            let _ = h;
        });
}

/// Efeito de cor pixel a pixel.
fn color<F>(frame: &mut Frame, f: F)
where
    F: Fn(f32, f32, [f32; 3]) -> [f32; 3] + Sync + Send,
{
    let w = frame.w;
    frame
        .data
        .par_chunks_mut((w * 4) as usize)
        .enumerate()
        .for_each(|(y, row)| {
            for x in 0..w {
                let i = (x * 4) as usize;
                let rgb = [row[i] as f32, row[i + 1] as f32, row[i + 2] as f32];
                let out = f(x as f32, y as f32, rgb);
                row[i] = clamp255(out[0]);
                row[i + 1] = clamp255(out[1]);
                row[i + 2] = clamp255(out[2]);
                // alpha preservado: efeito de cor não achata a
                // transparência do clipe (CD 3D sem fundo etc.)
            }
        });
}

pub const GROSS_BEAT_PRESETS: [&str; 50] = [
    "Normal", "Half-Time", "Double-Time", "Stutter 4", "Stutter 8", "Reverse",
    "Reverse Fatiado", "Scratch", "Gate", "Freeze Steps", "Ping-Pong", "Tape Stop",
    "Tape Start", "Stutter 2", "Stutter 16", "Gate 8", "Gate Suave", "Reverse 2x",
    "Scratch Rápido", "Half + Reverse", "Freeze Longo", "Steps 8", "Steps 16",
    "Bounce", "Elástico", "Degrau", "Loop Curto", "Loop Metade", "Atraso Eco",
    "Caos",
    // --- extremos Keylight: idas e vindas futuras/passadas ---
    "Início ↔ Fim", "Viagem no Tempo", "Paradoxo", "Futuro Atrasado",
    "Passado Acelerado", "Ping-Pong Violento", "Reverse Warp", "Salto Quântico",
    "Déjà Vu Extremo", "Linha do Tempo Quebrada", "Espaço-Tempo",
    "Teleporte Temporal", "Eco do Futuro", "Flashback Stutter",
    "Buraco de Minhoca", "Relógio Quebrado", "Dois Tempos", "Vai-Vem Insano",
    "Freeze Warp", "Fim do Mundo",
];

/// Codifica o índice do preset em params[0] SEM quebrar projetos
/// antigos: 0..=29 continuam índice/29*100 (0..=100, como sempre);
/// os extremos 30..=49 vão de 105 a 200, de 5 em 5.
pub fn gross_beat_param(idx: usize) -> f32 {
    if idx <= 29 {
        idx as f32 / 29.0 * 100.0
    } else {
        100.0 + (idx.min(49) - 29) as f32 * 5.0
    }
}

/// Inverso de `gross_beat_param` (params antigos decodificam igual).
pub fn gross_beat_index(param: f32) -> usize {
    if param <= 100.0 {
        ((param / 100.0) * 29.0).round().clamp(0.0, 29.0) as usize
    } else {
        (29 + ((param - 100.0) / 5.0).round() as i32).clamp(30, 49) as usize
    }
}

/// Preset extremo (30..=49): usa buffer de atraso de 3 ciclos e
/// histórico maior, pra alcançar passado/futuro distantes.
pub fn gross_beat_extreme(param: f32) -> bool {
    gross_beat_index(param) >= 30
}

/// Gross Beat de vídeo: remapeia a fase dentro do ciclo (0..1),
/// igual aos envelopes de tempo do Gross Beat do FL Studio.
/// Retorna None no Gate fechado (frame preto).
/// Nos extremos (30..=49) o retorno sai do 0..1 de propósito:
/// é a posição da fonte em ciclos relativos ao início do ciclo
/// atual (-2 = dois ciclos atrás, +2,5 = futuro distante dentro
/// do buffer de atraso de 3 ciclos). Corte seco sempre.
pub fn gross_beat_phase(preset: usize, phase: f32) -> Option<f32> {
    let p = phase.rem_euclid(1.0);
    let tri = |x: f32| {
        let x = x.rem_euclid(2.0);
        if x < 1.0 { x } else { 2.0 - x }
    };
    let slice_rev = |n: f32| {
        let slice = (p * n).floor() / n;
        slice + (1.0 / n - (p - slice))
    };
    // fatia atual e posição dentro dela, p/ os extremos
    let seg = |n: f32| ((p * n).floor() as usize, p - (p * n).floor() / n);
    Some(match preset {
        1 => p * 0.5,
        2 => (p * 2.0) % 1.0,
        3 => p % 0.25,
        4 => p % 0.125,
        5 => 1.0 - p,
        6 => slice_rev(4.0),
        7 => tri(p * 2.0),
        8 => {
            if (p * 4.0) % 1.0 < 0.5 { p } else { return None; }
        }
        9 => (p * 4.0).floor() / 4.0,
        10 => tri(p * 4.0),
        11 => p * p,
        12 => p.sqrt(),
        13 => p % 0.5,
        14 => p % 0.0625,
        15 => {
            if (p * 8.0) % 1.0 < 0.5 { p } else { return None; }
        }
        16 => {
            if p < 0.75 { p } else { return None; }
        }
        17 => (1.0 - p * 2.0).rem_euclid(1.0),
        18 => tri(p * 6.0),
        19 => {
            if p < 0.5 { p * 0.5 } else { 1.0 - (p - 0.5) }
        }
        20 => (p * 2.0).floor() / 2.0,
        21 => (p * 8.0).floor() / 8.0,
        22 => (p * 16.0).floor() / 16.0,
        23 => tri(p * 3.0),
        24 => p + (p * std::f32::consts::TAU).sin() * 0.12,
        25 => {
            let steps = [0.0, 0.5, 0.25, 0.75];
            steps[((p * 4.0) as usize).min(3)] + (p % 0.25)
        }
        26 => p % 0.1,
        27 => {
            if p < 0.5 { p } else { p - 0.5 }
        }
        28 => (p - 0.25).rem_euclid(1.0),
        29 => {
            let steps = [0.7, 0.1, 0.9, 0.3, 0.5, 0.0, 0.8, 0.2];
            steps[((p * 8.0) as usize).min(7)] + (p % 0.125)
        }
        // --- extremos: fonte entre -2 e +3 ciclos ---
        30 => {
            // Início ↔ Fim: alterna trecho do passado distante com
            // trecho do futuro distante, corte seco a cada quarto
            let (s, local) = seg(4.0);
            if s % 2 == 0 { -2.0 + local * 2.0 } else { 2.5 + local * 2.0 }
        }
        31 => -2.0 + p * 5.0, // Viagem no Tempo: 5 ciclos em 1
        32 => 2.5 - p * 4.5,  // Paradoxo: reverso de 5 ciclos
        33 => {
            // Futuro Atrasado: começa no futuro, cai pro passado
            if p < 0.5 { 2.0 + p } else { -2.0 + (p - 0.5) * 2.0 }
        }
        34 => -2.0 + p * p * 5.0, // Passado Acelerado
        35 => tri(p * 8.0) * 4.5 - 2.0, // Ping-Pong Violento
        36 => {
            // Reverse Warp: fatias reversas em tempos distantes
            let (s, local) = seg(8.0);
            let base = [2.0, -2.0, 1.0, -1.0, 2.5, -1.5, 0.5, -2.0][s.min(7)];
            base + (0.125 - local) * 4.0
        }
        37 => {
            // Salto Quântico: 16 saltos pseudo-aleatórios distantes
            let (s, local) = seg(16.0);
            let off = [-2.0, 2.5, -1.5, 2.0, 0.0, -2.0, 1.5, -1.0,
                       2.5, -2.0, 1.0, -0.5, 2.0, -1.5, 0.5, 2.5][s.min(15)];
            off + local * 2.0
        }
        38 => {
            // Déjà Vu Extremo: mesmo trecho passado 3x, depois futuro
            if p < 0.75 { -1.5 + (p % 0.25) * 2.0 } else { 2.0 + (p - 0.75) * 2.0 }
        }
        39 => {
            // Linha do Tempo Quebrada: 8 fatias fora de ordem
            let (s, local) = seg(8.0);
            let off = [-2.0, 2.0, -0.5, 1.5, -1.5, 2.5, 0.0, 1.0][s.min(7)];
            off + local
        }
        40 => p + (p * std::f32::consts::TAU * 2.0).sin() * 2.2, // Espaço-Tempo
        41 => {
            // Teleporte Temporal: freeze pulando entre tempos
            let (s, _) = seg(8.0);
            [-2.0, 2.5, -1.0, 2.0, -2.0, 1.5, 0.0, 2.5][s.min(7)]
        }
        42 => {
            // Eco do Futuro: desce do futuro e despenca pro passado
            if p < 0.75 { 2.5 - p } else { -2.0 + (p - 0.75) * 4.0 }
        }
        43 => {
            // Flashback Stutter: stutter no passado, depois no futuro
            let (s, local) = seg(8.0);
            if s < 4 { -2.0 + (local % 0.0625) * 4.0 } else { 2.0 + (local % 0.0625) * 4.0 }
        }
        44 => -2.0 + (1.0 - (1.0 - p).powi(3)) * 4.5, // Buraco de Minhoca
        45 => {
            // Relógio Quebrado: 12 freezes em tempos irregulares
            let (s, _) = seg(12.0);
            [-2.0, 0.5, 2.5, -1.0, 1.5, -2.0, 2.0, 0.0, -1.5, 2.5, 1.0, -0.5][s.min(11)]
        }
        46 => {
            // Dois Tempos: pisca início/fim a cada 1/16
            let (s, _) = seg(16.0);
            if s % 2 == 0 { p - 2.0 } else { p + 2.0 }
        }
        47 => tri(p * 12.0) * 4.5 - 2.0, // Vai-Vem Insano
        48 => {
            // Freeze Warp: congela, atravessa o tempo, congela
            if p < 0.25 {
                -2.0
            } else if p < 0.5 {
                -2.0 + (p - 0.25) * 18.0
            } else if p < 0.75 {
                2.5
            } else {
                2.5 - (p - 0.75) * 18.0
            }
        }
        49 => {
            // Fim do Mundo: caos extremo entre passado e futuro
            let (s, local) = seg(16.0);
            let off = [2.5, -2.0, 1.5, -1.5, 2.0, -2.0, 0.5, 2.5,
                       -1.0, 2.0, -2.0, 1.0, 2.5, -0.5, -2.0, 2.0][s.min(15)];
            off + local * 3.0
        }
        _ => p,
    })
}


// ------------------------------------------------- Copy Color Grading
// Transferência de coloração de uma imagem de referência (qualquer
// imagem: print de filme, foto, capa...) pro vídeo: Reinhard no
// espaço Lab (média/desvio por canal) + remapeamento pra paleta
// dominante da referência, mantendo a luminância da cena.

/// sRGB (0..255) -> CIE Lab (D65). L 0..100, a/b ~-128..127.
pub fn srgb_to_lab(r: f32, g: f32, b: f32) -> [f32; 3] {
    let lin = |v: f32| {
        let v = (v / 255.0).clamp(0.0, 1.0);
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    let (r, g, b) = (lin(r), lin(g), lin(b));
    // sRGB -> XYZ (D65)
    let x = (r * 0.4124 + g * 0.3576 + b * 0.1805) / 0.95047;
    let y = r * 0.2126 + g * 0.7152 + b * 0.0722;
    let z = (r * 0.0193 + g * 0.1192 + b * 0.9505) / 1.08883;
    let f = |v: f32| {
        if v > 0.008856 { v.cbrt() } else { 7.787 * v + 16.0 / 116.0 }
    };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// CIE Lab -> sRGB (0..255, pode sair da faixa; quem chama clampa).
pub fn lab_to_srgb(l: f32, a: f32, b: f32) -> [f32; 3] {
    let fy = (l + 16.0) / 116.0;
    let fx = fy + a / 500.0;
    let fz = fy - b / 200.0;
    let inv = |v: f32| {
        let v3 = v * v * v;
        if v3 > 0.008856 { v3 } else { (v - 16.0 / 116.0) / 7.787 }
    };
    let x = inv(fx) * 0.95047;
    let y = if l > 903.3 * 0.008856 { fy * fy * fy } else { l / 903.3 };
    let z = inv(fz) * 1.08883;
    let r = x * 3.2406 + y * -1.5372 + z * -0.4986;
    let g = x * -0.9689 + y * 1.8758 + z * 0.0415;
    let b = x * 0.0557 + y * -0.2040 + z * 1.0570;
    let enc = |v: f32| {
        let v = if v <= 0.0031308 {
            12.92 * v
        } else {
            1.055 * v.max(0.0).powf(1.0 / 2.4) - 0.055
        };
        v * 255.0
    };
    [enc(r), enc(g), enc(b)]
}

fn lab_stats(samples: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    let n = samples.len().max(1) as f64;
    let mut mean = [0f64; 3];
    for s in samples {
        for c in 0..3 {
            mean[c] += s[c] as f64;
        }
    }
    for c in 0..3 {
        mean[c] /= n;
    }
    let mut var = [0f64; 3];
    for s in samples {
        for c in 0..3 {
            var[c] += (s[c] as f64 - mean[c]).powi(2);
        }
    }
    (
        [mean[0] as f32, mean[1] as f32, mean[2] as f32],
        [
            (var[0] / n).sqrt() as f32,
            (var[1] / n).sqrt() as f32,
            (var[2] / n).sqrt() as f32,
        ],
    )
}

/// Extrai a referência de coloração de um frame/imagem: média e
/// desvio Lab, paleta dominante (quantização por histograma,
/// cores parecidas fundidas) e miniatura. Determinístico.
pub fn palette_from_frame(frame: &Frame, name: String, path: String) -> PaletteRef {
    let total = (frame.w as usize) * (frame.h as usize);
    let step = (total / 30_000).max(1);
    let mut labs: Vec<[f32; 3]> = Vec::with_capacity(total / step + 1);
    // histograma 4 bits/canal: soma RGB + contagem por balde
    let mut bins = vec![[0u64; 4]; 4096];
    let mut counted = 0u64;
    for (i, px) in frame.data.chunks_exact(4).enumerate() {
        if i % step != 0 || px[3] < 16 {
            continue;
        }
        labs.push(srgb_to_lab(px[0] as f32, px[1] as f32, px[2] as f32));
        let bin = (((px[0] >> 4) as usize) << 8)
            | (((px[1] >> 4) as usize) << 4)
            | (px[2] >> 4) as usize;
        bins[bin][0] += px[0] as u64;
        bins[bin][1] += px[1] as u64;
        bins[bin][2] += px[2] as u64;
        bins[bin][3] += 1;
        counted += 1;
    }
    let (mean, std) = lab_stats(&labs);
    // baldes por presença; escolhe até 8 cores dominantes sem
    // repetir cor quase igual (distância Lab mínima, relaxando
    // se a imagem for quase monocromática)
    let mut ranked: Vec<([u8; 3], u64)> = bins
        .iter()
        .filter(|b| b[3] > 0)
        .map(|b| {
            (
                [
                    (b[0] / b[3]) as u8,
                    (b[1] / b[3]) as u8,
                    (b[2] / b[3]) as u8,
                ],
                b[3],
            )
        })
        .collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1));
    let mut palette: Vec<[u8; 3]> = Vec::new();
    let mut weights: Vec<f32> = Vec::new();
    for min_dist in [18.0f32, 10.0, 4.0, 0.0] {
        for (rgb, count) in &ranked {
            if palette.len() >= 8 || palette.contains(rgb) {
                continue;
            }
            let lab = srgb_to_lab(rgb[0] as f32, rgb[1] as f32, rgb[2] as f32);
            let far = palette.iter().all(|p| {
                let pl = srgb_to_lab(p[0] as f32, p[1] as f32, p[2] as f32);
                ((lab[0] - pl[0]).powi(2)
                    + (lab[1] - pl[1]).powi(2)
                    + (lab[2] - pl[2]).powi(2))
                .sqrt()
                    >= min_dist
            });
            if far {
                palette.push(*rgb);
                weights.push(*count as f32 / counted.max(1) as f32);
            }
        }
        if palette.len() >= 8 {
            break;
        }
    }
    // miniatura: largura 64, altura proporcional (máx. 64)
    let thumb_w = 64u32.min(frame.w.max(1));
    let thumb_h = ((frame.h as f32 * thumb_w as f32 / frame.w.max(1) as f32).round() as u32)
        .clamp(1, 64);
    let mut thumb = Vec::with_capacity((thumb_w * thumb_h * 3) as usize);
    for y in 0..thumb_h {
        for x in 0..thumb_w {
            let sx = (x as f32 / thumb_w as f32 * frame.w as f32) as i32;
            let sy = (y as f32 / thumb_h as f32 * frame.h as f32) as i32;
            let p = frame.px(sx, sy);
            thumb.extend_from_slice(&p[..3]);
        }
    }
    PaletteRef {
        name,
        path,
        mean,
        std,
        palette,
        weights,
        thumb_w,
        thumb_h,
        thumb_b64: b64_encode(&thumb),
    }
}

/// Aplica a coloração da referência no frame. `amt` = intensidade
/// do efeito (0..1); params: [força da paleta, brilho da
/// referência, mistura (tratada fora, em apply_effects)].
fn apply_palette_copy(frame: &mut Frame, amt: f32, params: [f32; 3], reference: &PaletteRef) {
    if amt <= 0.001 || reference.palette.is_empty() && reference.std.iter().all(|v| *v <= 0.0) {
        return;
    }
    // estatísticas da cena atual (amostrado, igual à extração)
    let total = (frame.w as usize) * (frame.h as usize);
    let step = (total / 20_000).max(1);
    let mut samples: Vec<[f32; 3]> = Vec::with_capacity(total / step + 1);
    for (i, px) in frame.data.chunks_exact(4).enumerate() {
        if i % step == 0 && px[3] >= 16 {
            samples.push(srgb_to_lab(px[0] as f32, px[1] as f32, px[2] as f32));
        }
    }
    if samples.is_empty() {
        return;
    }
    let (src_mean, src_std) = lab_stats(&samples);
    // Reinhard: razão de desvios limitada pra cena chapada não
    // explodir nem referência chapada apagar a cor
    let ratio = [
        (reference.std[0] / src_std[0].max(1.0)).clamp(0.45, 2.2),
        (reference.std[1] / src_std[1].max(1.0)).clamp(0.35, 2.6),
        (reference.std[2] / src_std[2].max(1.0)).clamp(0.35, 2.6),
    ];
    let palette_lab: Vec<[f32; 3]> = reference
        .palette
        .iter()
        .map(|p| srgb_to_lab(p[0] as f32, p[1] as f32, p[2] as f32))
        .collect();
    let pal_strength = (params[0] / 100.0).clamp(0.0, 1.0) * 0.85;
    // brilho: 0 mantém a luminância da cena, 100 impõe a da
    // referência; padrão 50 fica no meio
    let luma_amt = (params[1] / 100.0).clamp(0.0, 1.0);
    frame.data.par_chunks_mut(4).for_each(|px| {
        if px[3] < 16 {
            return;
        }
        let lab = srgb_to_lab(px[0] as f32, px[1] as f32, px[2] as f32);
        // Reinhard por canal
        let mut out = [
            (lab[0] - src_mean[0]) * ratio[0] + reference.mean[0],
            (lab[1] - src_mean[1]) * ratio[1] + reference.mean[1],
            (lab[2] - src_mean[2]) * ratio[2] + reference.mean[2],
        ];
        // luminância: mistura cena <-> referência (estrutura da
        // cena sempre fica, é o desvio em volta da média)
        out[0] = mix(lab[0], out[0], luma_amt);
        // paleta dominante: puxa a/b pra cor da paleta mais perto
        // (L pesa menos na busca), sem mexer na luminância
        if pal_strength > 0.001 && !palette_lab.is_empty() {
            let mut best = palette_lab[0];
            let mut best_d = f32::MAX;
            for p in &palette_lab {
                let d = ((out[0] - p[0]) * 0.45).powi(2)
                    + (out[1] - p[1]).powi(2)
                    + (out[2] - p[2]).powi(2);
                if d < best_d {
                    best_d = d;
                    best = *p;
                }
            }
            out[1] = mix(out[1], best[1], pal_strength);
            out[2] = mix(out[2], best[2], pal_strength);
        }
        let rgb = lab_to_srgb(out[0], out[1], out[2]);
        for c in 0..3 {
            px[c] = clamp255(mix(px[c] as f32, rgb[c], amt));
        }
    });
}

pub fn apply_one(frame: &mut Frame, kind: EffectKind, amt: f32, t: f64, state: &mut FxState) {
    use EffectKind::*;
    let (w, h) = (frame.w as f32, frame.h as f32);
    let tf = t as f32;
    match kind {
        Glitch => {
            let step = (t * 12.0).floor() as i64;
            remap(frame, |x, y| {
                let band = (y / (26.0 * detail())).floor() as i64;
                let r = hash01(band, step, 7);
                if r < amt * 0.55 {
                    let off = (hash01(band, step, 8) - 0.5) * 2.0 * amt * w * 0.14;
                    (x + off, y)
                } else {
                    (x, y)
                }
            });
            // faixa com canais trocados de vez em quando
            if hash01(step, 3, 9) < amt * 0.5 {
                let y0 = hash01(step, 4, 9) * h;
                let bh = 10.0 + hash01(step, 5, 9) * h * 0.12;
                color(frame, |_x, y, rgb| {
                    if y >= y0 && y < y0 + bh {
                        [rgb[2], rgb[0], rgb[1]]
                    } else {
                        rgb
                    }
                });
            }
        }
        RgbSplit => {
            let src = frame.clone();
            let dx = (amt * w * 0.035 * (0.7 + 0.3 * (tf * 7.0).sin())).round() as i32;
            let dy = (amt * 6.0 * (tf * 5.0).cos()).round() as i32;
            let (fw, fh) = (frame.w as i32, frame.h as i32);
            frame.data.par_chunks_mut((frame.w * 4) as usize).enumerate().for_each(|(y, row)| {
                let yr = (y as i32 - dy).clamp(0, fh - 1) as usize;
                let yb = (y as i32 + dy).clamp(0, fh - 1) as usize;
                let row_r = &src.data[yr * frame.w as usize * 4..(yr + 1) * frame.w as usize * 4];
                let row_g = &src.data[y * frame.w as usize * 4..(y + 1) * frame.w as usize * 4];
                let row_b = &src.data[yb * frame.w as usize * 4..(yb + 1) * frame.w as usize * 4];
                for x in 0..fw {
                    let i = (x * 4) as usize;
                    row[i] = row_r[((x - dx).clamp(0, fw - 1) * 4) as usize];
                    row[i + 1] = row_g[i + 1];
                    row[i + 2] = row_b[(((x + dx).clamp(0, fw - 1) * 4) + 2) as usize];
                    row[i + 3] = 255;
                }
            });
        }
        Vhs => {
            let bar_y = ((t * 0.35) % 1.3 - 0.15) as f32 * h;
            let step = (t * 24.0).floor() as u64;
            let src = frame.clone();
            let (fw, fh) = (frame.w as i32, frame.h as i32);
            let shift = (amt * 4.0).round() as i32;
            let desat = amt * 0.35;
            frame.data.par_chunks_mut((frame.w * 4) as usize).enumerate().for_each(|(y, row)| {
                let yf = y as f32;
                let in_bar = (yf - bar_y).abs() < h * 0.045;
                // deslocamento da linha inteira (antes: sin por pixel)
                let mut row_off = ((yf * 0.04 + tf * 9.0).sin() * amt * 3.0).round() as i32;
                if in_bar {
                    row_off += ((hash01(y as i64, step as i64, 1) - 0.5) * amt * w * 0.25).round() as i32;
                }
                let src_row = &src.data[(y * frame.w as usize * 4)..((y + 1) * frame.w as usize * 4)];
                let scan = if y % 3 == 0 { 1.0 - amt * 0.35 } else { 1.0 };
                let mut rng = 0x9E3779B97F4A7C15u64
                    ^ (y as u64).wrapping_mul(0xC2B2AE3D27D4EB4F)
                    ^ step.wrapping_mul(0x165667B19E3779F9);
                for x in 0..fw {
                    let sx = x + row_off;
                    let r = src_row[((sx - shift).clamp(0, fw - 1) * 4) as usize] as f32;
                    let g = src_row[((sx.clamp(0, fw - 1) * 4) + 1) as usize] as f32;
                    let b = src_row[(((sx + shift).clamp(0, fw - 1) * 4) + 2) as usize] as f32;
                    let l = lum(r, g, b);
                    rng ^= rng << 13;
                    rng ^= rng >> 7;
                    rng ^= rng << 17;
                    let noise = ((rng >> 40) as f32 * (1.0 / 16_777_216.0) - 0.5) * amt * 70.0;
                    let i = (x * 4) as usize;
                    if in_bar {
                        row[i] = clamp255(mix(r, l, desat) * scan * 0.5 + 90.0 + noise);
                        row[i + 1] = clamp255(mix(g, l, desat) * scan * 0.5 + 90.0 + noise);
                        row[i + 2] = clamp255(mix(b, l, desat) * scan * 0.5 + 90.0 + noise);
                    } else {
                        row[i] = clamp255(mix(r, l, desat) * scan + noise * 0.5);
                        row[i + 1] = clamp255(mix(g, l, desat) * scan + noise * 0.5);
                        row[i + 2] = clamp255(mix(b, l, desat) * scan + noise * 0.5);
                    }
                    row[i + 3] = 255;
                    let _ = fh;
                }
            });
        }
        Datamosh => {
            let step = (t * 6.0).floor() as i64;
            let block = (18.0 + amt * 30.0) * detail();
            remap(frame, |x, y| {
                let bx = (x / block).floor() as i64;
                let by = (y / block).floor() as i64;
                let r = hash01(bx, by, step);
                if r < amt * 0.8 {
                    let ox = (hash01(bx, by, step + 100) - 0.5) * amt * w * 0.22;
                    let oy = (hash01(bx, by, step + 200) - 0.5) * amt * h * 0.10;
                    // borrão horizontal: amostra puxando pra esquerda do bloco
                    (x + ox - (x % block) * amt * 0.7, y + oy)
                } else {
                    (x, y)
                }
            });
            color(frame, |_x, _y, rgb| {
                let levels = mix(24.0, 6.0, amt);
                rgb.map(|v| (v / 255.0 * levels).round() / levels * 255.0)
            });
        }
        Pixelate => {
            let block = (2.0 + amt * amt * 42.0).max(2.0);
            remap(frame, |x, y| {
                (
                    (x / block).floor() * block + block / 2.0,
                    (y / block).floor() * block + block / 2.0,
                )
            });
        }
        Wave => {
            remap(frame, |x, y| {
                (
                    x + (y * 0.035 + tf * 4.2).sin() * amt * 34.0,
                    y + (x * 0.022 + tf * 3.1).cos() * amt * 14.0,
                )
            });
        }
        Shake => {
            let step = (t * 24.0).floor() as i64;
            let dx = (hash01(step, 1, 1) - 0.5) * 2.0 * amt * 38.0;
            let dy = (hash01(step, 2, 1) - 0.5) * 2.0 * amt * 26.0;
            let zoom = 1.0 + amt * 0.10;
            remap(frame, |x, y| {
                (
                    w / 2.0 + (x - w / 2.0) / zoom + dx,
                    h / 2.0 + (y - h / 2.0) / zoom + dy,
                )
            });
        }
        ZoomPulse => {
            let beat = 0.5 + 0.5 * (tf * std::f32::consts::TAU * 2.0).sin();
            let scale = 1.0 + amt * 0.38 * beat;
            remap(frame, |x, y| {
                (
                    w / 2.0 + (x - w / 2.0) / scale,
                    h / 2.0 + (y - h / 2.0) / scale,
                )
            });
        }
        Mirror => {
            let src = frame.clone();
            frame.data.par_chunks_mut((frame.w * 4) as usize).enumerate().for_each(|(y, row)| {
                for x in 0..frame.w as i32 {
                    let orig = src.px(x, y as i32);
                    let mir = src.px(frame.w as i32 - 1 - x, y as i32);
                    let i = (x * 4) as usize;
                    for c in 0..3 {
                        row[i + c] = clamp255(mix(orig[c] as f32, mir[c] as f32, amt));
                    }
                    row[i + 3] = 255;
                }
            });
        }
        Kaleidoscope => {
            let sectors = mix(4.0, 12.0, amt).round().max(3.0);
            remap(frame, |x, y| {
                let dx = x - w / 2.0;
                let dy = y - h / 2.0;
                let r = (dx * dx + dy * dy).sqrt();
                let mut ang = dy.atan2(dx) + tf * 0.15 * amt;
                let sector = std::f32::consts::TAU / sectors;
                ang = ang.rem_euclid(sector);
                if ang > sector / 2.0 {
                    ang = sector - ang;
                }
                (w / 2.0 + r * ang.cos(), h / 2.0 + r * ang.sin())
            });
        }
        Fisheye => {
            remap(frame, |x, y| {
                let nx = (x - w / 2.0) / (w / 2.0);
                let ny = (y - h / 2.0) / (h / 2.0);
                let r2 = nx * nx + ny * ny;
                let f = 1.0 - amt * 0.42 * (1.0 - r2.min(1.0));
                (w / 2.0 + (x - w / 2.0) * f, h / 2.0 + (y - h / 2.0) * f)
            });
        }
        Melt => {
            let step = (t * 3.0).floor() as i64;
            remap(frame, |x, y| {
                let col = (x / 7.0).floor() as i64;
                let drip = hash01(col, step, 5) * amt * h * 0.30;
                let wave = ((x * 0.05) + tf * 1.7).sin() * amt * 10.0;
                (x, y - drip * (y / h) - wave * (y / h))
            });
        }
        Slitscan => {
            remap(frame, |x, y| {
                let off = (x * 0.012 + tf * 2.4).sin() * amt * h * 0.16
                    + (x * 0.045 - tf * 3.7).sin() * amt * h * 0.05;
                (x, y + off)
            });
        }
        Rotate => {
            let ang = (tf * 1.4).sin() * amt * 0.38;
            let (s, c) = ang.sin_cos();
            let zoom = 1.0 + amt * 0.18;
            remap(frame, |x, y| {
                let dx = (x - w / 2.0) / zoom;
                let dy = (y - h / 2.0) / zoom;
                (w / 2.0 + dx * c - dy * s, h / 2.0 + dx * s + dy * c)
            });
        }
        Interlace => {
            let shift = amt * 26.0;
            remap(frame, |x, y| {
                if (y as i32) % 2 == 0 {
                    (x + shift, y)
                } else {
                    (x - shift, y)
                }
            });
            color(frame, |_x, y, rgb| {
                let f = if (y as i32) % 2 == 0 { 1.0 } else { 1.0 - amt * 0.4 };
                rgb.map(|v| v * f)
            });
        }
        Negative => color(frame, |_x, _y, rgb| rgb.map(|v| mix(v, 255.0 - v, amt))),
        Posterize => color(frame, |_x, _y, rgb| {
            let levels = mix(32.0, 3.0, amt).max(2.0);
            rgb.map(|v| mix(v, (v / 255.0 * levels).round() / levels * 255.0, amt.max(0.35)))
        }),
        Threshold => {
            // fixo, sem pulsar: o nível vem do ajuste "Limiar"
            let params = PARAMS.with(|p| p.get());
            let thr = 30.0 + (params[0] / 100.0) * 195.0;
            color(frame, |_x, _y, rgb| {
                let v = if lum(rgb[0], rgb[1], rgb[2]) > thr { 255.0 } else { 0.0 };
                rgb.map(|c| mix(c, v, amt))
            });
        }
        HueRotate => {
            let ang = (amt * 360.0 + tf * 70.0 * amt).to_radians();
            hue_shift(frame, ang);
        }
        Neon => color(frame, |_x, _y, rgb| {
            let l = lum(rgb[0], rgb[1], rgb[2]);
            rgb.map(|v| {
                let sat = l + (v - l) * (1.0 + amt * 1.6);
                let curve = ((sat / 255.0).clamp(0.0, 1.0)).powf(1.0 - amt * 0.35) * 255.0;
                mix(v, curve, amt)
            })
        }),
        Solarize => color(frame, |_x, _y, rgb| {
            let thr = mix(200.0, 70.0, amt);
            rgb.map(|v| if v > thr { mix(v, 255.0 - v, amt) } else { v })
        }),
        DuotonePurple => color(frame, |_x, _y, rgb| {
            let l = lum(rgb[0], rgb[1], rgb[2]) / 255.0;
            // preto -> roxo -> magenta -> branco
            let duo = if l < 0.5 {
                let k = l * 2.0;
                [mix(8.0, 128.0, k), mix(0.0, 20.0, k), mix(24.0, 220.0, k)]
            } else {
                let k = (l - 0.5) * 2.0;
                [mix(128.0, 255.0, k), mix(20.0, 240.0, k), mix(220.0, 255.0, k)]
            };
            [
                mix(rgb[0], duo[0], amt),
                mix(rgb[1], duo[1], amt),
                mix(rgb[2], duo[2], amt),
            ]
        }),
        Sepia => color(frame, |_x, _y, rgb| {
            let s = [
                rgb[0] * 0.393 + rgb[1] * 0.769 + rgb[2] * 0.189,
                rgb[0] * 0.349 + rgb[1] * 0.686 + rgb[2] * 0.168,
                rgb[0] * 0.272 + rgb[1] * 0.534 + rgb[2] * 0.131,
            ];
            [
                mix(rgb[0], s[0], amt),
                mix(rgb[1], s[1], amt),
                mix(rgb[2], s[2], amt),
            ]
        }),
        EdgeNeon => {
            let src = frame.clone();
            frame.data.par_chunks_mut((frame.w * 4) as usize).enumerate().for_each(|(y, row)| {
                for x in 0..frame.w as i32 {
                    let l = |xx: i32, yy: i32| {
                        let p = src.px(xx, yy);
                        lum(p[0] as f32, p[1] as f32, p[2] as f32)
                    };
                    let gx = l(x + 1, y as i32) - l(x - 1, y as i32);
                    let gy = l(x, y as i32 + 1) - l(x, y as i32 - 1);
                    let edge = ((gx * gx + gy * gy).sqrt() * (0.6 + amt * 1.8)).min(255.0);
                    let orig = src.px(x, y as i32);
                    let hue = (tf * 40.0 + x as f32 * 0.15) % 360.0;
                    let neon = hsl(hue, 1.0, 0.6);
                    let i = (x * 4) as usize;
                    for c in 0..3 {
                        let base = orig[c] as f32 * (1.0 - amt * 0.78);
                        row[i + c] = clamp255(base + neon[c] * edge * amt);
                    }
                    row[i + 3] = 255;
                }
            });
        }
        Grain => {
            let step = (t * 24.0).floor() as u64;
            let amp = amt * 110.0;
            frame.data.par_chunks_mut((frame.w * 4) as usize).enumerate().for_each(|(y, row)| {
                // xorshift por linha: ruido deterministico barato
                let mut rng = 0x9E3779B97F4A7C15u64
                    ^ (y as u64).wrapping_mul(0xC2B2AE3D27D4EB4F)
                    ^ step.wrapping_mul(0x165667B19E3779F9);
                for px in row.chunks_exact_mut(4) {
                    rng ^= rng << 13;
                    rng ^= rng >> 7;
                    rng ^= rng << 17;
                    let n = (((rng >> 56) as i32 - 128) * amp as i32) >> 7;
                    px[0] = (px[0] as i32 + n).clamp(0, 255) as u8;
                    px[1] = (px[1] as i32 + n).clamp(0, 255) as u8;
                    px[2] = (px[2] as i32 + n).clamp(0, 255) as u8;
                    px[3] = 255;
                }
            });
        }
        Scanlines => color(frame, |x, y, rgb| {
            let row_f = if (y as i32) % 3 == 2 { 1.0 - amt * 0.55 } else { 1.0 };
            let col_f = 1.0 - amt * 0.18;
            let mut out = rgb;
            out[(x as usize) % 3] *= col_f;
            out.map(|v| v * row_f)
        }),
        Vignette => color(frame, |x, y, rgb| {
            let nx = (x - w / 2.0) / (w / 2.0);
            let ny = (y - h / 2.0) / (h / 2.0);
            let d = (nx * nx + ny * ny) / 2.0;
            let f = 1.0 - amt * 0.85 * d.powf(1.4);
            rgb.map(|v| v * f.max(0.0))
        }),
        ChromaticRadial => {
            let src = frame.clone();
            frame.data.par_chunks_mut((frame.w * 4) as usize).enumerate().for_each(|(y, row)| {
                for x in 0..frame.w as i32 {
                    let dx = x as f32 - w / 2.0;
                    let dy = y as f32 - h / 2.0;
                    let k = amt * 0.07;
                    let r = src.px((x as f32 + dx * k) as i32, (y as f32 + dy * k) as i32)[0];
                    let g = src.px(x, y as i32)[1];
                    let b = src.px((x as f32 - dx * k) as i32, (y as f32 - dy * k) as i32)[2];
                    let i = (x * 4) as usize;
                    row[i] = r; row[i + 1] = g; row[i + 2] = b; row[i + 3] = 255;
                }
            });
        }
        VhsJitter => {
            let step = (t * 24.0).floor() as i64;
            let dy = (hash01(step, 11, 1) - 0.5) * amt * 22.0;
            let roll = if hash01(step, 12, 1) < amt * 0.25 { amt * h * 0.2 } else { 0.0 };
            remap(frame, |x, y| {
                let wobble = (y * 0.08 + tf * 22.0).sin() * amt * 5.0;
                (x + wobble, y + dy + roll)
            });
            // ruído de head-switching na parte de baixo da fita
            color(frame, |x, y, rgb| {
                if y > h * (1.0 - 0.06 * amt) {
                    let n = hash01(x as i64, y as i64, step) * 255.0;
                    [n, n, n]
                } else {
                    rgb
                }
            });
        }
        Databending => {
            let step = (t * 4.0).floor() as i64;
            color(frame, |x, y, rgb| {
                let bx = (x / 36.0).floor() as i64;
                let by = (y / 36.0).floor() as i64;
                let r = hash01(bx, by, step);
                if r < amt * 0.6 {
                    match (r * 10.0) as i32 % 3 {
                        0 => [rgb[1], rgb[2], rgb[0]],
                        1 => [255.0 - rgb[0], rgb[1], 255.0 - rgb[2]],
                        _ => [rgb[2], rgb[0], rgb[1]],
                    }
                } else {
                    rgb
                }
            });
        }
        PixelSort => {
            let thr = mix(215.0, 55.0, amt) + (tf * 1.7).sin() * 25.0;
            let width = frame.w as usize;
            frame.data.par_chunks_mut(width * 4).for_each(|row| {
                let mut x = 0usize;
                while x < width {
                    let lum_at = |xx: usize| {
                        let i = xx * 4;
                        lum(row[i] as f32, row[i + 1] as f32, row[i + 2] as f32)
                    };
                    if lum_at(x) > thr {
                        let start = x;
                        while x < width && lum_at(x) > thr {
                            x += 1;
                        }
                        let mut seg: Vec<[u8; 4]> = (start..x)
                            .map(|xx| {
                                let i = xx * 4;
                                [row[i], row[i + 1], row[i + 2], 255]
                            })
                            .collect();
                        seg.sort_by(|a, b| {
                            lum(b[0] as f32, b[1] as f32, b[2] as f32)
                                .partial_cmp(&lum(a[0] as f32, a[1] as f32, a[2] as f32))
                                .unwrap()
                        });
                        for (j, px) in seg.iter().enumerate() {
                            let i = (start + j) * 4;
                            row[i..i + 4].copy_from_slice(px);
                        }
                    } else {
                        x += 1;
                    }
                }
            });
        }
        Ripple => {
            remap(frame, |x, y| {
                let dx = x - w / 2.0;
                let dy = y - h / 2.0;
                let r = (dx * dx + dy * dy).sqrt().max(1.0);
                let off = (r * 0.055 - tf * 6.0).sin() * amt * 16.0;
                (x + dx / r * off, y + dy / r * off)
            });
        }
        Twirl => {
            remap(frame, |x, y| {
                let dx = x - w / 2.0;
                let dy = y - h / 2.0;
                let r = (dx * dx + dy * dy).sqrt();
                let max_r = (w.min(h)) * 0.55;
                let fall = (1.0 - r / max_r).clamp(0.0, 1.0);
                let ang = fall * fall * amt * 2.6 + tf * 0.1 * amt;
                let (s, c) = ang.sin_cos();
                (w / 2.0 + dx * c - dy * s, h / 2.0 + dx * s + dy * c)
            });
        }
        Warp => {
            remap(frame, |x, y| {
                (
                    x + (y * 0.021 + tf * 1.9).sin() * amt * 30.0
                        + ((x + y) * 0.011 - tf * 1.3).sin() * amt * 18.0,
                    y + (x * 0.017 - tf * 1.6).cos() * amt * 24.0
                        + ((x - y) * 0.009 + tf).sin() * amt * 14.0,
                )
            });
        }
        Bulge | Pinch => {
            let sign = if kind == Bulge { -1.0 } else { 1.0 };
            remap(frame, |x, y| {
                let dx = x - w / 2.0;
                let dy = y - h / 2.0;
                let r2 = (dx * dx + dy * dy) / ((w / 2.0) * (w / 2.0));
                let f = 1.0 + sign * amt * 0.55 * (-r2 * 2.2).exp();
                (w / 2.0 + dx * f, h / 2.0 + dy * f)
            });
        }
        Fragment => {
            let step = (t * 3.0).floor() as i64;
            let block = 26.0 + amt * 54.0;
            remap(frame, |x, y| {
                let bx = (x / block).floor() as i64;
                let by = (y / block).floor() as i64;
                let ox = (hash01(bx, by, step) - 0.5) * amt * block * 1.6;
                let oy = (hash01(bx, by, step + 50) - 0.5) * amt * block * 1.2;
                (x + ox, y + oy)
            });
        }
        Shatter => {
            let step = (t * 2.0).floor() as i64;
            let cell = 34.0 + amt * 60.0;
            remap(frame, |x, y| {
                let bx = (x / cell).floor() as i64;
                let by = (y / cell).floor() as i64;
                let ox = (hash01(bx, by, step) - 0.5) * amt * 26.0;
                let oy = (hash01(bx, by, step + 9) - 0.5) * amt * 26.0;
                (x + ox, y + oy)
            });
            color(frame, |x, y, rgb| {
                let ex = (x % cell).min(cell - x % cell);
                let ey = (y % cell).min(cell - y % cell);
                if ex < 1.6 || ey < 1.6 {
                    rgb.map(|v| v * (1.0 - amt * 0.75))
                } else {
                    rgb
                }
            });
        }
        Stretch => {
            remap(frame, |x, y| {
                let band = (-((y - h / 2.0) / (h * 0.24)).powi(2)).exp();
                let f = 1.0 - amt * 0.62 * band;
                (w / 2.0 + (x - w / 2.0) * f, y)
            });
        }
        PerspectiveGlitch => {
            let step = (t * 5.0).floor() as i64;
            let dir = if hash01(step, 1, 6) < 0.5 { 1.0 } else { -1.0 };
            remap(frame, |x, y| {
                (x + (y / h - 0.5) * amt * w * 0.4 * dir, y)
            });
        }
        Displacement => {
            let step = (t * 8.0).floor() as i64;
            remap(frame, |x, y| {
                let bx = (x / 22.0).floor() as i64;
                let by = (y / 22.0).floor() as i64;
                (
                    x + (hash01(bx, by, step) - 0.5) * amt * 74.0,
                    y + (hash01(bx, by, step + 31) - 0.5) * amt * 54.0,
                )
            });
        }
        Tear => {
            let tear_y = h * (0.5 + 0.35 * (tf * 0.9).sin());
            remap(frame, |x, y| {
                if y < tear_y {
                    (x - amt * w * 0.09, y)
                } else {
                    (x + amt * w * 0.09, y)
                }
            });
        }
        SignalCorruption => {
            let step = (t * 18.0).floor() as i64;
            remap(frame, |x, y| {
                let row = y as i64;
                if hash01(row, step, 4) < amt * 0.4 {
                    (x + (hash01(row, step, 5) - 0.5) * amt * w * 0.3, y)
                } else {
                    (x, y)
                }
            });
            color(frame, |x, y, rgb| {
                let n = hash01(x as i64, y as i64, step);
                if n > 1.0 - amt * 0.06 {
                    [255.0, 46.0, 166.0]
                } else if n < amt * 0.04 {
                    [34.0, 211.0, 238.0]
                } else {
                    rgb
                }
            });
        }
        Holographic => {
            let src = frame.clone();
            frame.data.par_chunks_mut((frame.w * 4) as usize).enumerate().for_each(|(y, row)| {
                for x in 0..frame.w as i32 {
                    let orig = src.px(x, y as i32);
                    let ghost = src.px(x, y as i32 + (amt * 14.0) as i32);
                    let flicker = 0.85 + 0.15 * (tf * 31.0).sin();
                    let scan = if y % 3 == 0 { 1.0 - amt * 0.45 } else { 1.0 };
                    let i = (x * 4) as usize;
                    row[i] = clamp255((orig[0] as f32 * (1.0 - amt * 0.55) + ghost[0] as f32 * amt * 0.2) * scan * flicker);
                    row[i + 1] = clamp255((orig[1] as f32 + ghost[1] as f32 * amt * 0.35) * scan * flicker);
                    row[i + 2] = clamp255((orig[2] as f32 + 60.0 * amt + ghost[2] as f32 * amt * 0.35) * scan * flicker);
                    row[i + 3] = 255;
                }
            });
        }
        CompressionArtifacts => {
            apply_one(frame, Pixelate, amt * 0.30, t, state);
            let step = (t * 10.0).floor() as i64;
            color(frame, |x, y, rgb| {
                let levels = mix(20.0, 5.0, amt);
                let bx = (x / 16.0).floor() as i64;
                let by = (y / 16.0).floor() as i64;
                let mosquito = (hash01(bx, by, step) - 0.5) * amt * 36.0;
                rgb.map(|v| (v / 255.0 * levels).round() / levels * 255.0 + mosquito)
            });
        }
        GlitchBars => {
            let step = (t * 9.0).floor() as i64;
            color(frame, |_x, y, rgb| {
                let band = (y / 30.0).floor() as i64;
                let r = hash01(band, step, 21);
                if r < amt * 0.35 {
                    let palette = [[255.0, 46.0, 166.0], [34.0, 211.0, 238.0], [163.0, 230.0, 53.0], [250.0, 204.0, 21.0]];
                    let c = palette[(r * 40.0) as usize % 4];
                    [mix(rgb[0], c[0], amt * 0.75), mix(rgb[1], c[1], amt * 0.75), mix(rgb[2], c[2], amt * 0.75)]
                } else {
                    rgb
                }
            });
        }
        ShuffleLines => {
            let group = 36.0f32;
            let step = (t * 6.0).floor() as i64;
            remap(frame, |x, y| {
                let g = (y / group).floor();
                let shift = (hash01(g as i64, step, 8) * group * amt).floor();
                let within = (y - g * group + shift).rem_euclid(group);
                (x, g * group + within)
            });
        }
        Acid => {
            apply_one(frame, Wave, amt * 0.55, t, state);
            hue_shift(frame, (amt * 240.0 + tf * 90.0 * amt).to_radians());
            apply_one(frame, Posterize, amt * 0.6, t, state);
            apply_one(frame, Neon, amt * 0.7, t, state);
        }
        HueByLine => {
            // matriz de matiz pré-calculada por linha
            let mats: Vec<[[f32; 3]; 3]> = (0..frame.h)
                .map(|y| hue_matrix((y as f32 * amt * 1.6 + tf * 80.0 * amt).to_radians()))
                .collect();
            color(frame, |_x, y, rgb| {
                let m = &mats[(y as usize).min(mats.len() - 1)];
                [
                    rgb[0] * m[0][0] + rgb[1] * m[0][1] + rgb[2] * m[0][2],
                    rgb[0] * m[1][0] + rgb[1] * m[1][1] + rgb[2] * m[1][2],
                    rgb[0] * m[2][0] + rgb[1] * m[2][1] + rgb[2] * m[2][2],
                ]
            });
        }
        ChannelSwap => color(frame, |_x, _y, rgb| {
            [
                mix(rgb[0], rgb[2], amt),
                mix(rgb[1], rgb[0], amt),
                mix(rgb[2], rgb[1], amt),
            ]
        }),
        // ------------------------------------------------ só vídeo
        Echo => {
            if let Some(prev) = &state.prev {
                if prev.w == frame.w && prev.h == frame.h {
                    let k = amt * 0.78;
                    frame.data.par_chunks_mut(4).zip(prev.data.par_chunks(4)).for_each(|(p, q)| {
                        for c in 0..3 {
                            p[c] = clamp255(mix(p[c] as f32, q[c] as f32, k));
                        }
                    });
                }
            }
        }
        GhostBlend => {
            if let Some(prev) = &state.prev {
                if prev.w == frame.w && prev.h == frame.h {
                    let src = prev.clone();
                    let off = (amt * 18.0) as i32;
                    frame.data.par_chunks_mut((frame.w * 4) as usize).enumerate().for_each(|(y, row)| {
                        for x in 0..frame.w as i32 {
                            let g = src.px(x + off, y as i32);
                            let i = (x * 4) as usize;
                            for c in 0..3 {
                                row[i + c] = clamp255(mix(row[i + c] as f32, g[c] as f32, amt * 0.5));
                            }
                        }
                    });
                }
            }
        }
        FeedbackZoom => {
            if let Some(prev) = &state.prev {
                if prev.w == frame.w && prev.h == frame.h {
                    let src = prev.clone();
                    let scale = 1.0 + amt * 0.055;
                    let k = amt * 0.82;
                    frame.data.par_chunks_mut((frame.w * 4) as usize).enumerate().for_each(|(y, row)| {
                        for x in 0..frame.w as i32 {
                            let sx = w / 2.0 + (x as f32 - w / 2.0) / scale;
                            let sy = h / 2.0 + (y as f32 - h / 2.0) / scale;
                            let g = src.px(sx as i32, sy as i32);
                            let i = (x * 4) as usize;
                            for c in 0..3 {
                                row[i + c] = clamp255(mix(row[i + c] as f32, g[c] as f32, k));
                            }
                        }
                    });
                }
            }
        }
        GrossBeatFx => {
            // tempo remapeado por preset, com buffer de atraso de
            // 1 ciclo p/ qualquer padrão (inclusive "futuro") sair exato
            let params = PARAMS.with(|p| p.get());
            let preset = gross_beat_index(params[0]);
            let cycle = 0.25 + (params[1] / 100.0) * 0.75; // 0,25s–1s
            let phase = ((t / cycle as f64) % 1.0) as f32;
            match gross_beat_phase(preset, phase) {
                None => {
                    for px in frame.data.chunks_exact_mut(4) {
                        px[0] = 0;
                        px[1] = 0;
                        px[2] = 0;
                    }
                }
                Some(src) => {
                    // clássicos: buffer de 1 ciclo; extremos: 3
                    // ciclos, pra fonte -2..+3 sair exata do buffer
                    let delay = if preset >= 30 { 3.0 } else { 1.0 };
                    let back_secs = ((phase - src + delay) * cycle).max(0.0);
                    let fps = if state.frame_dt > 0.0 {
                        1.0 / state.frame_dt
                    } else {
                        30.0
                    };
                    let back = (back_secs as f64 * fps).round() as usize;
                    // CORTE SECO: substitui o frame inteiro pelo frame
                    // limpo da fonte, sem misturar com o atual (nada de
                    // fantasma/overlapping, igual ao Gross Beat de verdade)
                    let _ = amt;
                    if back > 0 && !state.raw_history.is_empty() {
                        let idx = state.raw_history.len().saturating_sub(back);
                        if let Some(old) = state.raw_history.get(idx) {
                            if old.w == frame.w && old.h == frame.h {
                                frame.data.copy_from_slice(&old.data);
                            }
                        }
                    }
                }
            }
        }
        Stutter => {
            let period = (2.0 + amt * 11.0).round() as u64;
            if state.count % period == 0 || state.held.is_none() {
                state.held = Some(frame.clone());
            } else if let Some(held) = &state.held {
                if held.w == frame.w && held.h == frame.h {
                    frame.data.copy_from_slice(&held.data);
                }
            }
        }
        TemporalSlitscan => {
            if !state.history.is_empty() {
                let hist: Vec<Frame> = state.history.iter().cloned().collect();
                let n = hist.len();
                frame.data.par_chunks_mut((frame.w * 4) as usize).enumerate().for_each(|(y, row)| {
                    for x in 0..frame.w as i32 {
                        let idx = ((x as f32 / w) * n as f32) as usize;
                        let src = &hist[idx.min(n - 1)];
                        if src.w != frame.w || src.h != frame.h {
                            continue;
                        }
                        let p = src.px(x, y as i32);
                        let i = (x * 4) as usize;
                        for c in 0..3 {
                            row[i + c] = clamp255(mix(row[i + c] as f32, p[c] as f32, amt));
                        }
                    }
                });
            }
        }
        Strobe => {
            let freq = 2.0 + amt * 11.0;
            let on = (tf * freq).fract() < 0.5;
            let f = if on { 1.0 + amt * 0.9 } else { 1.0 - amt * 0.55 };
            color(frame, |_x, _y, rgb| rgb.map(|v| v * f));
        }
        Flicker => {
            let step = (t * 24.0).floor() as i64;
            let f = 1.0 + (hash01(step, 7, 7) - 0.5) * amt * 0.85;
            color(frame, |_x, _y, rgb| rgb.map(|v| v * f));
        }
        RollingShutter => {
            remap(frame, |x, y| {
                let skew = (y / h) * amt * w * 0.14 * (tf * 2.6).sin();
                let wob = (y * 0.05 + tf * 9.0).sin() * amt * 6.0;
                (x + skew + wob, y)
            });
        }
        ZoomBlur => {
            let src = frame.clone();
            frame.data.par_chunks_mut((frame.w * 4) as usize).enumerate().for_each(|(y, row)| {
                for x in 0..frame.w as i32 {
                    let mut acc = [0f32; 3];
                    let steps = 7;
                    for s in 0..steps {
                        let k = 1.0 - (s as f32 / steps as f32) * amt * 0.22;
                        let sx = w / 2.0 + (x as f32 - w / 2.0) * k;
                        let sy = h / 2.0 + (y as f32 - h / 2.0) * k;
                        let p = src.px(sx as i32, sy as i32);
                        for c in 0..3 {
                            acc[c] += p[c] as f32 / steps as f32;
                        }
                    }
                    let i = (x * 4) as usize;
                    row[i] = clamp255(acc[0]);
                    row[i + 1] = clamp255(acc[1]);
                    row[i + 2] = clamp255(acc[2]);
                    row[i + 3] = 255;
                }
            });
        }
        MotionBlur => {
            let src = frame.clone();
            let len = (amt * 34.0).max(1.0);
            frame.data.par_chunks_mut((frame.w * 4) as usize).enumerate().for_each(|(y, row)| {
                for x in 0..frame.w as i32 {
                    let mut acc = [0f32; 3];
                    let steps = 8;
                    for s in 0..steps {
                        let p = src.px(x - (len * s as f32 / steps as f32) as i32, y as i32);
                        for c in 0..3 {
                            acc[c] += p[c] as f32 / steps as f32;
                        }
                    }
                    let i = (x * 4) as usize;
                    row[i] = clamp255(acc[0]);
                    row[i + 1] = clamp255(acc[1]);
                    row[i + 2] = clamp255(acc[2]);
                    row[i + 3] = 255;
                }
            });
        }
        // ------------------------------------------------ cor / ajustes
        Tritone => color(frame, |_x, _y, rgb| {
            let l = lum(rgb[0], rgb[1], rgb[2]) / 255.0;
            let g = gradient(&[[10.0, 0.0, 40.0], [139.0, 92.0, 246.0], [34.0, 211.0, 238.0], [255.0, 255.0, 255.0]], l);
            [mix(rgb[0], g[0], amt), mix(rgb[1], g[1], amt), mix(rgb[2], g[2], amt)]
        }),
        GradientMap => color(frame, |_x, _y, rgb| {
            let l = lum(rgb[0], rgb[1], rgb[2]) / 255.0;
            let g = gradient(&[[18.0, 0.0, 47.0], [123.0, 47.0, 247.0], [255.0, 46.0, 166.0], [255.0, 233.0, 94.0]], l);
            [mix(rgb[0], g[0], amt), mix(rgb[1], g[1], amt), mix(rgb[2], g[2], amt)]
        }),
        Sobel => {
            let src = frame.clone();
            frame.data.par_chunks_mut((frame.w * 4) as usize).enumerate().for_each(|(y, row)| {
                for x in 0..frame.w as i32 {
                    let l = |xx: i32, yy: i32| {
                        let p = src.px(xx, yy);
                        lum(p[0] as f32, p[1] as f32, p[2] as f32)
                    };
                    let gx = -l(x - 1, y as i32 - 1) - 2.0 * l(x - 1, y as i32) - l(x - 1, y as i32 + 1)
                        + l(x + 1, y as i32 - 1) + 2.0 * l(x + 1, y as i32) + l(x + 1, y as i32 + 1);
                    let gy = -l(x - 1, y as i32 - 1) - 2.0 * l(x, y as i32 - 1) - l(x + 1, y as i32 - 1)
                        + l(x - 1, y as i32 + 1) + 2.0 * l(x, y as i32 + 1) + l(x + 1, y as i32 + 1);
                    let edge = ((gx * gx + gy * gy).sqrt() * (0.4 + amt)).min(255.0);
                    let i = (x * 4) as usize;
                    for c in 0..3 {
                        row[i + c] = clamp255(mix(row[i + c] as f32, edge, amt));
                    }
                    row[i + 3] = 255;
                }
            });
        }
        Emboss => {
            let src = frame.clone();
            frame.data.par_chunks_mut((frame.w * 4) as usize).enumerate().for_each(|(y, row)| {
                for x in 0..frame.w as i32 {
                    let l = |xx: i32, yy: i32| {
                        let p = src.px(xx, yy);
                        lum(p[0] as f32, p[1] as f32, p[2] as f32)
                    };
                    let v = 128.0 - 2.0 * l(x - 1, y as i32 - 1) - l(x, y as i32 - 1) - l(x - 1, y as i32)
                        + l(x + 1, y as i32) + l(x, y as i32 + 1) + 2.0 * l(x + 1, y as i32 + 1);
                    let i = (x * 4) as usize;
                    for c in 0..3 {
                        row[i + c] = clamp255(mix(row[i + c] as f32, v, amt));
                    }
                    row[i + 3] = 255;
                }
            });
        }
        ExposureFx => {
            let gain = 2.0f32.powf((amt - 0.5) * 4.0);
            color(frame, |_x, _y, rgb| rgb.map(|v| v * gain));
        }
        LevelsFx => color(frame, |_x, _y, rgb| {
            let black = amt * 90.0;
            let white = 255.0 - amt * 60.0;
            rgb.map(|v| (v - black) / (white - black) * 255.0)
        }),
        CurvesFx => color(frame, |_x, _y, rgb| {
            rgb.map(|v| {
                let x = v / 255.0;
                let s = x * x * (3.0 - 2.0 * x);
                mix(v, s * 255.0, amt)
            })
        }),
        ColorBalanceFx => color(frame, |_x, _y, rgb| {
            let l = lum(rgb[0], rgb[1], rgb[2]) / 255.0;
            let shadow = (1.0 - l).powi(2) * amt;
            let high = l.powi(2) * amt;
            [
                rgb[0] + shadow * 46.0 - high * 18.0,
                rgb[1] - shadow * 14.0 + high * 30.0,
                rgb[2] + shadow * 84.0 + high * 44.0,
            ]
        }),
        RecolorFx => {
            // matiz e saturação vêm do círculo de cores (params)
            let params = PARAMS.with(|p| p.get());
            let hue = params[0] / 100.0 * 360.0;
            let sat = (params[1] / 100.0).clamp(0.0, 1.0);
            color(frame, |_x, _y, rgb| {
                let l = lum(rgb[0], rgb[1], rgb[2]) / 255.0;
                let c = hsl(hue, sat, l.clamp(0.03, 0.97));
                [
                    mix(rgb[0], c[0] * 255.0, amt),
                    mix(rgb[1], c[1] * 255.0, amt),
                    mix(rgb[2], c[2] * 255.0, amt),
                ]
            });
        }
        TemperatureFx => {
            let temp = (amt - 0.5) * 2.0;
            color(frame, |_x, _y, rgb| {
                [rgb[0] * (1.0 + temp * 0.32), rgb[1], rgb[2] * (1.0 - temp * 0.32)]
            });
        }
        VibranceFx => color(frame, |_x, _y, rgb| {
            let l = lum(rgb[0], rgb[1], rgb[2]);
            let maxc = rgb.iter().cloned().fold(0.0f32, f32::max);
            let minc = rgb.iter().cloned().fold(255.0f32, f32::min);
            let f = 1.0 + amt * 1.5 * (1.0 - (maxc - minc) / 255.0);
            rgb.map(|v| l + (v - l) * f)
        }),
        BlackWhiteFx => color(frame, |_x, _y, rgb| {
            let v = rgb[0] * 0.4 + rgb[1] * 0.45 + rgb[2] * 0.15;
            rgb.map(|c| mix(c, v, amt))
        }),
        DesaturateFx => color(frame, |_x, _y, rgb| {
            let v = lum(rgb[0], rgb[1], rgb[2]);
            rgb.map(|c| mix(c, v, amt))
        }),
        PhotoFilterFx => color(frame, |_x, _y, rgb| {
            [
                mix(rgb[0], rgb[0] * 1.14 + 14.0, amt),
                mix(rgb[1], rgb[1] * 0.96, amt),
                mix(rgb[2], rgb[2] * 0.74, amt),
            ]
        }),
        ChannelMixerFx => color(frame, |_x, _y, rgb| {
            let m = [
                [mix(1.0, 0.2, amt), mix(0.0, 0.7, amt), mix(0.0, 0.3, amt)],
                [mix(0.0, 0.5, amt), mix(1.0, 0.4, amt), mix(0.0, 0.2, amt)],
                [mix(0.0, 0.8, amt), mix(0.0, 0.2, amt), mix(1.0, 0.5, amt)],
            ];
            [
                rgb[0] * m[0][0] + rgb[1] * m[0][1] + rgb[2] * m[0][2],
                rgb[0] * m[1][0] + rgb[1] * m[1][1] + rgb[2] * m[1][2],
                rgb[0] * m[2][0] + rgb[1] * m[2][1] + rgb[2] * m[2][2],
            ]
        }),
        SelectiveColorFx => color(frame, |_x, _y, rgb| {
            let redness = ((rgb[0] - rgb[1].max(rgb[2])) / 255.0).clamp(0.0, 1.0);
            let l = lum(rgb[0], rgb[1], rgb[2]);
            let f = 1.0 + amt * 1.6 * redness;
            rgb.map(|v| l + (v - l) * f)
        }),
        ShadowsHighlightsFx => color(frame, |_x, _y, rgb| {
            let l = lum(rgb[0], rgb[1], rgb[2]) / 255.0;
            let lift = amt * 78.0 * (1.0 - l).powi(2) - amt * 46.0 * l.powi(3);
            rgb.map(|v| v + lift)
        }),
        HdrFx => {
            let blurred = blurred_copy(frame, 2);
            frame.data.par_chunks_mut(4).zip(blurred.data.par_chunks(4)).for_each(|(p, q)| {
                for c in 0..3 {
                    let detail = p[c] as f32 - q[c] as f32;
                    let x = p[c] as f32 / 255.0;
                    let curve = x.powf(1.0 - amt * 0.35) * 255.0;
                    p[c] = clamp255(mix(p[c] as f32, curve + detail * amt * 1.4, amt));
                }
            });
        }
        EqualizeFx => {
            let mut hist = [0u64; 256];
            for px in frame.data.chunks(4) {
                hist[lum(px[0] as f32, px[1] as f32, px[2] as f32) as usize] += 1;
            }
            let total = (frame.w * frame.h) as f64;
            let mut cdf = [0f32; 256];
            let mut acc = 0u64;
            for i in 0..256 {
                acc += hist[i];
                cdf[i] = (acc as f64 / total * 255.0) as f32;
            }
            color(frame, |_x, _y, rgb| {
                let l = lum(rgb[0], rgb[1], rgb[2]).max(1.0);
                let target = cdf[(l as usize).min(255)];
                let ratio = mix(1.0, target / l, amt);
                rgb.map(|v| v * ratio)
            });
        }
        QuantizeFx => color(frame, |_x, _y, rgb| {
            let levels = mix(14.0, 2.0, amt).max(2.0);
            rgb.map(|v| (v / 255.0 * (levels - 1.0)).round() / (levels - 1.0) * 255.0)
        }),
        GameBoyPalette => color(frame, |_x, _y, rgb| {
            let l = lum(rgb[0], rgb[1], rgb[2]) / 255.0;
            let palette = [[15.0, 56.0, 15.0], [48.0, 98.0, 48.0], [139.0, 172.0, 15.0], [155.0, 188.0, 15.0]];
            let idx = ((l * 4.0) as usize).min(3);
            let c = palette[idx];
            [mix(rgb[0], c[0], amt), mix(rgb[1], c[1], amt), mix(rgb[2], c[2], amt)]
        }),
        CgaPalette => {
            const PALETTE: [[f32; 3]; 16] = [
                [0.0, 0.0, 0.0], [0.0, 0.0, 170.0], [0.0, 170.0, 0.0], [0.0, 170.0, 170.0],
                [170.0, 0.0, 0.0], [170.0, 0.0, 170.0], [170.0, 85.0, 0.0], [170.0, 170.0, 170.0],
                [85.0, 85.0, 85.0], [85.0, 85.0, 255.0], [85.0, 255.0, 85.0], [85.0, 255.0, 255.0],
                [255.0, 85.0, 85.0], [255.0, 85.0, 255.0], [255.0, 255.0, 85.0], [255.0, 255.0, 255.0],
            ];
            color(frame, |_x, _y, rgb| {
                let mut best = PALETTE[0];
                let mut best_d = f32::MAX;
                for c in PALETTE {
                    let d = (rgb[0] - c[0]).powi(2) + (rgb[1] - c[1]).powi(2) + (rgb[2] - c[2]).powi(2);
                    if d < best_d {
                        best_d = d;
                        best = c;
                    }
                }
                [mix(rgb[0], best[0], amt), mix(rgb[1], best[1], amt), mix(rgb[2], best[2], amt)]
            });
        }
        DitherBayer => {
            const BAYER: [[f32; 4]; 4] = [
                [0.0, 8.0, 2.0, 10.0],
                [12.0, 4.0, 14.0, 6.0],
                [3.0, 11.0, 1.0, 9.0],
                [15.0, 7.0, 13.0, 5.0],
            ];
            color(frame, |x, y, rgb| {
                let b = (BAYER[(y as usize) % 4][(x as usize) % 4] / 16.0 - 0.5) * amt * 110.0;
                let levels = mix(10.0, 3.0, amt).max(2.0);
                rgb.map(|v| ((v + b) / 255.0 * (levels - 1.0)).round() / (levels - 1.0) * 255.0)
            });
        }
        DitherFloyd => {
            // Floyd–Steinberg 1-bit (serial, mas rápido em release)
            let (fw, fh) = (frame.w as usize, frame.h as usize);
            let mut buf: Vec<f32> = frame
                .data
                .chunks(4)
                .map(|p| lum(p[0] as f32, p[1] as f32, p[2] as f32))
                .collect();
            for y in 0..fh {
                for x in 0..fw {
                    let i = y * fw + x;
                    let old = buf[i];
                    let new = if old > 128.0 { 255.0 } else { 0.0 };
                    let err = old - new;
                    buf[i] = new;
                    if x + 1 < fw {
                        buf[i + 1] += err * 7.0 / 16.0;
                    }
                    if y + 1 < fh {
                        if x > 0 {
                            buf[i + fw - 1] += err * 3.0 / 16.0;
                        }
                        buf[i + fw] += err * 5.0 / 16.0;
                        if x + 1 < fw {
                            buf[i + fw + 1] += err / 16.0;
                        }
                    }
                }
            }
            frame.data.par_chunks_mut(4).zip(buf.par_iter()).for_each(|(p, v)| {
                for c in 0..3 {
                    p[c] = clamp255(mix(p[c] as f32, *v, amt));
                }
            });
        }
        Halftone => {
            let src = frame.clone();
            let cell = 5.0 + amt * 11.0;
            frame.data.par_chunks_mut((frame.w * 4) as usize).enumerate().for_each(|(y, row)| {
                for x in 0..frame.w as i32 {
                    let cx = ((x as f32 / cell).floor() + 0.5) * cell;
                    let cy = ((y as f32 / cell).floor() + 0.5) * cell;
                    let center = src.px(cx as i32, cy as i32);
                    let darkness = 1.0 - lum(center[0] as f32, center[1] as f32, center[2] as f32) / 255.0;
                    let dist = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
                    let radius = darkness.sqrt() * cell * 0.52;
                    let i = (x * 4) as usize;
                    let orig = src.px(x, y as i32);
                    let target = if dist < radius { [12.0, 12.0, 18.0] } else { [245.0, 242.0, 235.0] };
                    for c in 0..3 {
                        row[i + c] = clamp255(mix(orig[c] as f32, target[c], amt));
                    }
                    row[i + 3] = 255;
                }
            });
        }
        Ascii => {
            let src = frame.clone();
            let cell_w = (7.0 + amt * 7.0).round();
            let cell_h = cell_w * 1.55;
            let mut canvas = Frame::new(frame.w, frame.h);
            for p in canvas.data.chunks_mut(4) {
                p[0] = 4; p[1] = 10; p[2] = 6; p[3] = 255;
            }
            let chars: Vec<char> = " .:-=+*#%@".chars().collect();
            let mut cy = 0.0f32;
            while cy < h {
                let mut cx = 0.0f32;
                while cx < w {
                    let p = src.px((cx + cell_w / 2.0) as i32, (cy + cell_h / 2.0) as i32);
                    let l = lum(p[0] as f32, p[1] as f32, p[2] as f32) / 255.0;
                    let ch = chars[((l * (chars.len() - 1) as f32) as usize).min(chars.len() - 1)];
                    if ch != ' ' {
                        let scale = (cell_w / 5.0).max(1.0);
                        font::draw_char(&mut canvas.data, frame.w, frame.h, ch, cx, cy, scale, [74, 255, 140]);
                    }
                    cx += cell_w;
                }
                cy += cell_h;
            }
            frame.data.par_chunks_mut(4).zip(canvas.data.par_chunks(4)).for_each(|(p, q)| {
                for c in 0..3 {
                    p[c] = clamp255(mix(p[c] as f32, q[c] as f32, amt));
                }
            });
        }
        ChannelRed | ChannelGreen | ChannelBlue => {
            let keep = match kind {
                ChannelRed => 0,
                ChannelGreen => 1,
                _ => 2,
            };
            color(frame, |_x, _y, rgb| {
                let mut out = rgb;
                for c in 0..3 {
                    if c != keep {
                        out[c] *= 1.0 - amt;
                    }
                }
                out
            });
        }
        ChromaKey => {
            // cor-chave por matiz (círculo de cores), tolerância e
            // suavidade: onde é a cor, vira transparente (alpha 0)
            let params = PARAMS.with(|p| p.get());
            let key_hue = params[0] / 100.0; // 0..1
            let tol = 0.02 + (params[1] / 100.0) * 0.30;
            let soft = 0.01 + (params[2] / 100.0) * 0.25;
            frame.data.par_chunks_mut(4).for_each(|px| {
                let (h, sat, _l) = rgb_to_hsl(px[0] as f32, px[1] as f32, px[2] as f32);
                let mut dh = (h - key_hue).abs();
                if dh > 0.5 {
                    dh = 1.0 - dh;
                }
                // cor dessaturada não é chave (protege pele/cinza)
                let sat_factor = ((sat - 0.15) / 0.35).clamp(0.0, 1.0);
                let keyness = (1.0 - ((dh - tol) / soft).clamp(0.0, 1.0)) * sat_factor;
                let alpha = (1.0 - keyness * amt).clamp(0.0, 1.0);
                px[3] = (px[3] as f32 * alpha) as u8;
            });
        }
        PaletteCopyFx => {
            // Copy Color Grading: sem referência escolhida não
            // faz nada (o painel avisa pra escolher a imagem)
            let reference = PALETTE_REF.with(|p| p.borrow().clone());
            if let Some(reference) = reference {
                let params = PARAMS.with(|p| p.get());
                apply_palette_copy(frame, amt, params, &reference);
            }
        }
        BlurFx => {
            let passes = (amt * 7.0).round() as usize;
            for _ in 0..passes.max(1) {
                blur_pass(frame);
            }
        }
        SharpenFx => {
            let blurred = blurred_copy(frame, 1);
            frame.data.par_chunks_mut(4).zip(blurred.data.par_chunks(4)).for_each(|(p, q)| {
                for c in 0..3 {
                    p[c] = clamp255(p[c] as f32 + (p[c] as f32 - q[c] as f32) * amt * 2.2);
                }
            });
        }
        // ------------------------------------------------ textura grunge
        FilmGrain => {
            let step = (t * 24.0).floor() as i64;
            color(frame, |x, y, rgb| {
                let n = (hash01(x as i64, y as i64, step) - 0.5) * amt * 64.0;
                let scratch = if hash01(x as i64, 0, step / 12) > 0.997 { amt * 70.0 } else { 0.0 };
                rgb.map(|v| v + n + scratch)
            });
        }
        Crt => {
            remap(frame, |x, y| {
                let nx = (x - w / 2.0) / (w / 2.0);
                let ny = (y - h / 2.0) / (h / 2.0);
                let r2 = nx * nx + ny * ny;
                let f = 1.0 + amt * 0.055 * r2;
                (w / 2.0 + (x - w / 2.0) * f, h / 2.0 + (y - h / 2.0) * f)
            });
            let bar_y = ((t * 0.22) % 1.25 - 0.12) as f32 * h;
            color(frame, |x, y, rgb| {
                let scan = if (y as i32) % 3 == 2 { 1.0 - amt * 0.5 } else { 1.0 };
                let grille = 1.0 - amt * 0.22;
                let mut out = rgb;
                out[(x as usize) % 3] *= grille;
                let bar = if (y - bar_y).abs() < h * 0.05 { 1.0 + amt * 0.25 } else { 1.0 };
                out.map(|v| v * scan * bar)
            });
            apply_one(frame, Vignette, amt * 0.7, t, state);
        }
        TvStatic => {
            let step = (t * 30.0).floor() as i64;
            color(frame, |x, y, rgb| {
                let n = hash01(x as i64, y as i64, step) * 255.0;
                rgb.map(|v| mix(v, n, amt * 0.9))
            });
        }
        DustScratches => {
            let step = (t * 8.0).floor() as i64;
            color(frame, |x, y, rgb| {
                let mut out = rgb;
                // poeira: pontinhos claros/escuros
                let d = hash01((x / 3.0) as i64, (y / 3.0) as i64, step);
                if d > 1.0 - amt * 0.012 {
                    out = [245.0, 240.0, 225.0];
                } else if d < amt * 0.010 {
                    out = [15.0, 12.0, 10.0];
                }
                // arranhões verticais
                if hash01(x as i64, 99, step / 6) > 1.0 - amt * 0.004 {
                    out = out.map(|v| v + amt * 90.0);
                }
                out
            });
        }
        Concrete => color(frame, |x, y, rgb| {
            let blotch = hash01((x / 46.0) as i64, (y / 46.0) as i64, 3);
            let grain = hash01(x as i64, y as i64, 4);
            let tex = 0.55 + blotch * 0.5 + grain * 0.22;
            let l = lum(rgb[0], rgb[1], rgb[2]);
            rgb.map(|v| mix(v, l * tex, amt * 0.8))
        }),
        DirtyPaper => color(frame, |x, y, rgb| {
            let blotch = hash01((x / 60.0) as i64, (y / 60.0) as i64, 5);
            let paper = [238.0, 226.0, 196.0];
            let l = lum(rgb[0], rgb[1], rgb[2]) / 255.0;
            let target = [
                paper[0] * (0.35 + l * 0.75) * (0.85 + blotch * 0.25),
                paper[1] * (0.35 + l * 0.75) * (0.85 + blotch * 0.25),
                paper[2] * (0.35 + l * 0.75) * (0.85 + blotch * 0.25),
            ];
            [mix(rgb[0], target[0], amt), mix(rgb[1], target[1], amt), mix(rgb[2], target[2], amt)]
        }),
        Rust => color(frame, |x, y, rgb| {
            let n = hash01((x / 30.0) as i64, (y / 30.0) as i64, 6) * 0.65
                + hash01(x as i64, y as i64, 7) * 0.35;
            if n > 1.0 - amt * 0.55 {
                let rust = [mix(96.0, 196.0, n), mix(44.0, 96.0, n), mix(18.0, 40.0, n)];
                let k = ((n - (1.0 - amt * 0.55)) / (amt * 0.55).max(0.01)).clamp(0.0, 1.0);
                [mix(rgb[0], rust[0], k), mix(rgb[1], rust[1], k), mix(rgb[2], rust[2], k)]
            } else {
                rgb
            }
        }),
        XeroxFx => {
            // fixo, sem pulsar: limiar parado e grão congelado (t=0)
            apply_one(frame, Threshold, amt, 0.0, state);
            apply_one(frame, Grain, amt * 0.55, 0.0, state);
        }
        PhotocopyFx => color(frame, |x, y, rgb| {
            let uneven = 0.82 + 0.30 * (x / w) * (1.0 - y / h);
            let l = lum(rgb[0], rgb[1], rgb[2]) * uneven;
            let v = ((l - 128.0) * (1.0 + amt * 0.7) + 140.0).clamp(0.0, 255.0);
            rgb.map(|c| mix(c, v, amt))
        }),
        InkBleed => {
            blur_pass(frame);
            blur_pass(frame);
            color(frame, |_x, _y, rgb| {
                rgb.map(|v| {
                    let x = v / 255.0;
                    let s = x * x * (3.0 - 2.0 * x);
                    mix(v, s * 255.0, amt)
                })
            });
        }
        DistressedEdges => color(frame, |x, y, rgb| {
            let edge_d = (x.min(w - x) / w).min(y.min(h - y) / h) * 2.0;
            let n = hash01((x / 14.0) as i64, (y / 14.0) as i64, 8);
            let wear = ((amt * 0.34 - edge_d) * 3.0 + (n - 0.5) * amt).clamp(0.0, 1.0);
            rgb.map(|v| mix(v, 238.0, wear * 0.85))
        }),
        VintagePrint => {
            apply_one(frame, Sepia, amt * 0.75, t, state);
            color(frame, |_x, _y, rgb| rgb.map(|v| v * (1.0 - amt * 0.22) + amt * 34.0));
            apply_one(frame, Vignette, amt * 0.65, t, state);
            apply_one(frame, FilmGrain, amt * 0.5, t, state);
        }
        BurnedPaper => color(frame, |x, y, rgb| {
            let nx = (x - w / 2.0) / (w / 2.0);
            let ny = (y - h / 2.0) / (h / 2.0);
            let d = (nx * nx + ny * ny).sqrt();
            let n = hash01((x / 26.0) as i64, (y / 26.0) as i64, 9) * 0.22;
            let burn = ((d + n - (1.25 - amt * 0.55)) * 3.2).clamp(0.0, 1.0);
            let char = [mix(120.0, 8.0, burn), mix(66.0, 5.0, burn), mix(24.0, 4.0, burn)];
            [mix(rgb[0], char[0], burn), mix(rgb[1], char[1], burn), mix(rgb[2], char[2], burn)]
        }),
        GrungeOverlay => color(frame, |x, y, rgb| {
            let blotch = hash01((x / 52.0) as i64, (y / 52.0) as i64, 10) * 0.7
                + hash01((x / 13.0) as i64, (y / 13.0) as i64, 11) * 0.3;
            let f = 1.0 - amt * 0.62 * blotch;
            rgb.map(|v| v * f)
        }),

    }
}


fn hue_matrix(ang: f32) -> [[f32; 3]; 3] {
    let (s, c) = ang.sin_cos();
    [
        [0.299 + 0.701 * c + 0.168 * s, 0.587 - 0.587 * c + 0.330 * s, 0.114 - 0.114 * c - 0.5 * s],
        [0.299 - 0.299 * c - 0.328 * s, 0.587 + 0.413 * c + 0.035 * s, 0.114 - 0.114 * c + 0.292 * s],
        [0.299 - 0.3 * c + 1.25 * s, 0.587 - 0.588 * c - 1.05 * s, 0.114 + 0.886 * c - 0.203 * s],
    ]
}

fn gradient(stops: &[[f32; 3]], l: f32) -> [f32; 3] {
    let l = l.clamp(0.0, 1.0);
    let pos = l * (stops.len() - 1) as f32;
    let i = (pos.floor() as usize).min(stops.len() - 2);
    let k = pos - i as f32;
    [
        mix(stops[i][0], stops[i + 1][0], k),
        mix(stops[i][1], stops[i + 1][1], k),
        mix(stops[i][2], stops[i + 1][2], k),
    ]
}

/// Um passe de blur 3x3.
fn blur_pass(frame: &mut Frame) {
    let src = frame.clone();
    frame.data.par_chunks_mut((frame.w * 4) as usize).enumerate().for_each(|(y, row)| {
        for x in 0..frame.w as i32 {
            let mut acc = [0f32; 3];
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let p = src.px(x + dx, y as i32 + dy);
                    for c in 0..3 {
                        acc[c] += p[c] as f32 / 9.0;
                    }
                }
            }
            let i = (x * 4) as usize;
            row[i] = clamp255(acc[0]);
            row[i + 1] = clamp255(acc[1]);
            row[i + 2] = clamp255(acc[2]);
            row[i + 3] = 255;
        }
    });
}

fn blurred_copy(frame: &Frame, passes: usize) -> Frame {
    let mut f = frame.clone();
    for _ in 0..passes {
        blur_pass(&mut f);
    }
    f
}

fn hue_shift(frame: &mut Frame, ang: f32) {
    let m = hue_matrix(ang);
    color(frame, |_x, _y, rgb| {
        [
            rgb[0] * m[0][0] + rgb[1] * m[0][1] + rgb[2] * m[0][2],
            rgb[0] * m[1][0] + rgb[1] * m[1][1] + rgb[2] * m[1][2],
            rgb[0] * m[2][0] + rgb[1] * m[2][1] + rgb[2] * m[2][2],
        ]
    });
}

fn hsl(h: f32, s: f32, l: f32) -> [f32; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (h / 60.0) as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [(r + m), (g + m), (b + m)]
}

/// Cena sintética pra testar efeito sem importar vídeo (sol synthwave +
/// grade + barras). Também usada nos testes.
pub fn demo_frame(w: u32, h: u32, t: f64) -> Frame {
    let mut frame = Frame::new(w, h);
    let (wf, hf) = (w as f32, h as f32);
    let tf = t as f32;
    frame.data.par_chunks_mut((w * 4) as usize).enumerate().for_each(|(y, row)| {
        let yf = y as f32;
        for x in 0..w {
            let xf = x as f32;
            let (mut r, mut g, mut b);
            if yf < hf * 0.62 {
                // céu roxo -> rosa
                let k = yf / (hf * 0.62);
                r = mix(24.0, 255.0, k * k);
                g = mix(6.0, 70.0, k);
                b = mix(64.0, 170.0, k);
                // sol com listras
                let dx = xf - wf / 2.0;
                let dy = yf - hf * 0.44;
                let rad = hf * 0.24;
                if dx * dx + dy * dy < rad * rad && ((yf + tf * 14.0) % 16.0) > 4.0 {
                    r = 255.0;
                    g = mix(210.0, 90.0, (dy / rad + 1.0) / 2.0);
                    b = 60.0;
                }
                // estrelas
                if hash01(x as i64, y as i64, 42) > 0.9985 {
                    r = 255.0;
                    g = 255.0;
                    b = 255.0;
                }
            } else {
                // chão em grade neon
                let k = (yf - hf * 0.62) / (hf * 0.38);
                r = mix(10.0, 40.0, k);
                g = mix(0.0, 8.0, k);
                b = mix(30.0, 80.0, k);
                let persp = 1.0 / (k + 0.08);
                let gx = ((xf - wf / 2.0) * persp * 0.02).rem_euclid(1.0);
                let gy = (persp * 2.2 + tf * 1.6).rem_euclid(1.0);
                if gx < 0.06 || gy < 0.10 {
                    r = 255.0;
                    g = 46.0;
                    b = 166.0;
                }
            }
            let i = (x * 4) as usize;
            row[i] = clamp255(r);
            row[i + 1] = clamp255(g);
            row[i + 2] = clamp255(b);
            row[i + 3] = 255;
        }
    });
    font::draw_text(
        &mut frame.data,
        w,
        h,
        "CYBERGRUNGE",
        hf * 0.10,
        hf * 0.11,
    );
    frame
}

// ---------- visualizer da música (estilos desenhados em Rust) ----------
//
// Fundo preto violeta e roxos do manual. `amp` é a amplitude do
// áudio real no instante e `bands` são 24 bandas graves→agudos
// (media::visualizer_levels). Vale igual pra prévia, exportação,
// miniatura e GERAR, porque todos passam por aqui.

type Rgb = [f32; 3];
const VIZ_BG: Rgb = [9.0, 9.0, 13.0]; // #09090D
const VIZ_DEEP: Rgb = [36.0, 33.0, 45.0]; // grafite violeta
const VIZ_ACCENT: Rgb = [168.0, 85.0, 247.0]; // roxo elétrico
const VIZ_LIGHT: Rgb = [192.0, 132.0, 252.0]; // roxo claro
const VIZ_LAV: Rgb = [233.0, 213.0, 255.0]; // lavanda

fn viz_px(frame: &mut Frame, x: i32, y: i32, c: Rgb, alpha: f32) {
    if x < 0 || y < 0 || x >= frame.w as i32 || y >= frame.h as i32 {
        return;
    }
    let i = ((y as u32 * frame.w + x as u32) * 4) as usize;
    let a = alpha.clamp(0.0, 1.0);
    for k in 0..3 {
        frame.data[i + k] = clamp255(mix(frame.data[i + k] as f32, c[k], a));
    }
    frame.data[i + 3] = 255;
}

fn viz_rect(frame: &mut Frame, x0: f32, y0: f32, x1: f32, y1: f32, c: Rgb, alpha: f32) {
    let (xa, xb) = (x0.min(x1).floor() as i32, x0.max(x1).ceil() as i32);
    let (ya, yb) = (y0.min(y1).floor() as i32, y0.max(y1).ceil() as i32);
    for y in ya..=yb {
        for x in xa..=xb {
            viz_px(frame, x, y, c, alpha);
        }
    }
}

fn viz_disc(frame: &mut Frame, cx: f32, cy: f32, r: f32, c: Rgb, alpha: f32) {
    if r <= 0.5 {
        return;
    }
    let (xa, xb) = ((cx - r).floor() as i32, (cx + r).ceil() as i32);
    let (ya, yb) = ((cy - r).floor() as i32, (cy + r).ceil() as i32);
    for y in ya..=yb {
        for x in xa..=xb {
            let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
            if d <= r {
                // borda suave de 1px
                viz_px(frame, x, y, c, alpha * (r - d).clamp(0.0, 1.0));
            }
        }
    }
}

fn viz_ring(frame: &mut Frame, cx: f32, cy: f32, r: f32, thick: f32, c: Rgb, alpha: f32) {
    if r <= 1.0 {
        return;
    }
    let outer = r + thick;
    let (xa, xb) = ((cx - outer).floor() as i32, (cx + outer).ceil() as i32);
    let (ya, yb) = ((cy - outer).floor() as i32, (cy + outer).ceil() as i32);
    for y in ya..=yb {
        for x in xa..=xb {
            let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
            let edge = 1.0 - ((d - r).abs() / thick.max(0.5)).min(1.0);
            if edge > 0.0 {
                viz_px(frame, x, y, c, alpha * edge);
            }
        }
    }
}

fn viz_line(frame: &mut Frame, x0: f32, y0: f32, x1: f32, y1: f32, thick: f32, c: Rgb, alpha: f32) {
    let dist = ((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt();
    let steps = (dist * 2.0).ceil().max(1.0) as i32;
    for s in 0..=steps {
        let k = s as f32 / steps as f32;
        viz_disc(frame, mix(x0, x1, k), mix(y0, y1, k), thick, c, alpha);
    }
}

/// Banda interpolada em u 0..1 (espelha nas pontas pra radial fechar).
fn viz_band(bands: &[f32; 24], u: f32) -> f32 {
    let u = u.rem_euclid(1.0);
    let pos = u * 23.0;
    let i = pos.floor() as usize;
    let f = pos - i as f32;
    mix(bands[i.min(23)], bands[(i + 1).min(23)], f).clamp(0.0, 1.0)
}

fn viz_color(k: f32) -> Rgb {
    // grafite → roxo elétrico → roxo claro → lavanda
    let k = k.clamp(0.0, 1.0);
    let (a, b, f) = if k < 0.45 {
        (VIZ_DEEP, VIZ_ACCENT, k / 0.45)
    } else if k < 0.8 {
        (VIZ_ACCENT, VIZ_LIGHT, (k - 0.45) / 0.35)
    } else {
        (VIZ_LIGHT, VIZ_LAV, (k - 0.8) / 0.2)
    };
    [mix(a[0], b[0], f), mix(a[1], b[1], f), mix(a[2], b[2], f)]
}

pub fn draw_visualizer(
    frame: &mut Frame,
    style: crate::model::AudioVisual,
    t: f64,
    amp: f32,
    bands: &[f32; 24],
) {
    use crate::model::AudioVisual as V;
    let (w, h) = (frame.w as f32, frame.h as f32);
    if w < 8.0 || h < 8.0 {
        return;
    }
    let t = t.max(0.0) as f32;
    let amp = amp.clamp(0.0, 1.0);
    // fundo preto violeta com respiro roxo no centro
    for y in 0..frame.h as i32 {
        for x in 0..frame.w as i32 {
            let dx = (x as f32 - w / 2.0) / w;
            let dy = (y as f32 - h / 2.0) / h;
            let glow = (1.0 - (dx * dx + dy * dy).sqrt() * 1.6).clamp(0.0, 1.0);
            let c = [
                VIZ_BG[0] + glow * glow * 26.0 * (0.5 + amp),
                VIZ_BG[1] + glow * glow * 8.0,
                VIZ_BG[2] + glow * glow * 44.0 * (0.5 + amp),
            ];
            viz_px(frame, x, y, c, 1.0);
        }
    }
    let (cx, cy) = (w / 2.0, h / 2.0);
    let min_side = w.min(h);

    match style {
        V::Wave => {
            // onda simples: linha grossa ondulando com as bandas
            let points = 140;
            let mut prev: Option<(f32, f32)> = None;
            for i in 0..points {
                let u = i as f32 / (points - 1) as f32;
                let v = viz_band(bands, u);
                let y = cy + (u * 26.0 - t * 7.0).sin() * h * (0.05 + v * 0.30);
                let x = u * w;
                if let Some((px, py)) = prev {
                    viz_line(frame, px, py, x, y, 2.2, VIZ_LIGHT, 0.95);
                }
                prev = Some((x, y));
            }
        }
        V::Spectrum => {
            // espectro: área preenchida subindo das bandas
            let cols = 72;
            for i in 0..cols {
                let u = i as f32 / (cols - 1) as f32;
                let v = viz_band(bands, u);
                let x = u * w;
                let bw = w / cols as f32;
                viz_rect(frame, x, h * (0.92 - v * 0.78), x + bw, h * 0.92, viz_color(v), 0.75);
            }
        }
        V::Bars => {
            // barras sólidas simples
            let cols = 36;
            for i in 0..cols {
                let u = i as f32 / (cols - 1) as f32;
                let v = viz_band(bands, u);
                let x0 = (i as f32 + 0.2) * w / cols as f32;
                let x1 = (i as f32 + 0.8) * w / cols as f32;
                viz_rect(frame, x0, h * (0.90 - v * 0.72), x1, h * 0.90, viz_color(0.3 + v * 0.7), 1.0);
            }
        }
        V::MirrorWave => {
            // onda espelhada: colunas simétricas em volta do centro
            let cols = 96;
            for i in 0..cols {
                let u = i as f32 / (cols - 1) as f32;
                let v = viz_band(bands, u) * 0.75
                    + 0.25 * amp * (u * 22.0 - t * 6.0).sin().abs();
                let half = (0.04 + v * 0.42) * h;
                let x = u * w;
                let bw = (w / cols as f32 * 0.62).max(1.5);
                viz_rect(frame, x - bw / 2.0, cy - half, x + bw / 2.0, cy + half, viz_color(v), 0.95);
            }
            viz_line(frame, 0.0, cy, w, cy, 1.0, VIZ_LAV, 0.5);
        }
        V::Equalizer => {
            // equalizador: barras segmentadas estilo LED + pico
            let cols = 28;
            let base = h * 0.88;
            let top = h * 0.10;
            for i in 0..cols {
                let u = i as f32 / (cols - 1) as f32;
                let v = viz_band(bands, u);
                let x0 = (i as f32 + 0.18) * w / cols as f32;
                let x1 = (i as f32 + 0.82) * w / cols as f32;
                let segs = 18;
                let lit = (v * segs as f32).ceil() as i32;
                for s in 0..segs {
                    let y1 = base - (s as f32 / segs as f32) * (base - top);
                    let y0 = base - ((s + 1) as f32 / segs as f32) * (base - top);
                    let on = s < lit;
                    let c = if on {
                        viz_color(s as f32 / segs as f32)
                    } else {
                        VIZ_DEEP
                    };
                    viz_rect(frame, x0, y0 + 1.5, x1, y1 - 1.5, c, if on { 1.0 } else { 0.45 });
                }
                if lit > 0 {
                    let py = base - (lit as f32 / segs as f32) * (base - top) - 4.0;
                    viz_rect(frame, x0, py, x1, py + 2.5, VIZ_LAV, 0.95);
                }
            }
            viz_line(frame, w * 0.02, base + 3.0, w * 0.98, base + 3.0, 1.2, VIZ_ACCENT, 0.8);
        }
        V::TrapNation => {
            // círculo central pulsando com barras radiais ao redor
            let r_base = min_side * 0.20;
            let bars = 72;
            for i in 0..bars {
                let u = i as f32 / bars as f32;
                // espelha o espectro pra fechar o círculo sem emenda
                let mu = if u < 0.5 { u * 2.0 } else { (1.0 - u) * 2.0 };
                let v = viz_band(bands, mu);
                let ang = u * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                let r0 = r_base * (1.0 + amp * 0.22) + min_side * 0.035;
                let r1 = r0 + min_side * (0.02 + v * 0.20);
                viz_line(
                    frame,
                    cx + ang.cos() * r0,
                    cy + ang.sin() * r0,
                    cx + ang.cos() * r1,
                    cy + ang.sin() * r1,
                    (min_side * 0.006).max(1.4),
                    viz_color(0.35 + v * 0.65),
                    0.95,
                );
            }
            // brilho + bolinha central que pulsa na batida
            viz_disc(frame, cx, cy, r_base * (1.25 + amp * 0.35), VIZ_ACCENT, 0.16);
            viz_disc(frame, cx, cy, r_base * (1.0 + amp * 0.22), VIZ_DEEP, 1.0);
            viz_ring(frame, cx, cy, r_base * (1.0 + amp * 0.22), 2.5, VIZ_LIGHT, 1.0);
            viz_disc(frame, cx, cy, r_base * (0.30 + amp * 0.28), VIZ_ACCENT, 1.0);
            viz_disc(frame, cx, cy, r_base * (0.13 + amp * 0.12), VIZ_LAV, 1.0);
        }
        V::PulseRing => {
            for k in 0..5 {
                let phase = (t * 0.55 + k as f32 / 5.0).fract();
                let r = min_side * (0.08 + phase * 0.42) * (0.75 + amp * 0.5);
                viz_ring(
                    frame,
                    cx,
                    cy,
                    r,
                    2.0 + amp * 3.0,
                    viz_color(1.0 - phase),
                    (1.0 - phase) * (0.35 + amp * 0.65),
                );
            }
            viz_disc(frame, cx, cy, min_side * (0.05 + amp * 0.07), VIZ_LAV, 1.0);
            viz_disc(frame, cx, cy, min_side * (0.10 + amp * 0.10), VIZ_ACCENT, 0.35);
        }
        V::RadialBars => {
            let bars = 90;
            let rot = t * 0.12;
            for i in 0..bars {
                let u = i as f32 / bars as f32;
                let mu = if u < 0.5 { u * 2.0 } else { (1.0 - u) * 2.0 };
                let v = viz_band(bands, mu);
                let ang = u * std::f32::consts::TAU + rot;
                let r1 = min_side * (0.06 + v * 0.40 + amp * 0.04);
                viz_line(
                    frame,
                    cx + ang.cos() * min_side * 0.045,
                    cy + ang.sin() * min_side * 0.045,
                    cx + ang.cos() * r1,
                    cy + ang.sin() * r1,
                    1.3,
                    viz_color(v),
                    0.9,
                );
            }
            viz_disc(frame, cx, cy, min_side * (0.035 + amp * 0.03), VIZ_LAV, 1.0);
        }
        V::Particles => {
            for i in 0..150i64 {
                let seed = hash01(i, 77, 5);
                let ang = seed * std::f32::consts::TAU + t * (0.05 + seed * 0.12);
                let speed = 0.05 + amp * 0.30 + hash01(i, 78, 5) * 0.08;
                let dist = ((hash01(i, 79, 5) + t * speed) % 1.0) * min_side * 0.52;
                let band = viz_band(bands, seed);
                let x = cx + ang.cos() * dist;
                let y = cy + ang.sin() * dist * (h / w.max(1.0)).clamp(0.4, 1.4);
                let r = 1.0 + band * 3.5 + amp * 2.0;
                viz_disc(frame, x, y, r * 2.2, VIZ_ACCENT, 0.14);
                viz_disc(frame, x, y, r, viz_color(0.4 + band * 0.6), 0.95);
            }
            viz_disc(frame, cx, cy, min_side * (0.04 + amp * 0.06), VIZ_LAV, 0.95);
        }
        V::PulseGrid => {
            let cols = 22;
            let rows = 13;
            for gy in 0..rows {
                for gx in 0..cols {
                    let u = gx as f32 / (cols - 1) as f32;
                    let v = gy as f32 / (rows - 1) as f32;
                    let x = (0.06 + u * 0.88) * w;
                    let y = (0.10 + v * 0.80) * h;
                    let d = (((u - 0.5).powi(2) + (v - 0.5).powi(2)).sqrt() * 2.0).min(1.0);
                    let wave = ((d * 5.0 - t * 2.2).sin() * 0.5 + 0.5) * amp;
                    let band = viz_band(bands, u) * (1.0 - (v - 0.5).abs());
                    let k = (wave * 0.7 + band * 0.6).clamp(0.0, 1.0);
                    viz_disc(frame, x, y, 1.2 + k * min_side * 0.018, viz_color(k), 0.35 + k * 0.65);
                }
            }
        }
        V::NeonLine => {
            let points = 110;
            let mut prev: Option<(f32, f32)> = None;
            for i in 0..points {
                let u = i as f32 / (points - 1) as f32;
                let v = viz_band(bands, u);
                let y = cy
                    + (u * 14.0 - t * 5.0).sin() * h * 0.05 * (0.4 + amp)
                    - (v - 0.35) * h * 0.34;
                let x = u * w;
                if let Some((px, py)) = prev {
                    viz_line(frame, px, py, x, y, 5.0, VIZ_ACCENT, 0.16);
                    viz_line(frame, px, py, x, y, 2.4, VIZ_LIGHT, 0.85);
                    viz_line(frame, px, py, x, y, 1.0, VIZ_LAV, 1.0);
                }
                prev = Some((x, y));
            }
        }
        V::ClassicPlayer => {
            // player clássico: painel com borda, barras em blocos,
            // picos e barrinha de progresso embaixo
            let (px0, py0, px1, py1) = (w * 0.07, h * 0.10, w * 0.93, h * 0.90);
            viz_rect(frame, px0, py0, px1, py1, [21.0, 20.0, 27.0], 0.96);
            viz_rect(frame, px0, py0, px1, py0 + 3.0, VIZ_ACCENT, 1.0);
            viz_rect(frame, px0, py1 - 3.0, px1, py1, VIZ_DEEP, 1.0);
            viz_rect(frame, px0, py0, px0 + 3.0, py1, VIZ_DEEP, 1.0);
            viz_rect(frame, px1 - 3.0, py0, px1, py1, VIZ_DEEP, 1.0);
            // "título" em bloquinhos
            for i in 0..14 {
                let bw = (px1 - px0) * 0.035;
                let on = hash01(i, 31, (t * 2.0) as i64) > 0.25;
                viz_rect(
                    frame,
                    px0 + 16.0 + i as f32 * (bw + 4.0),
                    py0 + 14.0,
                    px0 + 16.0 + i as f32 * (bw + 4.0) + bw,
                    py0 + 22.0,
                    if on { VIZ_LAV } else { VIZ_DEEP },
                    0.9,
                );
            }
            let cols = 20;
            let base = py1 - h * 0.14;
            let top = py0 + h * 0.16;
            for i in 0..cols {
                let u = i as f32 / (cols - 1) as f32;
                let v = viz_band(bands, u);
                let x0 = px0 + (i as f32 + 0.15) * (px1 - px0) / cols as f32;
                let x1 = px0 + (i as f32 + 0.85) * (px1 - px0) / cols as f32;
                let segs = 12;
                let lit = (v * segs as f32).ceil() as i32;
                for s in 0..segs {
                    let y1 = base - (s as f32 / segs as f32) * (base - top);
                    let y0 = base - ((s + 1) as f32 / segs as f32) * (base - top);
                    let on = s < lit;
                    viz_rect(
                        frame,
                        x0,
                        y0 + 2.0,
                        x1,
                        y1 - 2.0,
                        if on { viz_color(s as f32 / segs as f32) } else { VIZ_DEEP },
                        if on { 1.0 } else { 0.5 },
                    );
                }
            }
            // progresso fake determinístico + botão play
            let prog = (t / 30.0).fract();
            viz_rect(frame, px0 + 16.0, py1 - h * 0.085, px1 - 16.0, py1 - h * 0.085 + 5.0, VIZ_DEEP, 1.0);
            viz_rect(
                frame,
                px0 + 16.0,
                py1 - h * 0.085,
                px0 + 16.0 + (px1 - px0 - 32.0) * prog,
                py1 - h * 0.085 + 5.0,
                VIZ_LIGHT,
                1.0,
            );
            let (bx, by) = (px0 + 26.0, py1 - h * 0.045);
            for row in 0..9 {
                let shrink = (row as f32 - 4.0).abs();
                viz_rect(frame, bx, by - 9.0 + row as f32 * 2.0, bx + 14.0 - shrink * 2.6, by - 7.0 + row as f32 * 2.0, VIZ_LAV, 0.95);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::EffectKind;

#[test]
    fn disco_na_capa_vinil_cd_e_fundo() {
        // capa metade vermelha (esquerda) metade azul (direita):
        // o rótulo girando muda de cor conforme o ângulo
        let mut cover = Frame::new(64, 64);
        for y in 0..64 {
            for x in 0..64 {
                let i = ((y * 64 + x) * 4) as usize;
                cover.data[i..i + 4].copy_from_slice(if x < 32 {
                    &[220, 30, 30, 255]
                } else {
                    &[30, 30, 220, 255]
                });
            }
        }
        let size = 256u32;
        let px = |f: &Frame, x: u32, y: u32| {
            let i = ((y * size + x) * 4) as usize;
            [f.data[i], f.data[i + 1], f.data[i + 2], f.data[i + 3]]
        };
        // geometria: side=153.6, left=14, capa até 167.6, disco cx=167.6, R=74.5
        let v0 = render_disc_overlay(&cover, 0.0, size, 0.60, DiscKind::Vinyl, true, [0; 3], false);
        assert_eq!(px(&v0, 2, 2)[3], 0, "canto transparente sem fundo");
        assert_eq!(px(&v0, 2, 250)[3], 0);
        // capa na frente: centro da capa é a imagem (vermelho à esquerda)
        let c = px(&v0, 80, 128);
        assert!(c[0] > 150 && c[2] < 90, "capa vermelha: {c:?}");
        // disco visível à direita da capa: vinil escuro e opaco
        let d = px(&v0, 215, 128);
        assert_eq!(d[3], 255);
        assert!(d[0] < 110 && d[1] < 110 && d[2] < 130, "vinil escuro: {d:?}");
        // metade escondida: à esquerda do centro do disco, quem
        // aparece é a capa (não o vinil)
        let hidden = px(&v0, 150, 128);
        assert!(hidden[2] > 120, "capa cobre o disco: {hidden:?}");
        // rótulo gira: ponto do rótulo à direita do centro muda
        // de azul (ângulo 0) pra vermelho (meia volta)
        let label0 = px(&v0, 178, 128);
        let v_half = render_disc_overlay(
            &cover,
            std::f32::consts::PI,
            size,
            0.60,
            DiscKind::Vinyl,
            true,
            [0; 3],
            false,
        );
        let label_half = px(&v_half, 178, 128);
        assert!(label0[2] > label0[0], "rótulo azul no início: {label0:?}");
        assert!(label_half[0] > label_half[2], "rótulo vermelho na meia volta: {label_half:?}");
        // loop perfeito: volta inteira = frame inicial
        let v_full = render_disc_overlay(
            &cover,
            std::f32::consts::TAU,
            size,
            0.60,
            DiscKind::Vinyl,
            true,
            [0; 3],
            false,
        );
        let max_diff = v0
            .data
            .iter()
            .zip(&v_full.data)
            .map(|(a, b)| (*a as i32 - *b as i32).abs())
            .max()
            .unwrap_or(0);
        assert!(max_diff <= 2, "loop não emendou: diff {max_diff}");
        // CD: prata/difração bem mais claro que o vinil no mesmo ponto
        let cd = render_disc_overlay(&cover, 0.0, size, 0.60, DiscKind::Cd, true, [0; 3], false);
        let cd_d = px(&cd, 215, 128);
        assert_eq!(cd_d[3], 255);
        assert!(
            cd_d[0] as u32 + cd_d[1] as u32 + cd_d[2] as u32
                > d[0] as u32 + d[1] as u32 + d[2] as u32 + 120,
            "CD claro vs vinil: {cd_d:?} vs {d:?}"
        );
        // capa meio 3D: lateral da lombada aparece à esquerda
        // da frente (profundidade da caixa, não é só o quadrado)
        let spine_side = px(&v0, 16, 128);
        assert_eq!(spine_side[3], 255, "lateral da caixa opaca: {spine_side:?}");
        assert!(spine_side[0] < 90, "lombada escura: {spine_side:?}");
        // CD tem difração colorida de verdade em algum ponto do disco
        let mut max_sat = 0i32;
        for yy in 60..196 {
            for xx in 170..240 {
                let p = px(&cd, xx, yy);
                let sat = p[0].max(p[1]).max(p[2]) as i32 - p[0].min(p[1]).min(p[2]) as i32;
                max_sat = max_sat.max(sat);
            }
        }
        assert!(max_sat > 70, "difração do CD sem cor: sat {max_sat}");
        // chroma verde: canto verde opaco
        let chroma = render_disc_overlay(&cover, 0.0, size, 0.60, DiscKind::Vinyl, true, [0; 3], true);
        assert_eq!(px(&chroma, 2, 2), [0, 255, 0, 255]);
    }

    #[test]
    fn cd3d_jewel_case_tilt_and_specular() {
        let mut front = Frame::new(64, 64);
        for px in front.data.chunks_exact_mut(4) {
            px.copy_from_slice(&[40, 80, 200, 255]);
        }
        let tilt = 18.0f32.to_radians();
        let tilt_h = 8.0f32.to_radians();
        let f0 = render_cd3d(&front, None, None, 0.0, tilt, tilt_h, 256, 0.72, false);
        // fundo roxo/magenta no canto
        assert!(f0.data[2] > f0.data[1], "canto azulado/roxo");
        assert_eq!(f0.data[3], 255);
        // centro é a capa (azul, com brilho por cima no máximo clareia)
        let c = ((128 * 256 + 128) * 4) as usize;
        assert!(f0.data[c + 2] > 120, "capa azul no centro: {:?}", &f0.data[c..c + 3]);
        // lombada preta à esquerda da caixa (u pequeno, meio da altura)
        let spine = ((128 * 256 + 40) * 4) as usize;
        assert!(f0.data[spine] < 60 && f0.data[spine + 2] < 80, "lombada escura: {:?}", &f0.data[spine..spine + 3]);
        // inclinação muda o desenho vs giro reto
        let flat = render_cd3d(&front, None, None, 0.0, 0.0, 0.0, 256, 0.72, false);
        assert_ne!(f0.data, flat.data, "inclinado != reto");
        // eixos separados: só vertical e só horizontal diferem
        let only_v = render_cd3d(&front, None, None, 0.0, tilt, 0.0, 256, 0.72, false);
        let only_h = render_cd3d(&front, None, None, 0.0, 0.0, tilt_h, 256, 0.72, false);
        assert_ne!(only_v.data, flat.data);
        assert_ne!(only_h.data, flat.data);
        assert_ne!(only_v.data, only_h.data);
        // brilho especular varre: ângulo diferente, pixels diferentes na capa
        let f1 = render_cd3d(&front, None, None, 0.7, tilt, tilt_h, 256, 0.72, false);
        assert_ne!(f0.data, f1.data);
        // fundo transparente: canto alpha 0, caixa opaca
        let ft = render_cd3d(&front, None, None, 0.0, tilt, tilt_h, 256, 0.72, true);
        assert_eq!(ft.data[3], 0);
        assert_eq!(ft.data[c + 3], 255);
        // verso sem imagem: bandeja com disco (centro claro/prateado)
        let back = render_cd3d(&front, None, None, std::f32::consts::PI, tilt, tilt_h, 256, 0.72, false);
        assert_ne!(back.data, f0.data);
    }

    #[test]
    fn mask_and_chroma_alpha() {
        // máscara circular: centro opaco, canto transparente
        let mut f = Frame::new(64, 64);
        for px in f.data.chunks_exact_mut(4) {
            px.copy_from_slice(&[200, 200, 200, 255]);
        }
        apply_mask(&mut f, 2, 0.6, 0.05);
        let center = ((32 * 64 + 32) * 4) as usize;
        assert_eq!(f.data[center + 3], 255);
        assert_eq!(f.data[3], 0);
        // blend respeita alpha: overlay transparente não muda a base
        let mut base = Frame::new(8, 8);
        for px in base.data.chunks_exact_mut(4) {
            px.copy_from_slice(&[10, 20, 30, 255]);
        }
        let mut over = Frame::new(8, 8);
        for px in over.data.chunks_exact_mut(4) {
            px.copy_from_slice(&[255, 0, 0, 0]);
        }
        blend_frames(&mut base, &over, BlendMode::Normal, 1.0, 0);
        assert_eq!(&base.data[0..3], &[10, 20, 30]);
    }

    #[test]
    fn chroma_key_removes_green_over_base() {
        // overlay: metade verde chroma, metade vermelho
        let mut over = Frame::new(16, 16);
        for y in 0..16 {
            for x in 0..16 {
                let i = ((y * 16 + x) * 4) as usize;
                over.data[i..i + 4].copy_from_slice(if x < 8 { &[0, 200, 0, 255] } else { &[220, 30, 30, 255] });
            }
        }
        let mut clip = crate::model::Clip::new(1, std::path::PathBuf::from("x.mp4"), crate::model::MediaKind::Video, 5.0, 16, 16, false);
        clip.add_effect(EffectKind::ChromaKey);
        let mut st = FxState::default();
        process_clip_frame(&mut over, &clip, 0.0, 0.0, &mut st);
        assert_eq!(over.data[3], 0, "verde vira transparente");
        let red = ((8 * 16 + 12) * 4) as usize;
        assert_eq!(over.data[red + 3], 255, "vermelho fica");
        // composto sobre base azul: onde era verde aparece azul
        let mut base = Frame::new(16, 16);
        for px in base.data.chunks_exact_mut(4) { px.copy_from_slice(&[0, 0, 220, 255]); }
        blend_frames(&mut base, &over, BlendMode::Normal, 1.0, 0);
        assert_eq!(&base.data[0..3], &[0, 0, 220]);
        assert_eq!(&base.data[red..red + 3], &[220, 30, 30]);
    }

    #[test]
    fn chroma_background_media_and_color() {
        // verde com quadrado vermelho no meio (a "pessoa")
        let mk = || {
            let mut f = Frame::new(16, 16);
            for y in 0..16 {
                for x in 0..16 {
                    let i = ((y * 16 + x) * 4) as usize;
                    let px = if (4..12).contains(&x) && (4..12).contains(&y) {
                        [220, 30, 30, 255]
                    } else {
                        [0, 200, 0, 255]
                    };
                    f.data[i..i + 4].copy_from_slice(&px);
                }
            }
            f
        };
        let center = ((8 * 16 + 8) * 4) as usize;
        // mídia de fundo azul atrás do recorte
        let mut clip = crate::model::Clip::new(1, std::path::PathBuf::from("x.mp4"), crate::model::MediaKind::Video, 5.0, 16, 16, false);
        clip.add_effect(EffectKind::ChromaKey);
        clip.chroma_bg_mode = ChromaBgMode::Media;
        clip.chroma_bg_path = std::path::PathBuf::from("fundo.png");
        let mut bg = Frame::new(16, 16);
        for px in bg.data.chunks_exact_mut(4) { px.copy_from_slice(&[0, 0, 220, 255]); }
        let mut f = mk();
        process_clip_frame_bg(&mut f, &clip, 0.0, 0.0, &mut FxState::default(), Some(&bg));
        assert_eq!(&f.data[0..4], &[0, 0, 220, 255], "fundo de mídia onde era verde");
        assert_eq!(&f.data[center..center + 4], &[220, 30, 30, 255], "pessoa fica");
        // cor sólida sem frame nenhum
        clip.chroma_bg_mode = ChromaBgMode::Color;
        clip.chroma_bg_color = [10, 20, 30];
        let mut f = mk();
        process_clip_frame(&mut f, &clip, 0.0, 0.0, &mut FxState::default());
        assert_eq!(&f.data[0..4], &[10, 20, 30, 255]);
        assert_eq!(&f.data[center..center + 4], &[220, 30, 30, 255]);
        // transparente: comportamento de sempre (alpha 0)
        clip.chroma_bg_mode = ChromaBgMode::Transparent;
        let mut f = mk();
        process_clip_frame_bg(&mut f, &clip, 0.0, 0.0, &mut FxState::default(), Some(&bg));
        assert_eq!(f.data[3], 0);
        // mídia escolhida mas frame faltando: não inventa fundo
        clip.chroma_bg_mode = ChromaBgMode::Media;
        let mut f = mk();
        process_clip_frame(&mut f, &clip, 0.0, 0.0, &mut FxState::default());
        assert_eq!(f.data[3], 0);
        // projeto antigo (sem os campos) abre transparente
        let old = r#"{"id":1,"path":"x.mp4","name":"x","source_duration":5.0,"source_w":16,"source_h":16,"has_audio":false,"in_sec":0.0,"out_sec":5.0}"#;
        let clip: crate::model::Clip = serde_json::from_str(old).unwrap();
        assert_eq!(clip.chroma_bg_mode, ChromaBgMode::Transparent);
        assert!(clip.chroma_bg_clip().is_none());
    }


    #[test]
    fn copy_color_grading_transfere_paleta_quente() {
        // referência quente estilo print de filme: laranja/rosa/creme
        let mut reference = Frame::new(64, 36);
        for (i, px) in reference.data.chunks_exact_mut(4).enumerate() {
            let rgb = match i % 3 {
                0 => [242, 165, 84],
                1 => [232, 120, 110],
                _ => [250, 226, 190],
            };
            px[..3].copy_from_slice(&rgb);
            px[3] = 255;
        }
        let extracted = palette_from_frame(&reference, "filme.png".into(), "/tmp/filme.png".into());
        assert!(!extracted.palette.is_empty());
        assert!(extracted.mean[1] > 5.0, "a médio quente: {:?}", extracted.mean);
        assert_eq!(extracted.thumb_w, 64);
        // miniatura sobrevive ao base64
        let thumb = crate::model::b64_decode(&extracted.thumb_b64);
        assert_eq!(thumb.len(), (extracted.thumb_w * extracted.thumb_h * 3) as usize);
        // cena fria/cinza-azulada vira quente
        let scene = || {
            let mut f = Frame::new(64, 36);
            for (i, px) in f.data.chunks_exact_mut(4).enumerate() {
                let v = 70 + (i % 90) as u8;
                px.copy_from_slice(&[v / 2, v / 2 + 10, v + 60, 255]);
            }
            f
        };
        let mean_rgb = |f: &Frame| {
            let mut acc = [0f64; 3];
            for px in f.data.chunks_exact(4) {
                for c in 0..3 {
                    acc[c] += px[c] as f64;
                }
            }
            let n = (f.w * f.h) as f64;
            [acc[0] / n, acc[1] / n, acc[2] / n]
        };
        let before = mean_rgb(&scene());
        assert!(before[2] > before[0], "cena nasce fria: {before:?}");
        let mut f = scene();
        let mut e = EffectInstance::new(EffectKind::PaletteCopyFx, 100.0);
        e.params = [55.0, 50.0, 100.0];
        e.palette = Some(extracted.clone());
        apply_effects(&mut f, &[e], 0.0, &mut FxState::default());
        let after = mean_rgb(&f);
        assert!(after[0] > after[2], "depois esquenta: {after:?}");
        assert!(after[0] > before[0] + 40.0, "R sobe de verdade: {before:?} -> {after:?}");
        // intensidade 0 (e sem referência) não muda nada
        let mut f0 = scene();
        let mut e0 = EffectInstance::new(EffectKind::PaletteCopyFx, 0.0);
        e0.palette = Some(extracted);
        apply_effects(&mut f0, &[e0], 0.0, &mut FxState::default());
        assert_eq!(f0.data, scene().data);
        let mut f_none = scene();
        let e_none = EffectInstance::new(EffectKind::PaletteCopyFx, 100.0);
        apply_effects(&mut f_none, &[e_none], 0.0, &mut FxState::default());
        assert_eq!(f_none.data, scene().data);
        // Lab ida e volta
        let lab = srgb_to_lab(200.0, 120.0, 60.0);
        let back = lab_to_srgb(lab[0], lab[1], lab[2]);
        assert!((back[0] - 200.0).abs() < 2.0 && (back[2] - 60.0).abs() < 2.0, "{back:?}");
        // projeto antigo sem o campo palette abre (serde default)
        let old: EffectInstance =
            serde_json::from_str(r#"{"kind":"PaletteCopyFx","intensity":85.0,"enabled":true}"#)
                .unwrap();
        assert!(old.palette.is_none());
    }

    #[test]
    fn effect_blend_screen_multiply() {
        // frame sintético uniforme; efeito que clareia (ExposureFx)
        let mk = || {
            let mut f = Frame::new(16, 16);
            for px in f.data.chunks_exact_mut(4) {
                px.copy_from_slice(&[100, 100, 100, 255]);
            }
            f
        };
        let run = |blend: BlendMode| {
            let mut f = mk();
            let mut e = EffectInstance::new(EffectKind::ExposureFx, 40.0);
            e.blend = blend;
            let mut state = FxState::default();
            apply_effects(&mut f, &[e], 0.0, &mut state);
            f.data[0]
        };
        let normal = run(BlendMode::Normal);
        let screen = run(BlendMode::Screen);
        let multiply = run(BlendMode::Multiply);
        assert_ne!(screen, normal);
        assert_ne!(multiply, normal);
        // esperado: resultado do efeito composto sobre o original 100
        let exp_screen = (255.0 - (255.0 - 100.0) * (255.0 - normal as f32) / 255.0) as i32;
        let exp_multiply = (100.0 * normal as f32 / 255.0) as i32;
        assert!((screen as i32 - exp_screen).abs() <= 1, "screen {screen} vs {exp_screen}");
        assert!((multiply as i32 - exp_multiply).abs() <= 1, "multiply {multiply} vs {exp_multiply}");
        // alpha preservado
        let mut f = mk();
        let mut e = EffectInstance::new(EffectKind::ChromaKey, 100.0);
        e.blend = BlendMode::Screen;
        let mut state = FxState::default();
        apply_effects(&mut f, &[e], 0.0, &mut state);
        assert_eq!(f.data[3], 255);
    }

    #[test]
    fn gross_beat_presets() {
        assert_eq!(gross_beat_phase(0, 0.3), Some(0.3));
        assert_eq!(gross_beat_phase(1, 0.8), Some(0.4));
        assert_eq!(gross_beat_phase(5, 0.25), Some(0.75));
        assert_eq!(gross_beat_phase(8, 0.2), None);
        assert!(gross_beat_phase(3, 0.9).unwrap() < 0.25);
        // extremos: fonte dentro de -2..=3 ciclos, sem panic
        for preset in 30..50 {
            for i in 0..100 {
                let src = gross_beat_phase(preset, i as f32 / 100.0).unwrap();
                assert!((-2.01..=3.01).contains(&src), "preset {preset} fase {i}: {src}");
            }
        }
        // Início ↔ Fim salta de verdade entre passado e futuro
        assert!(gross_beat_phase(30, 0.1).unwrap() < -1.5);
        assert!(gross_beat_phase(30, 0.35).unwrap() > 2.5);
        // codificação preserva os 30 antigos e cobre os 20 novos
        for idx in 0..50 {
            assert_eq!(gross_beat_index(gross_beat_param(idx)), idx);
        }
        assert_eq!(gross_beat_param(29), 100.0);
        assert_eq!(gross_beat_index(100.0), 29);
        assert_eq!(gross_beat_index(3.45), 1);
    }

    #[test]
    fn gross_beat_extremo_salta_entre_passado_e_futuro() {
        // frames sólidos com o índice no canal R; preset 30
        // (Início ↔ Fim) tem que alternar trechos distantes
        let mut e = EffectInstance::new(EffectKind::GrossBeatFx, 100.0);
        e.params = [gross_beat_param(30), 70.0, 100.0];
        let mut state = FxState::default();
        let mut outs = Vec::new();
        for i in 0..240u32 {
            let mut f = Frame::new(4, 4);
            for px in f.data.chunks_exact_mut(4) {
                px[0] = i as u8;
                px[3] = 255;
            }
            apply_effects(&mut f, &[e.clone()], i as f64 / 30.0, &mut state);
            outs.push(f.data[0] as i32);
        }
        // depois do buffer encher, há saltos grandes entre frames
        // vizinhos (corte seco passado <-> futuro, sem mistura)
        let max_jump = outs[120..]
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .max()
            .unwrap();
        assert!(max_jump > 30, "maior salto foi só {max_jump} frames");
        // e volta pra trás de verdade em algum ponto
        assert!(outs[120..].windows(2).any(|w| w[1] < w[0] - 30));
    }

    #[test]
    fn transform_scales_and_moves_media() {
        // frame todo branco: escala 50% -> cantos pretos, centro branco
        let mut f = Frame::new(100, 100);
        for px in f.data.chunks_mut(4) {
            px[0] = 255;
            px[1] = 255;
            px[2] = 255;
            px[3] = 255;
        }
        let mut g = f.clone();
        apply_transform(&mut g, 0.5, 0.0, 0.0);
        assert_eq!(g.px(2, 2)[0], 0, "canto fora da mídia fica preto");
        assert_eq!(g.px(50, 50)[0], 255, "centro continua branco");
        // deslocar +25% em x: esquerda preta, direita branca
        let mut h = f.clone();
        apply_transform(&mut h, 0.5, 0.25, 0.0);
        assert_eq!(h.px(10, 50)[0], 0);
        assert_eq!(h.px(90, 50)[0], 255);
        // identidade não mexe
        let mut i = f.clone();
        apply_transform(&mut i, 1.0, 0.0, 0.0);
        assert_eq!(i.data, f.data);
    }

    #[test]
    fn efeitos_preservam_alpha_sem_fundo_preto() {
        // clipe transparente tipo CD 3D sem fundo: fundo alpha 0,
        // objeto opaco no meio, borda semi-transparente
        let mk = || {
            let mut f = Frame::new(96, 64);
            for y in 0..64 {
                for x in 0..96 {
                    let i = ((y * 96 + x) * 4) as usize;
                    if (32..64).contains(&x) && (16..48).contains(&y) {
                        f.data[i..i + 4].copy_from_slice(&[200, 60, 40, 255]);
                    } else if (28..68).contains(&x) && (12..52).contains(&y) {
                        f.data[i..i + 4].copy_from_slice(&[200, 60, 40, 128]);
                    }
                }
            }
            f
        };
        for kind in EffectKind::all() {
            if *kind == EffectKind::ChromaKey {
                continue; // chroma é quem cria alpha
            }
            let base = mk();
            let mut f = base.clone();
            let mut state = FxState::default();
            let fx = [EffectInstance::new(*kind, 85.0)];
            apply_effects(&mut f, &fx, 0.7, &mut state);
            apply_effects(&mut f, &fx, 0.8, &mut state);
            for (px, orig) in f.data.chunks_exact(4).zip(base.data.chunks_exact(4)) {
                assert!(
                    px[3] <= orig[3],
                    "{kind:?} achatou alpha {} -> {}",
                    orig[3],
                    px[3]
                );
            }
            assert_eq!(f.data[3], 0, "{kind:?}: canto transparente virou fundo");
        }
        // pilha + mesclagem de efeito + composição sobre a camada
        // de baixo: o fundo continua sendo o de baixo
        let mut f = mk();
        let mut blend_fx = EffectInstance::new(EffectKind::RgbSplit, 80.0);
        blend_fx.blend = BlendMode::Screen;
        let fx = vec![
            EffectInstance::new(EffectKind::Vhs, 80.0),
            blend_fx,
            EffectInstance::new(EffectKind::Grain, 70.0),
            EffectInstance::new(EffectKind::ExposureFx, 60.0),
        ];
        apply_effects(&mut f, &fx, 0.7, &mut FxState::default());
        assert_eq!(f.data[3], 0, "pilha achatou o alpha");
        let mut under = Frame::new(96, 64);
        for px in under.data.chunks_exact_mut(4) {
            px.copy_from_slice(&[0, 180, 0, 255]);
        }
        blend_frames(&mut under, &f, BlendMode::Normal, 1.0, 0);
        assert_eq!(&under.data[0..4], &[0, 180, 0, 255], "camada de baixo aparece no fundo");
        let center = ((32 * 96 + 48) * 4) as usize;
        assert!(under.data[center] > 80, "objeto continua visível: {:?}", &under.data[center..center + 4]);
    }

    #[test]
    fn every_effect_runs_and_changes_pixels() {
        for kind in EffectKind::all() {
            // chroma key precisa de verde pra chavear
            let base = if *kind == EffectKind::ChromaKey {
                let mut f = demo_frame(160, 90, 0.7);
                for px in f.data.chunks_mut(4) {
                    px[0] = 30;
                    px[1] = 220;
                    px[2] = 40;
                }
                f
            } else {
                demo_frame(160, 90, 0.7)
            };
            let mut f = base.clone();
            let mut state = FxState::default();
            if *kind == EffectKind::PaletteCopyFx {
                // sem referência o efeito não faz nada (de propósito):
                // aqui injeta uma referência quente pra ele agir
                let mut warm = Frame::new(32, 18);
                for px in warm.data.chunks_exact_mut(4) {
                    px.copy_from_slice(&[240, 160, 60, 255]);
                }
                PALETTE_REF.with(|p| {
                    *p.borrow_mut() =
                        Some(palette_from_frame(&warm, "quente".into(), String::new()))
                });
                PARAMS.with(|p| p.set([55.0, 50.0, 100.0]));
            }
            apply_one(&mut f, *kind, 0.85, 0.7, &mut state);
            // segundo frame (efeitos temporais precisam do anterior)
            let mut base2 = demo_frame(160, 90, 1.2);
            if *kind == EffectKind::ChromaKey {
                for px in base2.data.chunks_mut(4) {
                    px[0] = 30;
                    px[1] = 220;
                    px[2] = 40;
                }
            }
            let mut f2 = base2.clone();
            // alimenta o estado como o pipeline real faz
            let mut warm = base.clone();
            apply_effects(&mut warm, &[EffectInstance::new(*kind, 85.0)], 0.7, &mut state);
            if *kind == EffectKind::PaletteCopyFx {
                let mut warm_ref = Frame::new(32, 18);
                for px in warm_ref.data.chunks_exact_mut(4) {
                    px.copy_from_slice(&[240, 160, 60, 255]);
                }
                PALETTE_REF.with(|p| {
                    *p.borrow_mut() =
                        Some(palette_from_frame(&warm_ref, "quente".into(), String::new()))
                });
            }
            apply_one(&mut f2, *kind, 0.85, 1.2, &mut state);
            let changed2 = f2.data.iter().zip(&base2.data).filter(|(a, b)| a != b).count();
            let changed = f.data.iter().zip(&base.data).filter(|(a, b)| a != b).count();
            assert!(changed > 120 || changed2 > 120, "{kind:?} mudou só {changed}/{changed2} bytes");
            assert_eq!(f.data.len(), base.data.len(), "{kind:?}");

        }
    }

    #[test]
    fn effects_are_deterministic() {
        let mut a = demo_frame(120, 68, 1.3);
        let mut b = demo_frame(120, 68, 1.3);
        let fx = vec![
            EffectInstance::new(EffectKind::Vhs, 80.0),
            EffectInstance::new(EffectKind::Glitch, 70.0),
        ];
        apply_effects(&mut a, &fx, 1.3, &mut FxState::default());
        apply_effects(&mut b, &fx, 1.3, &mut FxState::default());
        assert_eq!(a.data, b.data);
    }
    #[test]
    fn join_transition_mistura_os_dois_clipes() {
        let solid = |rgb: [u8; 3]| {
            let mut f = Frame::new(64, 36);
            for px in f.data.chunks_exact_mut(4) {
                px[..3].copy_from_slice(&rgb);
                px[3] = 255;
            }
            f
        };
        let prev = solid([255, 0, 0]);
        // crossfade no meio = metade de cada
        let mut f = solid([0, 0, 255]);
        compose_join_transition(&mut f, &prev, Transition::Fade, 0.5);
        assert!((f.data[0] as i32 - 127).abs() <= 1);
        assert!((f.data[2] as i32 - 127).abs() <= 1);
        // wipe no meio: esquerda novo, direita anterior
        let mut f = solid([0, 0, 255]);
        compose_join_transition(&mut f, &prev, Transition::Wipe, 0.5);
        assert_eq!(f.data[2], 255); // x=0 azul
        let last = (63 * 4) as usize;
        assert_eq!(f.data[last], 255); // x=63 vermelho
        assert_eq!(f.data[last + 2], 0);
        // fim da transição não mexe; começo é o anterior (fade)
        let mut f = solid([0, 0, 255]);
        compose_join_transition(&mut f, &prev, Transition::Fade, 1.0);
        assert_eq!(f.data[2], 255);
        let mut f = solid([0, 0, 255]);
        compose_join_transition(&mut f, &prev, Transition::Fade, 0.0);
        assert_eq!(f.data[0], 255);
        // todos os tipos rodam sem panicar
        for kind in Transition::join_all() {
            let mut f = demo_frame(96, 54, 0.7);
            compose_join_transition(&mut f, &prev, *kind, 0.4);
        }
    }


    #[test]
    fn transicoes_movie_maker_misturam_no_meio() {
        let solid = |rgb: [u8; 3]| {
            let mut f = Frame::new(160, 90);
            for px in f.data.chunks_exact_mut(4) {
                px[..3].copy_from_slice(&rgb);
                px[3] = 255;
            }
            f
        };
        let prev = solid([255, 0, 0]);
        let novas = [
            Transition::PagePeel,
            Transition::StickerPeel,
            Transition::PageCurl,
            Transition::StarWipe,
            Transition::HeartWipe,
            Transition::Checker,
            Transition::ClockWipe,
            Transition::Blinds,
            Transition::Spiral,
            Transition::Iris,
        ];
        assert_eq!(Transition::join_all().len(), 16);
        for kind in novas {
            // meio da transição: os dois clipes aparecem
            let mut f = solid([0, 0, 255]);
            compose_join_transition(&mut f, &prev, kind, 0.5);
            let blue = f.data.chunks_exact(4).filter(|p| p[2] > 150 && p[0] < 80).count();
            let red = f.data.chunks_exact(4).filter(|p| p[0] > 120 && p[2] < 80).count();
            assert!(blue > 200, "{kind:?}: clipe novo quase não aparece ({blue})");
            assert!(red > 200, "{kind:?}: clipe anterior sumiu cedo ({red})");
            // progresso maior = mais clipe novo
            let mut f2 = solid([0, 0, 255]);
            compose_join_transition(&mut f2, &prev, kind, 0.85);
            let blue2 = f2.data.chunks_exact(4).filter(|p| p[2] > 150 && p[0] < 80).count();
            assert!(blue2 > blue, "{kind:?}: não avança ({blue} -> {blue2})");
        }
    }

    #[test]
    fn transicao_de_entrada_respeita_duracao() {
        // primeiro clipe: Fade de entrada de 2s revela do preto
        let mut clip = Clip::new(1, "x.mp4".into(), crate::model::MediaKind::Video, 4.0, 64, 64, false);
        clip.transition = Transition::Fade;
        clip.transition_dur = 2.0;
        let render = |t: f64| {
            let mut f = Frame::new(64, 64);
            for px in f.data.chunks_exact_mut(4) {
                px[0] = 255;
                px[1] = 255;
                px[2] = 255;
                px[3] = 255;
            }
            process_clip_frame(&mut f, &clip, t, t, &mut FxState::default());
            f.data[0]
        };
        assert!(render(0.0) < 10, "começo tinha que estar preto");
        let meio = render(1.0);
        assert!((100..=155).contains(&meio), "meio da entrada: {meio}");
        assert_eq!(render(2.5), 255, "depois da duração, frame cheio");
    }

    #[test]
    fn geradores_de_texto_desenham() {
        let base_clip = |preset: TextPreset| {
            let mut c = Clip::new(1, "x.mp4".into(), crate::model::MediaKind::Video, 4.0, 320, 180, false);
            c.text = "brat summer".into();
            c.apply_text_preset(preset);
            c
        };
        let render = |preset: TextPreset, t: f64| {
            let clip = base_clip(preset);
            let mut f = Frame::new(320, 180);
            for px in f.data.chunks_exact_mut(4) {
                px[3] = 255;
            }
            process_clip_frame(&mut f, &clip, t, t, &mut FxState::default());
            f
        };
        // Brat: fundo verde brat dominante + texto escuro
        let f = render(TextPreset::Brat, 1.0);
        let green = f.data.chunks_exact(4)
            .filter(|p| p[1] > 150 && p[0] > 80 && p[0] < 200 && p[2] < 80).count();
        let dark = f.data.chunks_exact(4)
            .filter(|p| p[0] < 60 && p[1] < 90 && p[2] < 60).count();
        assert!(green > 30000, "fundo brat fraco: {green}");
        assert!(dark > 100, "texto brat não apareceu: {dark}");
        // ticker: tarja vermelha embaixo
        let f = render(TextPreset::TickerTape, 1.0);
        let red = f.data.chunks_exact(4)
            .filter(|p| p[0] > 120 && p[1] < 60 && p[2] < 80).count();
        assert!(red > 1000, "tarja de notícias fraca: {red}");
        // créditos andam: frame do começo != frame do fim
        let a = render(TextPreset::Scroll, 0.2);
        let b = render(TextPreset::Scroll, 3.5);
        assert_ne!(a.data, b.data);
        // todos os geradores rodam sem panicar
        for &preset in TextPreset::all() {
            let _ = render(preset, 1.3);
        }
    }

    #[test]
    fn clipe_de_texto_transparente_compoe_com_alpha() {
        let render_text = |preset: TextPreset, transparent: bool, t: f64| {
            let clip = Clip::new_text(1, preset, 1, 0.0, transparent);
            // frame placeholder preto opaco, igual ao decoder lavfi
            let mut f = Frame::new(320, 180);
            for px in f.data.chunks_exact_mut(4) {
                px[3] = 255;
            }
            process_clip_frame(&mut f, &clip, t, t, &mut FxState::default());
            f
        };
        // transparente: canto sem alpha, texto com alpha
        let f = render_text(TextPreset::Typewriter, true, 2.0);
        assert_eq!(f.data[3], 0, "canto devia ser transparente");
        let opaque = f.data.chunks_exact(4).filter(|p| p[3] == 255).count();
        assert!(opaque > 100, "texto sem alpha: {opaque} pixels opacos");
        // compõe sobre o vídeo de baixo sem apagar o fundo
        let mut base = Frame::new(320, 180);
        for px in base.data.chunks_exact_mut(4) {
            px[0] = 200;
            px[3] = 255;
        }
        blend_frames(&mut base, &f, BlendMode::Normal, 1.0, 0);
        assert_eq!(&base.data[0..4], &[200, 0, 0, 255], "fundo apagado");
        let changed = base.data.chunks_exact(4).filter(|p| p[0] != 200).count();
        assert!(changed > 100, "texto não compôs: {changed}");
        // toggle desligado: fundo escuro opaco
        let f = render_text(TextPreset::Typewriter, false, 2.0);
        assert_eq!(f.data[3], 255);
        assert!(f.data[0] < 60 && f.data[1] < 60);
        // Brat: verde mesmo com o toggle ligado
        let f = render_text(TextPreset::Brat, true, 1.0);
        assert_eq!(f.data[3], 255);
        assert!(f.data[1] > 150, "brat não ficou verde: {:?}", &f.data[0..4]);
        // Fade In and Out no começo: alpha parcial, não preto
        let f = render_text(TextPreset::FadeInOut, true, 0.2);
        let max_alpha = f.data.chunks_exact(4).map(|p| p[3]).max().unwrap();
        assert!(max_alpha > 0 && max_alpha < 255, "fade sem alpha parcial: {max_alpha}");
        // Brat palavra por palavra: mais texto escuro no fim
        let dark_at = |t: f64| {
            let mut clip = Clip::new_text(1, TextPreset::Brat, 1, 0.0, false);
            clip.text = "um dois tres quatro cinco seis".into();
            let mut f = Frame::new(320, 180);
            process_clip_frame(&mut f, &clip, t, t, &mut FxState::default());
            f.data
                .chunks_exact(4)
                .filter(|p| p[0] < 60 && p[1] < 90 && p[2] < 60)
                .count()
        };
        let (inicio, meio, fim) = (dark_at(0.1), dark_at(2.0), dark_at(3.9));
        assert!(inicio > 0, "primeira palavra não apareceu");
        assert!(meio > inicio, "palavras não acumularam: {inicio} -> {meio}");
        // no fim a fonte diminui pra caber/quebrar linha, então
        // pixel escuro pode cair mesmo com mais palavras
        assert!(fim > inicio, "palavras não acumularam: {inicio} -> {fim}");
        // modo "palavra que se junta": no meio só a palavra atual
        // (menos texto que acumulando), no fim a frase inteira
        let dark_mode = |mode: crate::model::BratMode, t: f64| {
            let mut clip = Clip::new_text(1, TextPreset::Brat, 1, 0.0, false);
            clip.text = "um dois tres quatro cinco seis".into();
            clip.brat_mode = mode;
            let mut f = Frame::new(320, 180);
            process_clip_frame(&mut f, &clip, t, t, &mut FxState::default());
            f.data.chunks_exact(4).filter(|p| p[0] < 60 && p[1] < 90 && p[2] < 60).count()
        };
        let junta_meio = dark_mode(crate::model::BratMode::Joining, 2.0);
        assert!(junta_meio > 0 && junta_meio < meio, "joining no meio: {junta_meio} vs {meio}");
        assert!(dark_mode(crate::model::BratMode::Joining, 3.9) > junta_meio);
        // frase longa: quebra em 2+ linhas, bloco centralizado
        // (centroide perto do meio vertical, não descendo)
        let (wrapped, sz) = brat_wrap(
            "brat summer palavra por palavra quebrando a linha de baixo",
            320,
            48.0,
        );
        assert!(wrapped.lines().count() >= 2, "não quebrou: {wrapped:?}");
        assert!(sz >= 48.0 * 0.6, "fonte minúscula: {sz}");
        // frase curta: uma linha só, tamanho cheio
        let (one, sz1) = brat_wrap("brat", 320, 48.0);
        assert_eq!(one, "brat");
        assert_eq!(sz1, 48.0);
        let centroid_y = |t: f64| {
            let mut clip = Clip::new_text(1, TextPreset::Brat, 1, 0.0, false);
            clip.text = "um dois tres quatro cinco seis sete oito nove dez".into();
            let mut f = Frame::new(320, 180);
            process_clip_frame(&mut f, &clip, t, t, &mut FxState::default());
            let (mut sum, mut n) = (0f64, 0f64);
            for (i, p) in f.data.chunks_exact(4).enumerate() {
                if p[0] < 60 && p[1] < 90 && p[2] < 60 {
                    sum += (i / 320) as f64;
                    n += 1.0;
                }
            }
            sum / n.max(1.0)
        };
        let cy = centroid_y(3.9);
        assert!((cy - 90.0).abs() < 25.0, "bloco fora do centro: {cy}");
    }

    #[test]
    fn every_visualizer_style_draws_something_different() {
        let mut bands = [0.0f32; 24];
        for (i, b) in bands.iter_mut().enumerate() {
            *b = 0.25 + 0.7 * ((i as f32 * 1.7).sin() * 0.5 + 0.5);
        }
        let mut seen: Vec<Vec<u8>> = Vec::new();
        for &style in crate::model::AudioVisual::all() {
            let mut f = Frame::new(320, 180);
            draw_visualizer(&mut f, style, 1.37, 0.8, &bands);
            let lit = f
                .data
                .chunks_exact(4)
                .filter(|px| px[0] > 60 || px[2] > 90)
                .count();
            assert!(lit > 300, "{style:?} desenhou só {lit} pixels acesos");
            assert!(
                seen.iter().all(|prev| prev != &f.data),
                "{style:?} ficou igual a outro estilo"
            );
            seen.push(f.data);
        }
        assert_eq!(seen.len(), 12);
    }
}
