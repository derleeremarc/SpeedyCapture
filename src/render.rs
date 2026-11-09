//! Anmerkungen ins Bild einbrennen (Export, Zwischenablage, Vorschaubilder).
//!
//! Formen über tiny-skia, Text über ab_glyph mit Segoe UI Semibold. Der Editor
//! nutzt für Text und Weichzeichnen dieselben Funktionen, damit die Vorschau dem
//! Ergebnis entspricht.

use crate::items::{norm, Item, Kind, P, R};
use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use image::RgbaImage;
use std::sync::OnceLock;
use tiny_skia::{BlendMode, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, PixmapPaint, Stroke, Transform};

pub fn font_bytes() -> Option<&'static [u8]> {
    static F: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    F.get_or_init(|| {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        let dir = std::path::Path::new(&windir).join("Fonts");
        ["seguisb.ttf", "segoeui.ttf", "arial.ttf"].iter().find_map(|n| std::fs::read(dir.join(n)).ok())
    })
    .as_deref()
}

fn font() -> Option<&'static FontVec> {
    static F: OnceLock<Option<FontVec>> = OnceLock::new();
    F.get_or_init(|| font_bytes().and_then(|b| FontVec::try_from_vec(b.to_vec()).ok())).as_ref()
}

/// Verhältnis Geviert (em) zu Zeilenhöhe der Anmerkungsschrift. egui skaliert nach
/// dem Geviert, ab_glyph (PxScale) nach Ober- plus Unterlänge.
pub fn em_scale() -> f32 {
    font()
        .and_then(|f| f.units_per_em().map(|em| em / f.height_unscaled()))
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(1.0)
}

// ---------------------------------------------------------------------------
// Geometrie, die Editor und Export teilen

/// Pfeil: Ende der Linie und Spitze (drei Punkte).
pub fn arrow_geom(a: P, b: P, w: f32) -> (P, [P; 3]) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = (dx * dx + dy * dy).sqrt().max(0.001);
    let (ux, uy) = (dx / len, dy / len);
    let head = (w * 3.2 + 9.0).min(len * 0.6);
    let half = head * 0.55;
    let base = [b[0] - ux * head, b[1] - uy * head];
    let p1 = [base[0] - uy * half, base[1] + ux * half];
    let p2 = [base[0] + uy * half, base[1] - ux * half];
    let line_end = [b[0] - ux * head * 0.7, b[1] - uy * head * 0.7];
    (line_end, [b, p1, p2])
}

pub fn corner_radius(r: R, w: f32) -> f32 {
    let r = norm(r);
    (w * 2.0 + 10.0).min((r[2] - r[0]).abs() / 2.0).min((r[3] - r[1]).abs() / 2.0)
}

/// Innenabstand und Rahmenstärke eines Textfelds (Bildpixel)
pub fn text_metrics(size: f32, boxed: bool) -> (f32, f32, f32) {
    if boxed {
        (size * 0.45, size * 0.28, (size * 0.09).max(2.0))
    } else {
        (size * 0.08, size * 0.04, 0.0)
    }
}

fn lines_layout(text: &str, px: f32) -> (Vec<(String, f32)>, f32, f32) {
    let Some(f) = font() else { return (vec![], 0.0, px * 1.2) };
    let sf = f.as_scaled(PxScale::from(px));
    let line_h = sf.ascent() - sf.descent() + sf.line_gap();
    let mut out = Vec::new();
    let mut maxw: f32 = 0.0;
    for line in text.split('\n') {
        let mut wsum = 0.0;
        let mut prev = None;
        for c in line.chars() {
            let g = sf.glyph_id(c);
            if let Some(p) = prev {
                wsum += sf.kern(p, g);
            }
            wsum += sf.h_advance(g);
            prev = Some(g);
        }
        maxw = maxw.max(wsum);
        out.push((line.to_string(), wsum));
    }
    (out, maxw, line_h)
}

/// Größe eines Textfelds in Bildpixeln
pub fn text_box_size(text: &str, size: f32, boxed: bool) -> [f32; 2] {
    let (lines, w, lh) = lines_layout(if text.is_empty() { " " } else { text }, size);
    let (px, py, _) = text_metrics(size, boxed);
    [w.max(size * 0.5) + px * 2.0, lh * lines.len().max(1) as f32 + py * 2.0]
}

fn rounded_rect_path(x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    let k = 0.5523 * r;
    pb.move_to(x0 + r, y0);
    pb.line_to(x1 - r, y0);
    pb.cubic_to(x1 - r + k, y0, x1, y0 + r - k, x1, y0 + r);
    pb.line_to(x1, y1 - r);
    pb.cubic_to(x1, y1 - r + k, x1 - r + k, y1, x1 - r, y1);
    pb.line_to(x0 + r, y1);
    pb.cubic_to(x0 + r - k, y1, x0, y1 - r + k, x0, y1 - r);
    pb.line_to(x0, y0 + r);
    pb.cubic_to(x0, y0 + r - k, x0 + r - k, y0, x0 + r, y0);
    pb.close();
    pb.finish()
}

fn paint_of(c: [u8; 4]) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c[0], c[1], c[2], c[3]);
    p.anti_alias = true;
    p
}

/// Textfeld als Bild (im Maßstab `scale`), transparent außerhalb des Felds.
pub fn text_image(text: &str, size: f32, color: [u8; 4], boxed: bool, scale: f32) -> RgbaImage {
    let px_size = size * scale;
    let [bw, bh] = text_box_size(text, size, boxed);
    let (w, h) = (((bw * scale).ceil() as u32).max(1), ((bh * scale).ceil() as u32).max(1));
    let Some(mut pm) = Pixmap::new(w, h) else { return RgbaImage::new(1, 1) };
    let (padx, pady, border) = text_metrics(size, boxed);
    let (padx, pady, border) = (padx * scale, pady * scale, border * scale);
    if boxed {
        let r = (size * 0.35 * scale).min(w as f32 / 2.0).min(h as f32 / 2.0);
        let inset = border / 2.0;
        if let Some(path) = rounded_rect_path(inset, inset, w as f32 - inset, h as f32 - inset, r) {
            pm.fill_path(&path, &paint_of([255, 255, 255, 255]), FillRule::Winding, Transform::identity(), None);
            let st = Stroke { width: border, ..Default::default() };
            pm.stroke_path(&path, &paint_of(color), &st, Transform::identity(), None);
        }
    }
    if let Some(f) = font() {
        let sf = f.as_scaled(PxScale::from(px_size));
        let (lines, _, lh) = lines_layout(text, px_size);
        let data = pm.data_mut();
        for (i, (line, _)) in lines.iter().enumerate() {
            let mut x = padx;
            let y = pady + i as f32 * lh + sf.ascent();
            let mut prev = None;
            for c in line.chars() {
                let gid = sf.glyph_id(c);
                if let Some(p) = prev {
                    x += sf.kern(p, gid);
                }
                let g = gid.with_scale_and_position(PxScale::from(px_size), ab_glyph::point(x, y));
                x += sf.h_advance(gid);
                prev = Some(gid);
                if let Some(og) = f.outline_glyph(g) {
                    let bb = og.px_bounds();
                    og.draw(|gx, gy, cov| {
                        let (xx, yy) = (bb.min.x as i32 + gx as i32, bb.min.y as i32 + gy as i32);
                        if xx < 0 || yy < 0 || xx >= w as i32 || yy >= h as i32 {
                            return;
                        }
                        let a = (cov.clamp(0.0, 1.0) * color[3] as f32 / 255.0) as f32;
                        let idx = ((yy as u32 * w + xx as u32) * 4) as usize;
                        // vormultipliziert überblenden
                        for (k, &cc) in color[..3].iter().enumerate() {
                            let src = cc as f32 * a;
                            data[idx + k] = (src + data[idx + k] as f32 * (1.0 - a)).round().min(255.0) as u8;
                        }
                        data[idx + 3] = (255.0 * a + data[idx + 3] as f32 * (1.0 - a)).round().min(255.0) as u8;
                    });
                }
            }
        }
    }
    pixmap_to_rgba(&pm)
}

fn pixmap_to_rgba(pm: &Pixmap) -> RgbaImage {
    let mut out = Vec::with_capacity(pm.data().len());
    for p in pm.pixels() {
        let c = p.demultiply();
        out.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    RgbaImage::from_raw(pm.width(), pm.height(), out).unwrap()
}

fn rgba_to_pixmap(img: &RgbaImage) -> Option<Pixmap> {
    let mut pm = Pixmap::new(img.width(), img.height())?;
    for (d, s) in pm.data_mut().chunks_exact_mut(4).zip(img.as_raw().chunks_exact(4)) {
        let a = s[3] as u16;
        d[0] = (s[0] as u16 * a / 255) as u8;
        d[1] = (s[1] as u16 * a / 255) as u8;
        d[2] = (s[2] as u16 * a / 255) as u8;
        d[3] = s[3];
    }
    Some(pm)
}

// ---------------------------------------------------------------------------
// Weichzeichnen

/// Box-Weichzeichner (3 Durchgänge ≈ Gauß) auf einem Bereich von RGBA-Pixeln.
pub fn blur_rgba(data: &mut [u8], stride_px: usize, x0: usize, y0: usize, w: usize, h: usize, radius: usize) {
    if w == 0 || h == 0 || radius == 0 {
        return;
    }
    let mut buf: Vec<[u32; 4]> = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let i = ((y0 + y) * stride_px + x0 + x) * 4;
            buf.push([data[i] as u32, data[i + 1] as u32, data[i + 2] as u32, data[i + 3] as u32]);
        }
    }
    let mut tmp = buf.clone();
    let r = radius as isize;
    for _ in 0..3 {
        // waagerecht
        for y in 0..h {
            let row = &buf[y * w..(y + 1) * w];
            let mut acc = [0u32; 4];
            let get = |x: isize| row[x.clamp(0, w as isize - 1) as usize];
            for x in -r..=r {
                let p = get(x);
                for k in 0..4 {
                    acc[k] += p[k];
                }
            }
            let n = (2 * r + 1) as u32;
            for x in 0..w as isize {
                for k in 0..4 {
                    tmp[y * w + x as usize][k] = acc[k] / n;
                }
                let (add, sub) = (get(x + r + 1), get(x - r));
                for k in 0..4 {
                    acc[k] = acc[k] + add[k] - sub[k];
                }
            }
        }
        // senkrecht
        for x in 0..w {
            let get = |y: isize| tmp[y.clamp(0, h as isize - 1) as usize * w + x];
            let mut acc = [0u32; 4];
            for y in -r..=r {
                let p = get(y);
                for k in 0..4 {
                    acc[k] += p[k];
                }
            }
            let n = (2 * r + 1) as u32;
            for y in 0..h as isize {
                for k in 0..4 {
                    buf[y as usize * w + x][k] = acc[k] / n;
                }
                let (add, sub) = (get(y + r + 1), get(y - r));
                for k in 0..4 {
                    acc[k] = acc[k] + add[k] - sub[k];
                }
            }
        }
    }
    for y in 0..h {
        for x in 0..w {
            let i = ((y0 + y) * stride_px + x0 + x) * 4;
            let p = buf[y * w + x];
            data[i..i + 4].copy_from_slice(&[p[0] as u8, p[1] as u8, p[2] as u8, p[3] as u8]);
        }
    }
}

/// Ganzzahliger Bereich innerhalb des Bilds
pub fn clamp_rect(r: R, w: u32, h: u32) -> Option<(usize, usize, usize, usize)> {
    let r = norm(r);
    let x0 = r[0].floor().clamp(0.0, w as f32) as usize;
    let y0 = r[1].floor().clamp(0.0, h as f32) as usize;
    let x1 = r[2].ceil().clamp(0.0, w as f32) as usize;
    let y1 = r[3].ceil().clamp(0.0, h as f32) as usize;
    (x1 > x0 && y1 > y0).then(|| (x0, y0, x1 - x0, y1 - y0))
}

/// Weichgezeichneter Ausschnitt (für die Editor-Vorschau)
pub fn blur_patch(base: &RgbaImage, r: R, strength: f32) -> Option<(RgbaImage, [f32; 2])> {
    let (x0, y0, w, h) = clamp_rect(r, base.width(), base.height())?;
    let mut patch = image::imageops::crop_imm(base, x0 as u32, y0 as u32, w as u32, h as u32).to_image();
    blur_rgba(&mut patch, w, 0, 0, w, h, strength.round().max(1.0) as usize);
    Some((patch, [x0 as f32, y0 as f32]))
}

// ---------------------------------------------------------------------------

/// Bild mit eingebrannten Anmerkungen. `base` ist bereits auf `scale` verkleinert
/// (für Vorschaubilder), sonst `scale` = 1.
pub fn flatten(base: &RgbaImage, items: &[Item], scale: f32) -> RgbaImage {
    if items.is_empty() {
        return base.clone();
    }
    let Some(mut pm) = rgba_to_pixmap(base) else { return base.clone() };
    let (w, h) = (pm.width(), pm.height());
    let tf = Transform::from_scale(scale, scale);
    // 1. Weichzeichnen direkt auf dem Bild
    for it in items.iter().filter(|i| i.is_blur()) {
        if let Kind::Blur { rect, strength } = &it.kind {
            let r = [rect[0] * scale, rect[1] * scale, rect[2] * scale, rect[3] * scale];
            if let Some((x0, y0, rw, rh)) = clamp_rect(r, w, h) {
                blur_rgba(pm.data_mut(), w as usize, x0, y0, rw, rh, (strength * scale).round().max(1.0) as usize);
            }
        }
    }
    // 2. alles andere in Zeichenreihenfolge
    for it in items.iter().filter(|i| !i.is_blur()) {
        let paint = paint_of(it.color);
        let stroke = Stroke { width: it.width.max(0.5), line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
        match &it.kind {
            Kind::Pen { points, marker } => {
                let mut pb = PathBuilder::new();
                if let Some(f) = points.first() {
                    pb.move_to(f[0], f[1]);
                    if points.len() == 1 {
                        pb.line_to(f[0] + 0.01, f[1]);
                    }
                    for p in &points[1..] {
                        pb.line_to(p[0], p[1]);
                    }
                }
                if let Some(path) = pb.finish() {
                    let mut paint = paint.clone();
                    if *marker {
                        paint.blend_mode = BlendMode::Multiply;
                    }
                    let mut st = stroke.clone();
                    if *marker {
                        st.line_cap = LineCap::Square;
                    }
                    pm.stroke_path(&path, &paint, &st, tf, None);
                }
            }
            Kind::Arrow { a, b } => {
                let (end, head) = arrow_geom(*a, *b, it.width);
                let mut pb = PathBuilder::new();
                pb.move_to(a[0], a[1]);
                pb.line_to(end[0], end[1]);
                if let Some(path) = pb.finish() {
                    let mut st = stroke.clone();
                    st.line_cap = LineCap::Round;
                    pm.stroke_path(&path, &paint, &st, tf, None);
                }
                let mut pb = PathBuilder::new();
                pb.move_to(head[0][0], head[0][1]);
                pb.line_to(head[1][0], head[1][1]);
                pb.line_to(head[2][0], head[2][1]);
                pb.close();
                if let Some(path) = pb.finish() {
                    pm.fill_path(&path, &paint, FillRule::Winding, tf, None);
                    let st = Stroke { width: (it.width * 0.5).max(1.0), line_join: LineJoin::Round, ..Default::default() };
                    pm.stroke_path(&path, &paint, &st, tf, None);
                }
            }
            Kind::Rect { rect, rounded } => {
                let r = norm(*rect);
                let rad = if *rounded { corner_radius(r, it.width) } else { 0.0 };
                let path = if rad > 0.5 {
                    rounded_rect_path(r[0], r[1], r[2], r[3], rad)
                } else {
                    tiny_skia::Rect::from_ltrb(r[0], r[1], r[2].max(r[0] + 0.1), r[3].max(r[1] + 0.1)).map(PathBuilder::from_rect)
                };
                if let Some(path) = path {
                    let mut st = stroke.clone();
                    st.line_join = if *rounded { LineJoin::Round } else { LineJoin::Miter };
                    pm.stroke_path(&path, &paint, &st, tf, None);
                }
            }
            Kind::Ellipse { rect } => {
                let r = norm(*rect);
                if let Some(path) = tiny_skia::Rect::from_ltrb(r[0], r[1], r[2].max(r[0] + 0.1), r[3].max(r[1] + 0.1)).and_then(PathBuilder::from_oval) {
                    pm.stroke_path(&path, &paint, &stroke, tf, None);
                }
            }
            Kind::Cover { rect } => {
                let r = norm(*rect);
                if let Some(rr) = tiny_skia::Rect::from_ltrb(r[0], r[1], r[2].max(r[0] + 0.1), r[3].max(r[1] + 0.1)) {
                    let mut p = paint.clone();
                    p.anti_alias = false;
                    pm.fill_rect(rr, &p, tf, None);
                }
            }
            Kind::Text { pos, text, size, boxed } => {
                if text.trim().is_empty() {
                    continue;
                }
                let img = text_image(text, *size, it.color, *boxed, scale);
                if let Some(tp) = rgba_to_pixmap(&img) {
                    pm.draw_pixmap(
                        (pos[0] * scale).round() as i32,
                        (pos[1] * scale).round() as i32,
                        tp.as_ref(),
                        &PixmapPaint::default(),
                        Transform::identity(),
                        None,
                    );
                }
            }
            Kind::Blur { .. } => {}
        }
    }
    pixmap_to_rgba(&pm)
}

#[cfg(test)]
mod tests {
    #[test]
    fn em_scale_plausible() {
        // Segoe UI Semibold: Zeilenhöhe ≈ 1,33 em -> Verhältnis ≈ 0,75
        let s = super::em_scale();
        assert!(s > 0.6 && s <= 1.0, "{s}");
    }
}
