//! Vector text and shape rasteriser. The exporter calls it directly and the preview fetches the
//! same bitmaps over the local server, so typography is identical in both.

use super::effects::parse_color;
use crate::error::{Error, Result};
use crate::timeline::*;
use cosmic_text::{Attrs, Buffer, Command, Family, FontSystem, Metrics, Shaping, Style, SwashCache, Weight, Wrap};
use parking_lot::Mutex;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use tiny_skia::{Color, FillRule, LineJoin, Paint, Path, PathBuilder, Pixmap, PremultipliedColorU8, Rect, Stroke, Transform};

/// Premultiplied RGBA. Displayed size is `w / oversample` canvas pixels.
#[derive(Debug)]
pub struct Raster {
    pub w: u32,
    pub h: u32,
    pub oversample: u32,
    pub data: Vec<u8>,
}

#[derive(Default)]
pub struct Fonts {
    sys: Mutex<Option<(FontSystem, SwashCache)>>,
    cache: Mutex<(HashMap<String, Arc<Raster>>, VecDeque<String>)>,
}

const CACHE_BYTES: usize = 256 << 20;

fn paint(c: [f32; 4]) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(Color::from_rgba(c[0], c[1], c[2], c[3]).unwrap_or(Color::WHITE));
    p.anti_alias = true;
    p
}

fn color(s: &str) -> Option<[f32; 4]> {
    parse_color(s).filter(|c| c[3] > 0.0)
}

fn pixmap(w: f32, h: f32) -> Result<Pixmap> {
    let (w, h) = (w.ceil().max(1.0) as u32, h.ceil().max(1.0) as u32);
    if w > 8192 || h > 8192 {
        return Err(Error::invalid("text or shape is too large to draw"));
    }
    Pixmap::new(w, h).ok_or_else(|| Error::Render("cannot allocate bitmap".into()))
}

/// Raster resolution multiplier so enlarged text stays sharp.
pub fn oversample(c: &Clip) -> u32 {
    let s = match c.props.get("scale") {
        Some(Value::Num(v)) => *v,
        Some(Value::Keyed { k }) => k.iter().map(|k| k.v).fold(1.0, f64::max),
        _ => 1.0,
    };
    if s > 2.0 { 4 } else if s > 1.05 { 2 } else { 1 }
}

struct Glyph {
    path: Path,
    /// Byte range start in the full text.
    at: usize,
}

impl Fonts {
    fn with<T>(&self, f: impl FnOnce(&mut FontSystem, &mut SwashCache) -> T) -> T {
        let mut g = self.sys.lock();
        let (fs, sc) = g.get_or_insert_with(|| (FontSystem::new(), SwashCache::new()));
        f(fs, sc)
    }

    pub fn families(&self) -> Vec<String> {
        self.with(|fs, _| {
            let set: std::collections::BTreeSet<String> = fs.db().faces().filter_map(|f| f.families.first().map(|n| n.0.clone())).filter(|n| !n.starts_with('@') && !n.starts_with('.')).collect();
            set.into_iter().collect()
        })
    }

    /// `canvas` is the output size in pixels.
    pub fn raster(&self, source: &Source, state: i32, over: u32, canvas: (u32, u32)) -> Result<Arc<Raster>> {
        // Word timings do not affect the bitmap, only the active index does.
        let key = match source {
            Source::Text { text, style, .. } => format!("{state}|{over}|{canvas:?}|{text}|{}", serde_json::to_string(style)?),
            s => format!("{over}|{canvas:?}|{}", serde_json::to_string(s)?),
        };
        if let Some(r) = self.cache.lock().0.get(&key) {
            return Ok(r.clone());
        }
        let k = canvas.1 as f32 / 1080.0 * over as f32;
        let pm = match source {
            Source::Text { text, style, .. } => self.text(text, style, state, k, canvas.0 as f32 * over as f32)?,
            Source::Shape { shape, w, h, fill, stroke_color, stroke_width, radius } => draw_shape(*shape, *w as f32 * k, *h as f32 * k, fill, stroke_color, *stroke_width as f32 * k, *radius as f32 * k)?,
            _ => return Err(Error::invalid("only text and shapes are rasterised")),
        };
        let r = Arc::new(Raster { w: pm.width(), h: pm.height(), oversample: over, data: pm.take() });
        let mut c = self.cache.lock();
        c.0.insert(key.clone(), r.clone());
        c.1.push_back(key);
        while c.0.values().map(|r| r.data.len()).sum::<usize>() > CACHE_BYTES {
            let Some(old) = c.1.pop_front() else { break };
            c.0.remove(&old);
        }
        Ok(r)
    }

    fn text(&self, text: &str, st: &TextStyle, state: i32, k: f32, canvas_w: f32) -> Result<Pixmap> {
        let text = if st.uppercase { text.to_uppercase() } else { text.to_string() };
        let size = (st.size as f32 * k).clamp(1.0, 2000.0);
        let line_h = size * (st.line_height as f32).clamp(0.5, 4.0);
        let wrap_w = canvas_w * (st.max_width as f32).clamp(0.05, 1.5);

        let (glyphs, block_w, block_h) = self.with(|fs, sc| {
            let mut buf = Buffer::new(fs, Metrics::new(size, line_h));
            let mut attrs = Attrs::new().family(Family::Name(&st.font)).weight(Weight(st.weight.clamp(100, 900)));
            if st.italic {
                attrs = attrs.style(Style::Italic);
            }
            if st.letter_spacing != 0.0 {
                attrs = attrs.letter_spacing((st.letter_spacing / st.size.max(1.0)) as f32);
            }
            buf.set_wrap(Wrap::WordOrGlyph);
            buf.set_size(Some(wrap_w), None);
            buf.set_text(&text, &attrs, Shaping::Advanced, None);
            buf.shape_until_scroll(fs, false);
            let mut starts = vec![0usize];
            starts.extend(text.char_indices().filter(|(_, c)| *c == '\n').map(|(i, _)| i + 1));
            let runs: Vec<_> = buf.layout_runs().map(|r| (r.line_i, r.line_y, r.line_top + r.line_height, r.line_w, r.glyphs.to_vec())).collect();
            let block_w = runs.iter().map(|r| r.3).fold(1.0, f32::max);
            let block_h = runs.iter().map(|r| r.2).fold(line_h, f32::max);
            let mut glyphs = vec![];
            for (li, y, _, w, gs) in runs {
                let ox = match st.align {
                    Align::Left => 0.0,
                    Align::Center => (block_w - w) / 2.0,
                    Align::Right => block_w - w,
                };
                for g in gs {
                    let key = g.physical((0.0, 0.0), 1.0).cache_key;
                    // Position with sub-pixel accuracy rather than the snapped physical position.
                    let (gx, gy) = (ox + g.x + g.font_size * g.x_offset, y + g.y - g.font_size * g.y_offset);
                    if let Some(p) = sc.get_outline_commands(fs, key).and_then(|c| to_path(c, gx, gy)) {
                        glyphs.push(Glyph { path: p, at: starts.get(li).copied().unwrap_or(0) + g.start });
                    }
                }
            }
            (glyphs, block_w, block_h)
        });

        let stroke_w = st.stroke_width as f32 * k;
        let shadow = color(&st.shadow_color).filter(|_| st.shadow_blur > 0.0 || st.shadow_x != 0.0 || st.shadow_y != 0.0);
        let blur = st.shadow_blur as f32 * k;
        let bg = color(&st.bg_color);
        let pad = if bg.is_some() { st.bg_pad as f32 * k } else { 0.0 };
        let shadow_room = if shadow.is_some() { blur * 1.6 + (st.shadow_x.abs().max(st.shadow_y.abs()) as f32) * k } else { 0.0 };
        let m = pad + stroke_w + shadow_room + size * 0.15 + 2.0;
        let (w, h) = (block_w + m * 2.0, block_h + m * 2.0);
        let mut out = pixmap(w, h)?;
        let at = Transform::from_translate(m, m);

        if let Some(c) = bg {
            let r = Rect::from_xywh(m - pad, m - pad * 0.6, block_w + pad * 2.0, block_h + pad * 1.2);
            if let Some(p) = r.and_then(|r| rounded(r, st.bg_radius as f32 * k)) {
                out.fill_path(&p, &paint(c), FillRule::Winding, Transform::identity(), None);
            }
        }

        // Which bytes are visible / highlighted in this state.
        let tokens = token_ranges(&text);
        let word_of = |at: usize| tokens.iter().rposition(|r| r.0 <= at).unwrap_or(0) as i32;
        let char_of = |at: usize| text[..at.min(text.len())].chars().count() as i32;
        let visible = |g: &Glyph| match st.reveal {
            Reveal::Words => word_of(g.at) <= state,
            Reveal::Typewriter => char_of(g.at) < state,
            _ => true,
        };
        let lit = |g: &Glyph| match st.reveal {
            Reveal::Highlight => word_of(g.at) == state,
            Reveal::Fill => word_of(g.at) <= state,
            _ => false,
        };
        let stroke = Stroke { width: stroke_w * 2.0, line_join: LineJoin::Round, ..Default::default() };
        let shown: Vec<&Glyph> = glyphs.iter().filter(|g| visible(g)).collect();

        if let Some(c) = shadow {
            let mut s = pixmap(w, h)?;
            let p = paint([c[0], c[1], c[2], 1.0]);
            let t = at.post_translate(st.shadow_x as f32 * k, st.shadow_y as f32 * k);
            for g in &shown {
                if stroke_w > 0.0 {
                    s.stroke_path(&g.path, &p, &stroke, t, None);
                }
                s.fill_path(&g.path, &p, FillRule::Winding, t, None);
            }
            blur_alpha(&mut s, blur * 0.5, c);
            out.draw_pixmap(0, 0, s.as_ref(), &Default::default(), Transform::identity(), None);
        }
        if stroke_w > 0.0 {
            if let Some(c) = color(&st.stroke_color) {
                let p = paint(c);
                shown.iter().for_each(|g| out.stroke_path(&g.path, &p, &stroke, at, None));
            }
        }
        let (base, hi) = (paint(color(&st.color).unwrap_or([1.0; 4])), paint(color(&st.highlight_color).unwrap_or([1.0; 4])));
        for g in &shown {
            out.fill_path(&g.path, if lit(g) { &hi } else { &base }, FillRule::Winding, at, None);
        }
        Ok(out)
    }
}

fn token_ranges(s: &str) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut start = None;
    for (i, c) in s.char_indices() {
        match (c.is_whitespace(), start) {
            (false, None) => start = Some(i),
            (true, Some(a)) => {
                out.push((a, i));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(a) = start {
        out.push((a, s.len()));
    }
    out
}

fn to_path(cmds: &[Command], ox: f32, oy: f32) -> Option<Path> {
    let mut b = PathBuilder::new();
    for c in cmds {
        match c {
            Command::MoveTo(p) => b.move_to(ox + p.x, oy - p.y),
            Command::LineTo(p) => b.line_to(ox + p.x, oy - p.y),
            Command::QuadTo(c, p) => b.quad_to(ox + c.x, oy - c.y, ox + p.x, oy - p.y),
            Command::CurveTo(c, d, p) => b.cubic_to(ox + c.x, oy - c.y, ox + d.x, oy - d.y, ox + p.x, oy - p.y),
            Command::Close => b.close(),
        }
    }
    b.finish()
}

fn rounded(r: Rect, radius: f32) -> Option<Path> {
    let q = radius.clamp(0.0, r.width().min(r.height()) / 2.0);
    if q < 0.5 {
        return Some(PathBuilder::from_rect(r));
    }
    let c = q * 0.447_715;
    let (l, t, rr, b) = (r.left(), r.top(), r.right(), r.bottom());
    let mut p = PathBuilder::new();
    p.move_to(l + q, t);
    p.line_to(rr - q, t);
    p.cubic_to(rr - c, t, rr, t + c, rr, t + q);
    p.line_to(rr, b - q);
    p.cubic_to(rr, b - c, rr - c, b, rr - q, b);
    p.line_to(l + q, b);
    p.cubic_to(l + c, b, l, b - c, l, b - q);
    p.line_to(l, t + q);
    p.cubic_to(l, t + c, l + c, t, l + q, t);
    p.close();
    p.finish()
}

/// Three box blurs approximate a gaussian; the result is tinted with `c`.
fn blur_alpha(pm: &mut Pixmap, sigma: f32, c: [f32; 4]) {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let mut a: Vec<f32> = pm.pixels().iter().map(|p| p.alpha() as f32).collect();
    let r = (sigma * 1.0).round() as usize;
    if r > 0 {
        let mut tmp = vec![0f32; a.len()];
        for _ in 0..3 {
            for y in 0..h {
                box_line(&a, &mut tmp, y * w, 1, w, r);
            }
            for x in 0..w {
                box_line(&tmp, &mut a, x, w, h, r);
            }
        }
    }
    for (p, a) in pm.pixels_mut().iter_mut().zip(a) {
        let v = a / 255.0 * c[3];
        let q = |x: f32| (x * v * 255.0).round().clamp(0.0, 255.0) as u8;
        let al = q(1.0);
        *p = PremultipliedColorU8::from_rgba(q(c[0]).min(al), q(c[1]).min(al), q(c[2]).min(al), al).unwrap();
    }
}

fn box_line(src: &[f32], dst: &mut [f32], start: usize, step: usize, n: usize, r: usize) {
    let at = |i: isize| if i < 0 || i >= n as isize { 0.0 } else { src[start + i as usize * step] };
    let norm = 1.0 / (2 * r + 1) as f32;
    let mut acc: f32 = (0..=r as isize).map(at).sum();
    for i in 0..n {
        dst[start + i * step] = acc * norm;
        acc += at(i as isize + r as isize + 1) - at(i as isize - r as isize);
    }
}

fn draw_shape(kind: ShapeKind, w: f32, h: f32, fill: &str, stroke_color: &str, stroke_w: f32, radius: f32) -> Result<Pixmap> {
    let (w, h) = (w.max(1.0), h.max(1.0));
    let m = stroke_w / 2.0 + 2.0;
    let mut pm = pixmap(w + m * 2.0, h + m * 2.0)?;
    let r = Rect::from_xywh(m, m, w, h).ok_or_else(|| Error::invalid("invalid shape size"))?;
    let poly = |pts: &[(f32, f32)]| {
        let mut b = PathBuilder::new();
        for (i, (x, y)) in pts.iter().enumerate() {
            let (x, y) = (m + x * w, m + y * h);
            if i == 0 { b.move_to(x, y) } else { b.line_to(x, y) }
        }
        b.close();
        b.finish()
    };
    let path = match kind {
        ShapeKind::Rect => rounded(r, radius),
        ShapeKind::Ellipse | ShapeKind::Ring => PathBuilder::from_oval(r),
        ShapeKind::Triangle => poly(&[(0.5, 0.0), (1.0, 1.0), (0.0, 1.0)]),
        ShapeKind::Arrow => poly(&[(0.0, 0.32), (0.62, 0.32), (0.62, 0.0), (1.0, 0.5), (0.62, 1.0), (0.62, 0.68), (0.0, 0.68)]),
        ShapeKind::Star => {
            let pts: Vec<_> = (0..10)
                .map(|i| {
                    let (a, q) = (i as f32 * std::f32::consts::PI / 5.0 - std::f32::consts::FRAC_PI_2, if i % 2 == 0 { 0.5 } else { 0.2 });
                    (0.5 + a.cos() * q, 0.5 + a.sin() * q)
                })
                .collect();
            poly(&pts)
        }
    }
    .ok_or_else(|| Error::invalid("invalid shape"))?;
    if kind != ShapeKind::Ring {
        if let Some(c) = color(fill) {
            pm.fill_path(&path, &paint(c), FillRule::Winding, Transform::identity(), None);
        }
    }
    let (sc, sw) = if kind == ShapeKind::Ring && stroke_w <= 0.0 { (fill, h * 0.05) } else { (stroke_color, stroke_w) };
    if sw > 0.0 {
        if let Some(c) = color(sc) {
            pm.stroke_path(&path, &paint(c), &Stroke { width: sw, line_join: LineJoin::Round, ..Default::default() }, Transform::identity(), None);
        }
    }
    Ok(pm)
}

/// Encodes a premultiplied raster as PNG for the preview.
pub fn to_png(r: &Raster) -> Result<Vec<u8>> {
    let mut straight = r.data.clone();
    for p in straight.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a > 0 && a < 255 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    encode_png(r.w, r.h, &straight)
}

pub fn encode_png(w: u32, h: u32, rgba: &[u8]) -> Result<Vec<u8>> {
    let mut out = vec![];
    let mut e = png::Encoder::new(&mut out, w, h);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.set_compression(png::Compression::Fast);
    let fail = |e: png::EncodingError| Error::Render(format!("png: {e}"));
    let mut wr = e.write_header().map_err(fail)?;
    wr.write_image_data(rgba).map_err(fail)?;
    wr.finish().map_err(fail)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_states_share_one_layout() {
        let f = Fonts::default();
        let src = |reveal| Source::Text { text: "Árvíztűrő tükörfúrógép works".into(), style: TextStyle { reveal, stroke_width: 6.0, ..Default::default() }, words: vec![] };
        let hl = src(Reveal::Highlight);
        let (a, b) = (f.raster(&hl, 0, 1, (1920, 1080)).unwrap(), f.raster(&hl, 1, 1, (1920, 1080)).unwrap());
        assert_eq!((a.w, a.h), (b.w, b.h));
        assert_ne!(a.data, b.data);
        assert!(a.data.chunks_exact(4).filter(|p| p[3] > 200).count() > 2000, "text was drawn");
        let hidden = f.raster(&src(Reveal::Typewriter), 0, 1, (1920, 1080)).unwrap();
        assert!(hidden.data.iter().all(|b| *b == 0));
    }
}
