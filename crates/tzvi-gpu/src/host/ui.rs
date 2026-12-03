//! The trainer's box. F1 and F3 stay Darner's menu and panel.
//!
//! How the layer's own boxes look: the frame-rate counter, the stats panel
//! (F3) and the settings menu (F1).
//!
//! They were dot letters of five by seven (`font.rs`) in white on an opaque
//! black box, copied over the picture with `CopyTextureRegion`: square, hard
//! and without colour ("it looks horrible", 2026-11-30). Here instead:
//!
//! - letters from the system's own fonts (Segoe UI, Consolas), drawn once by
//!   GDI in grey levels at the size the picture asks for ([`Font`]); nothing
//!   of a font is in the repository, and where GDI fails the dot letters
//!   stand in, scaled;
//! - a picture painted on the CPU with soft edges ([`Canvas`]): rounded
//!   boxes, bars, graphs with a line and a fading fill, in premultiplied
//!   colour with transparency;
//! - laid over the swap chain's buffer by a draw with blending ([`Layer`]):
//!   the picture shows through the boxes. One draw of a box-sized rectangle
//!   a frame, from a texture written only when what it says changes.
//!
//! The boxes are still made a few times a second at most, as before; the
//! frame itself only draws the texture.
//!
//! The trainer uses the canvas and the layer. The rest is the drawing the
//! full overlay would use, kept so that overlay can be tried later as one switch.
#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::{COLORREF, RECT, SIZE};
use windows::Win32::Graphics::Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, ID3DBlob};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::*;
use windows::core::PCWSTR;

use super::{Host, transition};

/// A colour with straight (not premultiplied) alpha, components 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Rgba(pub f32, pub f32, pub f32, pub f32);

impl Rgba {
    /// `0xRRGGBB`, opaque.
    pub(super) const fn hex(rgb: u32) -> Rgba {
        Rgba(((rgb >> 16) & 0xFF) as f32 / 255.0, ((rgb >> 8) & 0xFF) as f32 / 255.0, (rgb & 0xFF) as f32 / 255.0, 1.0)
    }

    pub(super) const fn alpha(self, a: f32) -> Rgba {
        Rgba(self.0, self.1, self.2, a)
    }

    /// Between `self` (at 0) and `other` (at 1).
    pub(super) fn mix(self, other: Rgba, t: f32) -> Rgba {
        let t = t.clamp(0.0, 1.0);
        let m = |a: f32, b: f32| a + (b - a) * t;
        Rgba(m(self.0, other.0), m(self.1, other.1), m(self.2, other.2), m(self.3, other.3))
    }
}

/// The palette: a dark glass box, light text, one accent and the three
/// colours of a reading that is good, middling or bad.
pub(super) mod palette {
    use super::Rgba;
    pub(in crate::host) const GLASS: Rgba = Rgba::hex(0x0B0F17).alpha(0.88);
    pub(in crate::host) const GLASS_TOP: Rgba = Rgba::hex(0x18202E).alpha(0.88);
    pub(in crate::host) const EDGE: Rgba = Rgba::hex(0xFFFFFF).alpha(0.10);
    pub(in crate::host) const TRACK: Rgba = Rgba::hex(0xFFFFFF).alpha(0.08);
    pub(in crate::host) const TEXT: Rgba = Rgba::hex(0xEEF2F7);
    pub(in crate::host) const DIM: Rgba = Rgba::hex(0x93A0B4);
    pub(in crate::host) const FAINT: Rgba = Rgba::hex(0x5D6878);
    pub(in crate::host) const ACCENT: Rgba = Rgba::hex(0x38BDF8);
    pub(in crate::host) const VIOLET: Rgba = Rgba::hex(0xA78BFA);
    pub(in crate::host) const GOOD: Rgba = Rgba::hex(0x4ADE80);
    pub(in crate::host) const FAIR: Rgba = Rgba::hex(0xFACC15);
    pub(in crate::host) const BAD: Rgba = Rgba::hex(0xF87171);
}

/// The colour of a frame rate: green from 30 a second (the title's own
/// rate), yellow from 20, red below.
pub(super) fn fps_colour(fps: f64) -> Rgba {
    if fps >= 29.5 {
        palette::GOOD
    } else if fps >= 20.0 {
        palette::FAIR
    } else {
        palette::BAD
    }
}

/// The colour of a share of something that fills up (memory): calm below
/// three quarters, yellow to nine tenths, red above.
pub(super) fn fill_colour(share: f64, calm: Rgba) -> Rgba {
    if share < 0.75 {
        calm
    } else if share < 0.9 {
        palette::FAIR
    } else {
        palette::BAD
    }
}

/// One letter: its grey levels, where they lie from the pen, and how far it
/// moves the pen.
#[derive(Clone, Default)]
struct Glyph {
    w: u32,
    h: u32,
    /// From the pen's position at the top of the line.
    left: i32,
    top: i32,
    advance: f32,
    coverage: Vec<u8>,
}

/// The printable ASCII letters of one face at one size.
pub(super) struct Font {
    /// The line's height and where the letters stand on it, in pixels.
    pub(super) height: i32,
    pub(super) ascent: i32,
    glyphs: Vec<Glyph>,
}

const FIRST: u8 = 32;
const LAST: u8 = 126;

/// Which face a box asks for.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Face {
    /// Segoe UI, regular.
    Sans,
    /// Segoe UI Semibold.
    Bold,
}

impl Font {
    /// `face` at `px` pixels a line, made once and kept.
    pub(super) fn get(face: Face, px: u32) -> &'static Font {
        static FONTS: OnceLock<Mutex<HashMap<(Face, u32), &'static Font>>> = OnceLock::new();
        let px = px.clamp(6, 200);
        let mut fonts = FONTS.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
        fonts.entry((face, px)).or_insert_with(|| {
            let made = match face {
                Face::Sans => Font::system(&["Segoe UI", "Arial"], px, 400),
                Face::Bold => Font::system(&["Segoe UI Semibold", "Segoe UI", "Arial"], px, 600),
            };
            Box::leak(Box::new(made.unwrap_or_else(|| Font::dots(px))))
        })
    }

    /// The first of `faces` the system has, drawn by GDI in grey levels.
    fn system(faces: &[&str], px: u32, weight: i32) -> Option<Font> {
        faces.iter().find_map(|face| Font::gdi(face, px, weight))
    }

    fn gdi(face: &str, px: u32, weight: i32) -> Option<Font> {
        let name: Vec<u16> = face.encode_utf16().chain([0]).collect();
        let side = (px * 2 + 8) as i32;
        // SAFETY: a memory DC and a DIB of our own, selected, drawn into and
        // read while they live, and deleted at the end.
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let font = CreateFontW(
                -(px as i32),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_TT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                0,
                PCWSTR(name.as_ptr()),
            );
            if font.is_invalid() {
                let _ = DeleteDC(dc);
                return None;
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: side,
                    biHeight: -side,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteObject(font.into());
                let _ = DeleteDC(dc);
                return None;
            };
            let old_bitmap = SelectObject(dc, bitmap.into());
            let old_font = SelectObject(dc, font.into());
            // The face asked for, or a substitute: GDI answers with what it has.
            let mut chosen = [0u16; 64];
            let got = GetTextFaceW(dc, Some(&mut chosen));
            let chosen = String::from_utf16_lossy(&chosen[..(got.max(1) as usize - 1).min(63)]);
            let mut metrics = TEXTMETRICW::default();
            let measured = GetTextMetricsW(dc, &mut metrics).as_bool();
            let mut made = None;
            if measured && chosen.eq_ignore_ascii_case(face) {
                SetBkMode(dc, OPAQUE);
                SetBkColor(dc, COLORREF(0));
                SetTextColor(dc, COLORREF(0x00FF_FFFF));
                let pixels = std::slice::from_raw_parts_mut(bits.cast::<u32>(), (side * side) as usize);
                let pad = 4;
                let mut glyphs = Vec::with_capacity(usize::from(LAST - FIRST) + 1);
                for c in FIRST..=LAST {
                    pixels.fill(0);
                    let text = [u16::from(c)];
                    let _ = TextOutW(dc, pad, pad, &text);
                    let _ = GdiFlush();
                    let mut extent = SIZE::default();
                    let _ = GetTextExtentPoint32W(dc, &text, &mut extent);
                    glyphs.push(crop(pixels, side as u32, pad, extent.cx as f32));
                }
                made = Some(Font { height: metrics.tmHeight, ascent: metrics.tmAscent, glyphs });
            }
            SelectObject(dc, old_font);
            SelectObject(dc, old_bitmap);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteObject(font.into());
            let _ = DeleteDC(dc);
            made
        }
    }

    /// The dot letters, as big as `px` asks: where GDI made nothing.
    fn dots(px: u32) -> Font {
        let scale = (px / 9).max(1);
        let glyphs = (FIRST..=LAST)
            .map(|c| {
                let rows = super::font::glyph(c.to_ascii_uppercase());
                let (w, h) = (5 * scale, 7 * scale);
                let mut coverage = vec![0u8; (w * h) as usize];
                for y in 0..h {
                    for x in 0..w {
                        if (rows[(y / scale) as usize] >> (4 - x / scale)) & 1 != 0 {
                            coverage[(y * w + x) as usize] = 255;
                        }
                    }
                }
                Glyph { w, h, left: 0, top: scale as i32, advance: (6 * scale) as f32, coverage }
            })
            .collect();
        Font { height: (9 * scale) as i32, ascent: (8 * scale) as i32, glyphs }
    }

    fn glyph(&self, c: char) -> &Glyph {
        let code = u32::from(c);
        let c = if (u32::from(FIRST)..=u32::from(LAST)).contains(&code) { code as u8 } else { b'?' };
        &self.glyphs[usize::from(c - FIRST)]
    }

    /// How wide `text` is, in pixels.
    pub(super) fn width(&self, text: &str) -> f32 {
        text.chars().map(|c| self.glyph(c).advance).sum()
    }
}

/// The lit part of a letter drawn at (`pad`, `pad`) on a black square of
/// `side` pixels, as grey levels.
fn crop(pixels: &[u32], side: u32, pad: i32, advance: f32) -> Glyph {
    let level = |x: u32, y: u32| {
        let p = pixels[(y * side + x) as usize];
        ((p & 0xFF).max((p >> 8) & 0xFF).max((p >> 16) & 0xFF)) as u8
    };
    let (mut x0, mut y0, mut x1, mut y1) = (side, side, 0, 0);
    for y in 0..side {
        for x in 0..side {
            if level(x, y) > 0 {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            }
        }
    }
    if x0 >= x1 {
        return Glyph { advance, ..Glyph::default() };
    }
    let (w, h) = (x1 - x0, y1 - y0);
    let mut coverage = Vec::with_capacity((w * h) as usize);
    for y in y0..y1 {
        for x in x0..x1 {
            coverage.push(level(x, y));
        }
    }
    Glyph { w, h, left: x0 as i32 - pad, top: y0 as i32 - pad, advance, coverage }
}

/// A picture in premultiplied colour, transparent where nothing is drawn.
pub(super) struct Canvas {
    pub(super) w: u32,
    pub(super) h: u32,
    px: Vec<[f32; 4]>,
    /// How much the line being drawn covers each pixel ([`Canvas::graph`]).
    line: Vec<f32>,
}

impl Canvas {
    pub(super) fn new(w: u32, h: u32) -> Canvas {
        Canvas { w, h, px: vec![[0.0; 4]; (w * h) as usize], line: vec![0.0; (w * h) as usize] }
    }

    /// `colour` over pixel (`x`, `y`), covering `cover` of it.
    fn put(&mut self, x: i32, y: i32, colour: Rgba, cover: f32) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 || cover <= 0.0 {
            return;
        }
        let a = (colour.3 * cover).clamp(0.0, 1.0);
        let p = &mut self.px[(y as u32 * self.w + x as u32) as usize];
        let keep = 1.0 - a;
        p[0] = colour.0 * a + p[0] * keep;
        p[1] = colour.1 * a + p[1] * keep;
        p[2] = colour.2 * a + p[2] * keep;
        p[3] = a + p[3] * keep;
    }

    /// A box with rounded corners of radius `r`, edges smoothed.
    pub(super) fn round_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, colour: Rgba) {
        self.round_rect_with(x, y, w, h, r, |_| colour);
    }

    /// [`Canvas::round_rect`] with a colour by height (0 at the top, 1 at
    /// the bottom): a gradient.
    pub(super) fn round_rect_with(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, colour: impl Fn(f32) -> Rgba) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
        let (cx, cy, hw, hh) = (x + w / 2.0, y + h / 2.0, w / 2.0, h / 2.0);
        for py in y.floor() as i32..(y + h).ceil() as i32 {
            let row = colour(((py as f32 + 0.5 - y) / h).clamp(0.0, 1.0));
            for px in x.floor() as i32..(x + w).ceil() as i32 {
                let d = rounded_distance(px as f32 + 0.5 - cx, py as f32 + 0.5 - cy, hw, hh, r);
                self.put(px, py, row, (0.5 - d).clamp(0.0, 1.0));
            }
        }
    }

    /// A rounded outline `thick` pixels wide, inside the box.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn round_outline(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, thick: f32, colour: Rgba) {
        let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
        let (cx, cy, hw, hh) = (x + w / 2.0, y + h / 2.0, w / 2.0, h / 2.0);
        for py in y.floor() as i32..(y + h).ceil() as i32 {
            for px in x.floor() as i32..(x + w).ceil() as i32 {
                let d = rounded_distance(px as f32 + 0.5 - cx, py as f32 + 0.5 - cy, hw, hh, r);
                let inside = (0.5 - d).clamp(0.0, 1.0);
                let inner = (0.5 - (d + thick)).clamp(0.0, 1.0);
                self.put(px, py, colour, inside - inner);
            }
        }
    }

    /// A bar `frac` full: a rounded track and its filled part.
    pub(super) fn bar(&mut self, x: f32, y: f32, w: f32, h: f32, frac: f32, fill: Rgba) {
        self.round_rect(x, y, w, h, h / 2.0, palette::TRACK);
        let filled = (w * frac.clamp(0.0, 1.0)).max(if frac > 0.0 { h } else { 0.0 });
        let bright = fill.mix(Rgba::hex(0xFFFFFF), 0.25);
        self.round_rect_with(x, y, filled, h, h / 2.0, |t| bright.mix(fill, t));
    }

    /// A line `thick` pixels wide across, from `x` to `x + w` at `y`.
    pub(super) fn hline(&mut self, x: f32, y: f32, w: f32, thick: f32, colour: Rgba) {
        self.round_rect(x, y, w, thick, 0.0, colour);
    }

    /// A dashed line across.
    pub(super) fn dashed(&mut self, x: f32, y: f32, w: f32, dash: f32, colour: Rgba) {
        let mut at = x;
        while at < x + w {
            self.round_rect(at, y, dash.min(x + w - at), 1.0, 0.0, colour);
            at += dash * 2.0;
        }
    }

    /// `samples` (0 to 1 of the graph's height, the newest last) as a line
    /// over a fill that fades to nothing at the bottom, drawn right to left
    /// so the newest is at the right edge; one sample a `step` pixels.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn graph(&mut self, x: f32, y: f32, w: f32, h: f32, samples: &[f32], step: f32, colour: Rgba) {
        if samples.len() < 2 || step <= 0.0 {
            return;
        }
        self.line.fill(0.0);
        let height = |v: f32| y + h - v.clamp(0.0, 1.0) * (h - 1.0);
        let count = ((w / step) as usize + 1).min(samples.len());
        let shown = &samples[samples.len() - count..];
        let at = |i: usize| x + w - (count - 1 - i) as f32 * step;
        let left = at(0).max(x);
        // The fill: under the line, per column.
        for px in left.floor() as i32..(x + w).ceil() as i32 {
            let fx = px as f32 + 0.5;
            let k = ((fx - at(0)) / step).clamp(0.0, (count - 1) as f32);
            let i = (k.floor() as usize).min(count - 2);
            let t = k - i as f32;
            let top = height(shown[i] + (shown[i + 1] - shown[i]) * t);
            for py in top.floor() as i32..(y + h).ceil() as i32 {
                let depth = ((py as f32 - top) / (y + h - top).max(1.0)).clamp(0.0, 1.0);
                let cover = if (py as f32) < top { 1.0 - (top - py as f32) } else { 1.0 };
                self.put(px, py, colour.alpha(0.30 * (1.0 - depth)), cover);
            }
        }
        // The line: segments with soft edges.
        for i in 0..count - 1 {
            self.segment(at(i), height(shown[i]), at(i + 1), height(shown[i + 1]), 1.6, colour);
        }
    }

    /// A line from (`x0`, `y0`) to (`x1`, `y1`), `thick` wide, ends round.
    fn segment(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, thick: f32, colour: Rgba) {
        let pad = thick + 1.0;
        let (dx, dy) = (x1 - x0, y1 - y0);
        let len2 = (dx * dx + dy * dy).max(1e-6);
        for py in (y0.min(y1) - pad).floor() as i32..(y0.max(y1) + pad).ceil() as i32 {
            for px in (x0.min(x1) - pad).floor() as i32..(x0.max(x1) + pad).ceil() as i32 {
                let (fx, fy) = (px as f32 + 0.5, py as f32 + 0.5);
                let t = (((fx - x0) * dx + (fy - y0) * dy) / len2).clamp(0.0, 1.0);
                let (ex, ey) = (fx - (x0 + dx * t), fy - (y0 + dy * t));
                let d = (ex * ex + ey * ey).sqrt() - thick / 2.0;
                let cover = (0.5 - d).clamp(0.0, 1.0);
                if cover <= 0.0 || px < 0 || py < 0 || px >= self.w as i32 || py >= self.h as i32 {
                    continue;
                }
                // The segments of a line overlap at their ends: a pixel the
                // line already covers as much is left, not darkened twice.
                let mark = &mut self.line[(py as u32 * self.w + px as u32) as usize];
                if cover > *mark {
                    let more = (cover - *mark) / (1.0 - *mark).max(1e-3);
                    *mark = cover;
                    self.put(px, py, colour, more);
                }
            }
        }
    }

    /// `text` in `font`, its line's top at `y`, from `x`; where the pen ends.
    pub(super) fn text(&mut self, font: &Font, x: f32, y: f32, text: &str, colour: Rgba) -> f32 {
        let mut pen = x;
        for c in text.chars() {
            let g = font.glyph(c);
            let (gx, gy) = (pen.round() as i32 + g.left, y.round() as i32 + g.top);
            for row in 0..g.h {
                for col in 0..g.w {
                    let cover = f32::from(g.coverage[(row * g.w + col) as usize]) / 255.0;
                    self.put(gx + col as i32, gy + row as i32, colour, cover);
                }
            }
            pen += g.advance;
        }
        pen
    }

    /// `text` ending at `right`.
    pub(super) fn text_right(&mut self, font: &Font, right: f32, y: f32, text: &str, colour: Rgba) -> f32 {
        self.text(font, right - font.width(text), y, text, colour)
    }

    /// The picture as rows of RGBA bytes (premultiplied), `pitch` bytes apart.
    fn bytes(&self, pitch: usize) -> Vec<u8> {
        let mut out = vec![0u8; pitch * self.h as usize];
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        for y in 0..self.h as usize {
            for x in 0..self.w as usize {
                let p = self.px[y * self.w as usize + x];
                let at = y * pitch + x * 4;
                out[at..at + 4].copy_from_slice(&[byte(p[0]), byte(p[1]), byte(p[2]), byte(p[3])]);
            }
        }
        out
    }

    /// The premultiplied colour at a pixel, for tests.
    #[cfg(test)]
    pub(super) fn at(&self, x: u32, y: u32) -> [f32; 4] {
        self.px[(y * self.w + x) as usize]
    }

    /// For looking at a design without the game: the box over a stand-in
    /// picture (a dusk-coloured gradient with a bright stripe), as a PNG in
    /// the folder `TZVI_UI_PREVIEW` names, which must lie outside the
    /// repository. Nothing without it.
    #[cfg(test)]
    pub(super) fn preview(&self, name: &str) {
        let Some(dir) = std::env::var_os("TZVI_UI_PREVIEW") else { return };
        let dir = std::path::PathBuf::from(dir);
        // Pictures never go into the repository (docs/asset-policy.md).
        let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let _ = std::fs::create_dir_all(&dir);
        match (dir.canonicalize(), repo.canonicalize()) {
            (Ok(dir), Ok(repo)) if !dir.starts_with(&repo) => {}
            _ => return,
        }
        let (w, h) = (self.w + 40, self.h + 40);
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for y in 0..h {
            for x in 0..w {
                let t = y as f32 / h as f32;
                let mut back = [0.55 - 0.35 * t, 0.42 - 0.25 * t, 0.50 - 0.15 * t];
                if (x + y) % 90 < 12 {
                    back = [0.95, 0.85, 0.6];
                }
                let p = if x >= 20 && y >= 20 && x < self.w + 20 && y < self.h + 20 {
                    self.px[((y - 20) * self.w + (x - 20)) as usize]
                } else {
                    [0.0; 4]
                };
                for k in 0..3 {
                    rgb.push(((p[k] + back[k] * (1.0 - p[3])).clamp(0.0, 1.0) * 255.0) as u8);
                }
            }
        }
        let _ = std::fs::write(dir.join(format!("{name}.png")), png(w, h, &rgb));
    }
}

/// An RGB picture as a PNG file: one IDAT of stored (uncompressed) deflate
/// blocks. For [`Canvas::preview`].
#[cfg(test)]
fn png(w: u32, h: u32, rgb: &[u8]) -> Vec<u8> {
    fn crc(bytes: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in bytes {
            c ^= u32::from(b);
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend(kind);
        out.extend(data);
        let c = crc(&out[start..]);
        out.extend(c.to_be_bytes());
    }
    let mut raw = Vec::with_capacity(((w * 3 + 1) * h) as usize);
    for row in rgb.chunks((w * 3) as usize) {
        raw.push(0);
        raw.extend(row);
    }
    let mut z = vec![0x78, 0x01];
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, block) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        let len = block.len() as u16;
        z.extend(len.to_le_bytes());
        z.extend((!len).to_le_bytes());
        z.extend(*block);
    }
    z.extend(((b << 16) | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut header = Vec::new();
    header.extend(w.to_be_bytes());
    header.extend(h.to_be_bytes());
    header.extend([8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// How far (`x`, `y`) from a box's centre lies outside a box of half sizes
/// `hw` by `hh` with corners of radius `r` (negative: inside).
fn rounded_distance(x: f32, y: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = x.abs() - (hw - r);
    let qy = y.abs() - (hh - r);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

/// The pipeline that lays a box over the picture: a rectangle the box's
/// size, its pixels read 1:1 and blended (premultiplied: the box's colour
/// plus the picture's times what the box leaves of it).
const SOURCE: &str = r#"
#define RS "RootConstants(num32BitConstants=3, b0), DescriptorTable(SRV(t0), visibility=SHADER_VISIBILITY_PIXEL)"
Texture2D<float4> layer : register(t0);
cbuffer At : register(b0) { int2 at; uint linear_out; };
[RootSignature(RS)]
float4 vs(uint id : SV_VertexID) : SV_Position {
    float2 uv = float2((id << 1) & 2, id & 2);
    return float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
}
[RootSignature(RS)]
float4 ps(float4 p : SV_Position) : SV_Target {
    float4 c = layer.Load(int3(int2(p.xy) - at, 0));
    // A float swap chain holds linear light: the box's colours are display
    // values, near enough squared.
    if (linear_out != 0) c.rgb = c.a > 0 ? c.rgb * (c.rgb / c.a) : 0;
    return c;
}
"#;

/// The root signature and, by swap chain format, the pipeline.
struct Pipeline {
    root: ID3D12RootSignature,
    psos: HashMap<i32, ID3D12PipelineState>,
}

// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Pipeline {}

static PIPELINE: Mutex<Option<Pipeline>> = Mutex::new(None);

fn compile(entry: &str, target: &str) -> windows::core::Result<ID3DBlob> {
    crate::hlsl::blob(&crate::hlsl::compile_for("overlay", SOURCE, entry, target)?)
}

/// The pipeline for `format`, made at its first use.
fn pipeline(host: &Host, format: DXGI_FORMAT) -> Option<(ID3D12RootSignature, ID3D12PipelineState)> {
    let mut made = PIPELINE.lock().unwrap_or_else(|e| e.into_inner());
    if made.is_none() {
        let (vs, ps) = match (compile("vs", "vs_5_1"), compile("ps", "ps_5_1")) {
            (Ok(vs), Ok(ps)) => (vs, ps),
            (Err(e), _) | (_, Err(e)) => {
                tracing::warn!(error = %e, "overlay shaders not compiled: the boxes are not drawn");
                return None;
            }
        };
        // SAFETY: the blob's own bytes, alive through the call.
        let root: ID3D12RootSignature = unsafe {
            host.device
                .CreateRootSignature(0, std::slice::from_raw_parts(vs.GetBufferPointer().cast::<u8>(), vs.GetBufferSize()))
                .ok()?
        };
        *made = Some(Pipeline { root, psos: HashMap::new() });
        // Kept beside the pipelines: they are compiled again per format.
        BLOBS.get_or_init(|| Mutex::new(Some((vs, ps))));
    }
    let p = made.as_mut()?;
    if !p.psos.contains_key(&format.0) {
        let blobs = BLOBS.get()?.lock().unwrap_or_else(|e| e.into_inner());
        let (vs, ps) = blobs.as_ref()?;
        // SAFETY: the blobs live through the call; the description is ours.
        let pso = unsafe {
            let code = |b: &ID3DBlob| D3D12_SHADER_BYTECODE { pShaderBytecode: b.GetBufferPointer(), BytecodeLength: b.GetBufferSize() };
            let mut desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&p.root),
                VS: code(vs),
                PS: code(ps),
                SampleMask: u32::MAX,
                RasterizerState: D3D12_RASTERIZER_DESC { FillMode: D3D12_FILL_MODE_SOLID, CullMode: D3D12_CULL_MODE_NONE, ..Default::default() },
                PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                NumRenderTargets: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                ..Default::default()
            };
            desc.RTVFormats[0] = format;
            desc.BlendState.RenderTarget[0] = D3D12_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D12_BLEND_ONE,
                DestBlend: D3D12_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D12_BLEND_OP_ADD,
                SrcBlendAlpha: D3D12_BLEND_ONE,
                DestBlendAlpha: D3D12_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D12_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8,
                ..Default::default()
            };
            match host.device.CreateGraphicsPipelineState::<ID3D12PipelineState>(&desc) {
                Ok(pso) => pso,
                Err(e) => {
                    tracing::warn!(error = %e, format = format.0, "overlay pipeline not made: the boxes are not drawn");
                    return None;
                }
            }
        };
        p.psos.insert(format.0, pso);
    }
    Some((p.root.clone(), p.psos.get(&format.0)?.clone()))
}

/// The compiled shaders, for the pipelines of further formats.
static BLOBS: OnceLock<Mutex<Option<(ID3DBlob, ID3DBlob)>>> = OnceLock::new();

/// Whether a swap chain of `format` is drawn into by [`Layer`].
pub(super) fn drawable(format: DXGI_FORMAT) -> bool {
    matches!(
        format,
        DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_R10G10B10A2_UNORM | DXGI_FORMAT_R16G16B16A16_FLOAT
    )
}

/// Pictures in flight to the texture: one is written while the card may
/// still copy from the others.
const UPLOADS: usize = 4;

/// A box's texture on the card and the way its pictures go up to it.
pub(super) struct Layer {
    pub(super) w: u32,
    pub(super) h: u32,
    texture: ID3D12Resource,
    pitch: u32,
    uploads: Vec<(ID3D12Resource, *mut u8)>,
    turn: usize,
    fresh: bool,
    /// The texture was copied into before: it is in the pixel shader's state.
    used: bool,
    views: ID3D12DescriptorHeap,
}

// SAFETY: free-threaded resources, and memory only written under the presenter's lock.
unsafe impl Send for Layer {}

impl Layer {
    /// A box of `w` by `h` pixels.
    pub(super) fn new(host: &Host, w: u32, h: u32) -> Option<Layer> {
        let pitch = (w * 4).next_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT);
        let bytes = u64::from(pitch) * u64::from(h);
        let uploads = (0..UPLOADS).map(|_| host.upload_buffer(bytes)).collect::<Option<Vec<_>>>()?;
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(w),
            Height: h,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            ..Default::default()
        };
        let mut texture: Option<ID3D12Resource> = None;
        // SAFETY: plain creations; the view is written into our own heap's slot.
        unsafe {
            host.device
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut texture)
                .ok()?;
            let texture = texture?;
            let views: ID3D12DescriptorHeap = host
                .device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                    NumDescriptors: 1,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })
                .ok()?;
            let view = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
            };
            host.device.CreateShaderResourceView(&texture, Some(&view), views.GetCPUDescriptorHandleForHeapStart());
            Some(Layer { w, h, texture, pitch, uploads, turn: 0, fresh: false, used: false, views })
        }
    }

    /// `canvas` (as big as the box or smaller) is what the box shows from
    /// the next draw on.
    pub(super) fn write(&mut self, canvas: &Canvas) {
        if canvas.w > self.w || canvas.h > self.h {
            return;
        }
        let mut full = Canvas::new(self.w, self.h);
        for y in 0..canvas.h {
            let (from, to) = ((y * canvas.w) as usize, (y * self.w) as usize);
            full.px[to..to + canvas.w as usize].copy_from_slice(&canvas.px[from..from + canvas.w as usize]);
        }
        let bytes = full.bytes(self.pitch as usize);
        self.turn = (self.turn + 1) % UPLOADS;
        // SAFETY: a mapped upload buffer of this size, which the card copied from frames ago.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.uploads[self.turn].1, bytes.len()) };
        self.fresh = true;
    }

    /// Records the box drawn over `back` (of `screen` size and `format`, in
    /// the state to be copied into, and left so), its top left corner at
    /// `at`, `shown` of it (from its top left).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw(
        &mut self,
        host: &Host,
        list: &ID3D12GraphicsCommandList,
        back: &ID3D12Resource,
        at: (i32, i32),
        shown: (u32, u32),
        screen: (u32, u32),
        format: DXGI_FORMAT,
    ) -> bool {
        if !drawable(format) {
            return false;
        }
        let Some((root, pso)) = pipeline(host, format) else { return false };
        let left = at.0.max(0);
        let top = at.1.max(0);
        let right = (at.0 + shown.0.min(self.w) as i32).min(screen.0 as i32);
        let bottom = (at.1 + shown.1.min(self.h) as i32).min(screen.1 as i32);
        if right <= left || bottom <= top {
            return false;
        }
        // SAFETY: an open direct list, live resources; the copy reads an
        // upload buffer the card is done with; states as recorded.
        unsafe {
            if std::mem::take(&mut self.fresh) {
                if std::mem::replace(&mut self.used, true) {
                    crate::barstat::rb(list, &[transition(&self.texture, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_COPY_DEST)]);
                }
                let from = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(&self.uploads[self.turn].0),
                    Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                        PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                            Offset: 0,
                            Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: DXGI_FORMAT_R8G8B8A8_UNORM, Width: self.w, Height: self.h, Depth: 1, RowPitch: self.pitch },
                        },
                    },
                };
                let to = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(&self.texture),
                    Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
                };
                list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
                crate::barstat::rb(list, &[transition(&self.texture, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE)]);
            }
            if !self.used {
                return false;
            }
            crate::barstat::rb(list, &[transition(back, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_RENDER_TARGET)]);
            let rtv_desc = D3D12_RENDER_TARGET_VIEW_DESC {
                Format: format,
                ViewDimension: D3D12_RTV_DIMENSION_TEXTURE2D,
                Anonymous: D3D12_RENDER_TARGET_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_RTV { MipSlice: 0, PlaneSlice: 0 } },
            };
            let rtv = host.rtv(Some(back), Some(&rtv_desc));
            list.OMSetRenderTargets(1, Some(&rtv), false, None);
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetGraphicsRootSignature(&root);
            list.SetPipelineState(&pso);
            let constants = [at.0 as u32, at.1 as u32, u32::from(format == DXGI_FORMAT_R16G16B16A16_FLOAT)];
            list.SetGraphicsRoot32BitConstants(0, 3, constants.as_ptr().cast(), 0);
            list.SetGraphicsRootDescriptorTable(1, self.views.GetGPUDescriptorHandleForHeapStart());
            list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            list.RSSetViewports(&[D3D12_VIEWPORT {
                TopLeftX: left as f32,
                TopLeftY: top as f32,
                Width: (right - left) as f32,
                Height: (bottom - top) as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]);
            list.RSSetScissorRects(&[RECT { left, top, right, bottom }]);
            list.DrawInstanced(3, 1, 0, 0);
            crate::barstat::rb(list, &[transition(back, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_DEST)]);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rounded_box_is_soft_at_its_corners_and_solid_inside() {
        let mut c = Canvas::new(40, 20);
        c.round_rect(0.0, 0.0, 40.0, 20.0, 8.0, Rgba::hex(0xFFFFFF));
        assert!((c.at(20, 10)[3] - 1.0).abs() < 1e-6);
        assert_eq!(c.at(0, 0)[3], 0.0);
        let edge = c.at(2, 2)[3];
        assert!(edge > 0.0 && edge < 1.0, "{edge}");
    }

    #[test]
    fn colour_goes_over_what_is_there() {
        let mut c = Canvas::new(1, 1);
        c.put(0, 0, Rgba::hex(0xFF0000).alpha(0.5), 1.0);
        c.put(0, 0, Rgba::hex(0x0000FF).alpha(0.5), 1.0);
        let p = c.at(0, 0);
        assert!((p[3] - 0.75).abs() < 1e-6);
        assert!((p[2] - 0.5).abs() < 1e-6 && (p[0] - 0.25).abs() < 1e-6);
    }

    #[test]
    fn a_bar_fills_its_share() {
        let mut c = Canvas::new(100, 10);
        c.bar(0.0, 0.0, 100.0, 10.0, 0.5, palette::GOOD);
        // Filled at a quarter, only the track at three quarters.
        assert!(c.at(25, 5)[1] > c.at(75, 5)[1] + 0.3);
    }

    #[test]
    fn the_dot_letters_stand_in_and_measure() {
        let f = Font::dots(18);
        assert_eq!(f.width("AB"), 24.0);
        let mut c = Canvas::new(30, 20);
        let end = c.text(&f, 0.0, 0.0, "I", palette::TEXT);
        assert_eq!(end, 12.0);
        assert!(c.px.iter().any(|p| p[3] > 0.9));
    }

    #[test]
    fn letters_outside_ascii_are_question_marks() {
        let f = Font::dots(9);
        assert_eq!(f.glyph('é').coverage, f.glyph('?').coverage);
    }

    #[test]
    fn a_graph_puts_its_newest_sample_at_the_right() {
        let mut c = Canvas::new(50, 20);
        c.graph(0.0, 0.0, 50.0, 20.0, &[0.0, 0.0, 1.0], 5.0, palette::ACCENT);
        // Near the top at the right edge, nothing there at the left.
        assert!(c.at(49, 1)[3] > 0.3);
        assert_eq!(c.at(0, 1)[3], 0.0);
    }

    #[test]
    fn frame_rates_and_fills_are_coloured() {
        assert_eq!(fps_colour(30.0), palette::GOOD);
        assert_eq!(fps_colour(22.0), palette::FAIR);
        assert_eq!(fps_colour(9.0), palette::BAD);
        assert_eq!(fill_colour(0.5, palette::ACCENT), palette::ACCENT);
        assert_eq!(fill_colour(0.95, palette::ACCENT), palette::BAD);
    }
}
