//! Drawing: rounded rectangles via tiny-skia, text via fontdue.

use std::collections::HashMap;

use fontdue::{Font, FontSettings, Metrics};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Rect, Transform};

#[derive(Clone, Copy)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

pub struct Renderer {
    font: Option<Font>,
    glyphs: HashMap<(char, u32), (Metrics, Vec<u8>)>,
}

/// Ask fontconfig for a UI font file once at startup.
fn find_font() -> Option<Vec<u8>> {
    let path = std::process::Command::new("fc-match")
        .args(["-f", "%{file}", "sans-serif:weight=medium"])
        .output()
        .ok()
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .filter(|path| !path.is_empty());
    let fallbacks = [
        "/usr/share/fonts/google-noto-vf/NotoSans[wght].ttf",
        "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
    ];
    path.into_iter()
        .chain(fallbacks.iter().map(|s| s.to_string()))
        .find_map(|path| std::fs::read(path).ok())
}

impl Renderer {
    pub fn new() -> Self {
        let font = find_font().and_then(|bytes| Font::from_bytes(bytes, FontSettings::default()).ok());
        if font.is_none() {
            eprintln!("vboard: no font found; labels will be missing");
        }
        Renderer { font, glyphs: HashMap::new() }
    }

    pub fn has_glyph(&self, ch: char) -> bool {
        self.font.as_ref().is_some_and(|f| f.lookup_glyph_index(ch) != 0)
    }

    #[allow(clippy::too_many_arguments)] // drawing primitives: a rect is four numbers
    pub fn fill_round_rect(&self, pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, color: Rgba) {
        let Some(path) = round_rect(x, y, w, h, r) else { return };
        let mut paint = Paint::default();
        paint.set_color_rgba8(color.0, color.1, color.2, color.3);
        paint.anti_alias = true;
        pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }

    #[allow(clippy::too_many_arguments)] // drawing primitives: a rect is four numbers
    pub fn stroke_round_rect(&self, pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, color: Rgba) {
        let Some(path) = round_rect(x, y, w, h, r) else { return };
        let mut paint = Paint::default();
        paint.set_color_rgba8(color.0, color.1, color.2, color.3);
        paint.anti_alias = true;
        let stroke = tiny_skia::Stroke { width, ..Default::default() };
        pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }

    /// Filled polygon (used for arrow icons, which many UI fonts lack).
    pub fn fill_polygon(&self, pixmap: &mut Pixmap, points: &[(f32, f32)], color: Rgba) {
        let mut pb = PathBuilder::new();
        for (i, &(x, y)) in points.iter().enumerate() {
            if i == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
        }
        pb.close();
        let Some(path) = pb.finish() else { return };
        let mut paint = Paint::default();
        paint.set_color_rgba8(color.0, color.1, color.2, color.3);
        paint.anti_alias = true;
        pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }

    pub fn line(&self, pixmap: &mut Pixmap, from: (f32, f32), to: (f32, f32), width: f32, color: Rgba) {
        let mut pb = PathBuilder::new();
        pb.move_to(from.0, from.1);
        pb.line_to(to.0, to.1);
        let Some(path) = pb.finish() else { return };
        let mut paint = Paint::default();
        paint.set_color_rgba8(color.0, color.1, color.2, color.3);
        paint.anti_alias = true;
        let stroke = tiny_skia::Stroke { width, line_cap: tiny_skia::LineCap::Round, ..Default::default() };
        pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }

    pub fn text_width(&mut self, text: &str, px: f32) -> f32 {
        text.chars().map(|ch| self.glyph(ch, px).0.advance_width).sum()
    }

    /// Draw `text` centred in the given box, shrinking it to fit if needed.
    #[allow(clippy::too_many_arguments)] // drawing primitives: a rect is four numbers
    pub fn text_centered(&mut self, pixmap: &mut Pixmap, text: &str, cx: f32, cy: f32, max_w: f32, px: f32, color: Rgba) {
        if self.font.is_none() {
            return;
        }
        let mut px = px;
        let width = self.text_width(text, px);
        if width > max_w && width > 0.0 {
            px = (px * max_w / width).max(6.0);
        }
        let line = self.font.as_ref().and_then(|font| font.horizontal_line_metrics(px));
        let (ascent, descent) = line.map_or((px * 0.8, -px * 0.2), |l| (l.ascent, l.descent));
        let baseline = cy + (ascent + descent) / 2.0;
        let mut pen_x = cx - self.text_width(text, px) / 2.0;
        for ch in text.chars() {
            let (metrics, bitmap) = self.glyph(ch, px).clone();
            let gx = (pen_x + metrics.xmin as f32).round() as i32;
            let gy = (baseline - metrics.height as f32 - metrics.ymin as f32).round() as i32;
            blend_coverage(pixmap, gx, gy, metrics.width, metrics.height, &bitmap, color);
            pen_x += metrics.advance_width;
        }
    }

    fn glyph(&mut self, ch: char, px: f32) -> &(Metrics, Vec<u8>) {
        let key = (ch, (px * 4.0).round() as u32);
        let font = self.font.as_ref();
        self.glyphs.entry(key).or_insert_with(|| match font {
            Some(font) => font.rasterize(ch, px),
            None => (Metrics::default(), Vec::new()),
        })
    }
}

fn round_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    if r == 0.0 {
        return Some(PathBuilder::from_rect(Rect::from_xywh(x, y, w, h)?));
    }
    // Cubic approximation of quarter circles.
    let k = r * 0.552_284_8;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

/// Source-over blend a coverage mask in `color` onto the premultiplied pixmap.
fn blend_coverage(pixmap: &mut Pixmap, x0: i32, y0: i32, w: usize, h: usize, coverage: &[u8], color: Rgba) {
    let (pw, ph) = (pixmap.width() as i32, pixmap.height() as i32);
    let data = pixmap.data_mut();
    for row in 0..h as i32 {
        let y = y0 + row;
        if y < 0 || y >= ph {
            continue;
        }
        for col in 0..w as i32 {
            let x = x0 + col;
            if x < 0 || x >= pw {
                continue;
            }
            let cov = coverage[(row as usize) * w + col as usize] as u32;
            if cov == 0 {
                continue;
            }
            let a = cov * color.3 as u32 / 255;
            let i = ((y * pw + x) * 4) as usize;
            let inv = 255 - a;
            data[i] = ((color.0 as u32 * a + data[i] as u32 * inv) / 255) as u8;
            data[i + 1] = ((color.1 as u32 * a + data[i + 1] as u32 * inv) / 255) as u8;
            data[i + 2] = ((color.2 as u32 * a + data[i + 2] as u32 * inv) / 255) as u8;
            data[i + 3] = (a + data[i + 3] as u32 * inv / 255) as u8;
        }
    }
}

/// Copy a premultiplied RGBA pixmap into a Wayland ARGB8888 (little-endian BGRA) buffer.
pub fn copy_to_argb(pixmap: &Pixmap, out: &mut [u8]) {
    for (src, dst) in pixmap.data().as_chunks::<4>().0.iter().zip(out.as_chunks_mut::<4>().0.iter_mut()) {
        dst[0] = src[2];
        dst[1] = src[1];
        dst[2] = src[0];
        dst[3] = src[3];
    }
}
