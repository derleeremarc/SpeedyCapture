//! Bildschirm abgreifen (macOS, Linux), bevor das Auswahl-Overlay erscheint.
//!
//! Koordinaten sind „Bildschirmeinheiten“: unter macOS Punkte (wie Fensterpositionen),
//! unter X11 und Wayland Pixel. `scale` rechnet sie in Bildpixel um.

use egui::{pos2, Pos2, Rect};
use image::RgbaImage;

pub struct Mon {
    /// Lage im gemeinsamen Koordinatensystem (oben links = 0,0 des Hauptbildschirms)
    pub rect: Rect,
    /// Bildpixel je Einheit (Retina: 2)
    pub scale: f32,
    pub img: RgbaImage,
}

pub struct Screens {
    pub mons: Vec<Mon>,
    /// Fenster, vorderstes zuerst (zum Einrasten). Unter Wayland leer.
    pub wins: Vec<Rect>,
    /// Mausposition beim Start (für die erste Hervorhebung)
    pub pointer: Option<Pos2>,
    /// Wayland: Fensterpositionen und Bildschirmlage sind unbekannt
    pub wayland: bool,
}

impl Screens {
    pub fn mon_at(&self, p: Pos2) -> Option<usize> {
        self.mons.iter().position(|m| m.rect.contains(p))
    }

    /// Bereich (Einheiten, innerhalb eines Bildschirms) als Bild in voller Auflösung
    pub fn crop(&self, mon: usize, r: Rect) -> RgbaImage {
        let m = &self.mons[mon];
        let r = r.intersect(m.rect);
        let x0 = ((r.min.x - m.rect.min.x) * m.scale).round().max(0.0) as u32;
        let y0 = ((r.min.y - m.rect.min.y) * m.scale).round().max(0.0) as u32;
        let x1 = (((r.max.x - m.rect.min.x) * m.scale).round() as u32).min(m.img.width());
        let y1 = (((r.max.y - m.rect.min.y) * m.scale).round() as u32).min(m.img.height());
        image::imageops::crop_imm(&m.img, x0, y0, x1.saturating_sub(x0).max(1), y1.saturating_sub(y0).max(1)).to_image()
    }
}

pub fn grab() -> Result<Screens, String> {
    #[cfg(target_os = "macos")]
    return super::mac::grab();
    #[cfg(target_os = "linux")]
    {
        if is_wayland() {
            return portal::grab();
        }
        return x11::grab();
    }
}

#[cfg(target_os = "linux")]
pub fn is_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var("XDG_SESSION_TYPE").is_ok_and(|v| v == "wayland")
}

#[allow(dead_code)]
fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), egui::vec2(w, h))
}

// ---------------------------------------------------------------------------
// X11

#[cfg(target_os = "linux")]
mod x11 {
    use super::*;
    use x11rb::connection::Connection;
    use x11rb::protocol::randr::ConnectionExt as _;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, ImageFormat, Window};

    pub fn grab() -> Result<Screens, String> {
        let (conn, screen_num) = x11rb::connect(None).map_err(|e| format!("X11: {e}"))?;
        let screen = &conn.setup().roots[screen_num];
        let root = screen.root;
        let (rw, rh) = (screen.width_in_pixels, screen.height_in_pixels);

        // Bildschirme (RandR), sonst der ganze X-Bildschirm
        let mut areas: Vec<(i16, i16, u16, u16)> = conn
            .randr_get_monitors(root, true)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| r.monitors.iter().map(|m| (m.x, m.y, m.width, m.height)).collect())
            .unwrap_or_default();
        if areas.is_empty() {
            areas.push((0, 0, rw, rh));
        }

        let mut mons = Vec::new();
        for (x, y, w, h) in areas {
            let reply = conn
                .get_image(ImageFormat::Z_PIXMAP, root, x, y, w, h, !0)
                .map_err(|e| e.to_string())?
                .reply()
                .map_err(|e| format!("X11 GetImage: {e}"))?;
            let (w32, h32) = (w as u32, h as u32);
            let data = reply.data;
            let bpp = if data.len() >= (w32 * h32 * 4) as usize { 4 } else { 3 };
            let stride = data.len() / h as usize;
            let mut img = RgbaImage::new(w32, h32);
            for (yy, row) in img.rows_mut().enumerate() {
                let src = &data[yy * stride..];
                for (xx, px) in row.enumerate() {
                    let s = &src[xx * bpp..xx * bpp + 3];
                    *px = image::Rgba([s[2], s[1], s[0], 255]);
                }
            }
            mons.push(Mon { rect: rect(x as f32, y as f32, w as f32, h as f32), scale: 1.0, img });
        }

        let wins = windows(&conn, root).unwrap_or_default();
        let pointer = conn.query_pointer(root).ok().and_then(|c| c.reply().ok()).map(|p| pos2(p.root_x as f32, p.root_y as f32));
        Ok(Screens { mons, wins, pointer, wayland: false })
    }

    fn atom(conn: &impl Connection, name: &str) -> Option<u32> {
        conn.intern_atom(false, name.as_bytes()).ok()?.reply().ok().map(|r| r.atom)
    }

    fn prop32(conn: &impl Connection, w: Window, name: u32, ty: impl Into<u32>) -> Vec<u32> {
        conn.get_property(false, w, name, ty.into(), 0, 1024)
            .ok()
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32().map(|v| v.collect()))
            .unwrap_or_default()
    }

    /// Sichtbare Programmfenster (inklusive Rahmen, ohne Schatten), vorderstes zuerst
    fn windows(conn: &impl Connection, root: Window) -> Option<Vec<Rect>> {
        let stacking = atom(conn, "_NET_CLIENT_LIST_STACKING")?;
        let state = atom(conn, "_NET_WM_STATE")?;
        let hidden = atom(conn, "_NET_WM_STATE_HIDDEN")?;
        let wtype = atom(conn, "_NET_WM_WINDOW_TYPE")?;
        let skip_types: Vec<u32> = ["_NET_WM_WINDOW_TYPE_DESKTOP", "_NET_WM_WINDOW_TYPE_DOCK"].iter().filter_map(|n| atom(conn, n)).collect();
        let frame = atom(conn, "_NET_FRAME_EXTENTS")?;
        let gtk_frame = atom(conn, "_GTK_FRAME_EXTENTS");
        let mut out = Vec::new();
        for w in prop32(conn, root, stacking, AtomEnum::WINDOW).into_iter().rev() {
            if prop32(conn, w, state, AtomEnum::ATOM).contains(&hidden) {
                continue;
            }
            if prop32(conn, w, wtype, AtomEnum::ATOM).iter().any(|t| skip_types.contains(t)) {
                continue;
            }
            let Some(g) = conn.get_geometry(w).ok().and_then(|c| c.reply().ok()) else { continue };
            let Some(t) = conn.translate_coordinates(w, root, 0, 0).ok().and_then(|c| c.reply().ok()) else { continue };
            let (mut x, mut y, mut wd, mut ht) = (t.dst_x as f32, t.dst_y as f32, g.width as f32, g.height as f32);
            // Rahmen des Fenstermanagers dazu, Schatten clientseitiger Dekoration (GTK) weg
            if let [l, r, tp, b] = prop32(conn, w, frame, AtomEnum::CARDINAL)[..] {
                x -= l as f32;
                y -= tp as f32;
                wd += (l + r) as f32;
                ht += (tp + b) as f32;
            }
            if let Some(gf) = gtk_frame {
                if let [l, r, tp, b] = prop32(conn, w, gf, AtomEnum::CARDINAL)[..] {
                    x += l as f32;
                    y += tp as f32;
                    wd -= (l + r) as f32;
                    ht -= (tp + b) as f32;
                }
            }
            if wd > 4.0 && ht > 4.0 {
                out.push(rect(x, y, wd, ht));
            }
        }
        Some(out)
    }
}

// ---------------------------------------------------------------------------
// Wayland: Bildschirmfoto-Schnittstelle des Desktops (xdg-desktop-portal)

#[cfg(target_os = "linux")]
pub mod portal {
    use super::*;

    fn request(interactive: bool) -> Result<Option<RgbaImage>, String> {
        let res = pollster::block_on(async {
            let req = ashpd::desktop::screenshot::Screenshot::request().interactive(interactive).modal(true).send().await?;
            req.response()
        });
        let shot = match res {
            Ok(s) => s,
            // abgebrochen (interaktiv) oder verweigert
            Err(ashpd::Error::Response(_)) => return Ok(None),
            Err(e) => {
                return Err(format!(
                    "{}\n\n{e}",
                    crate::i18n::t(
                        "Die Bildschirmfoto-Schnittstelle des Desktops (xdg-desktop-portal) antwortet nicht.",
                        "The desktop's screenshot service (xdg-desktop-portal) is not responding."
                    )
                ))
            }
        };
        let path = file_path(shot.uri().as_str()).ok_or("Bildschirmfoto: unbekannte Adresse")?;
        let img = image::open(&path).map_err(|e| format!("{}: {e}", path.display()))?.to_rgba8();
        // Die Schnittstelle legt eine Datei ab; sie gehört zu dieser Aufnahme
        let _ = std::fs::remove_file(&path);
        Ok(Some(img))
    }

    /// Ganzer Bildschirm ohne Rückfrage (das Overlay übernimmt die Auswahl)
    pub fn grab() -> Result<Screens, String> {
        let img = request(false)?.ok_or_else(|| {
            crate::i18n::t("Das Bildschirmfoto wurde nicht erlaubt.", "The screenshot was not allowed.").to_string()
        })?;
        let (w, h) = (img.width() as f32, img.height() as f32);
        Ok(Screens { mons: vec![Mon { rect: rect(0.0, 0.0, w, h), scale: 1.0, img }], wins: Vec::new(), pointer: None, wayland: true })
    }

    /// Auswahl mit dem Werkzeug des Desktops (mehrere Bildschirme unter Wayland)
    pub fn interactive() -> Result<Option<RgbaImage>, String> {
        request(true)
    }

    /// `file:///pfad%20mit%20leerzeichen` → Pfad
    fn file_path(uri: &str) -> Option<std::path::PathBuf> {
        let rest = uri.strip_prefix("file://")?;
        let bytes = rest.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%' && i + 2 < bytes.len() {
                if let Ok(v) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?, 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
            out.push(bytes[i]);
            i += 1;
        }
        use std::os::unix::ffi::OsStringExt;
        Some(std::path::PathBuf::from(std::ffi::OsString::from_vec(out)))
    }
}
