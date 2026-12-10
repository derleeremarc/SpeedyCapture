//! Verlauf der letzten Screenshots in %LOCALAPPDATA%\SpeedyCapture\Verlauf.
//!
//! Je Aufnahme: `<id>.png` (Original), `<id>.json` (Anmerkungen),
//! `<id>.thumb.png` (Vorschaubild mit Anmerkungen).

use crate::items::Item;
use image::RgbaImage;
use std::path::PathBuf;

pub const THUMB_H: u32 = 180;
pub const THUMB_W: u32 = 320;

pub fn dir() -> PathBuf {
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("SpeedyCapture");
    #[cfg(not(windows))]
    let base = crate::winsys::data_dir();
    base.join("Verlauf")
}

pub fn png_path(id: &str) -> PathBuf {
    dir().join(format!("{id}.png"))
}
fn json_path(id: &str) -> PathBuf {
    dir().join(format!("{id}.json"))
}
pub fn thumb_path(id: &str) -> PathBuf {
    dir().join(format!("{id}.thumb.png"))
}

/// Neue, eindeutige ID aus der lokalen Uhrzeit: `20261108-143012-123`
pub fn new_id() -> String {
    let (y, mo, d, h, mi, s, ms) = crate::winsys::local_time();
    let base = format!("{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}-{ms:03}");
    let mut id = base.clone();
    let mut n = 1;
    while png_path(&id).exists() {
        id = format!("{base}{n}");
        n += 1;
    }
    id
}

/// „08.11.2026 14:30“ aus der ID
pub fn label(id: &str) -> String {
    let b = id.as_bytes();
    if b.len() < 13 || !id.is_char_boundary(13) {
        return id.to_string();
    }
    let (date, time) = (&id[..8], &id[9..13]);
    match crate::i18n::get() {
        crate::i18n::Lang::De => format!("{}.{}.{} {}:{}", &date[6..8], &date[4..6], &date[..4], &time[..2], &time[2..]),
        crate::i18n::Lang::En => format!("{}-{}-{} {}:{}", &date[..4], &date[4..6], &date[6..8], &time[..2], &time[2..]),
    }
}

/// Vorgeschlagener Dateiname: „Screenshot 2026-11-08 143012“
pub fn file_stem(id: &str) -> String {
    if id.len() >= 15 && id.is_char_boundary(15) {
        format!("Screenshot {}-{}-{} {}", &id[..4], &id[4..6], &id[6..8], &id[9..15])
    } else {
        "Screenshot".to_string()
    }
}

/// Alle IDs, neueste zuerst.
pub fn list() -> Vec<String> {
    let mut ids: Vec<String> = std::fs::read_dir(dir())
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    let id = name.strip_suffix(".png")?;
                    // Vorschaubilder und eingefügte Bilder sind keine eigenen Einträge
                    (!id.ends_with(".thumb") && !id.starts_with("img-")).then(|| id.to_string())
                })
                .collect()
        })
        .unwrap_or_default();
    ids.sort_unstable_by(|a, b| b.cmp(a));
    ids
}

pub fn thumbnail(img: &RgbaImage) -> RgbaImage {
    let (w, h) = img.dimensions();
    let s = (THUMB_W as f32 / w as f32).min(THUMB_H as f32 / h as f32).min(1.0);
    // sehr hohe Bilder (Scrolling): oberen Teil zeigen statt eines Strichs
    if (h as f32) > (w as f32) * 2.5 {
        let crop_h = (w as f32 * THUMB_H as f32 / THUMB_W as f32 * 1.6) as u32;
        let top = image::imageops::crop_imm(img, 0, 0, w, crop_h.min(h)).to_image();
        return thumbnail(&top);
    }
    let (tw, th) = (((w as f32 * s).round() as u32).max(1), ((h as f32 * s).round() as u32).max(1));
    image::imageops::resize(img, tw, th, image::imageops::FilterType::Triangle)
}

/// Speichert ein neues Original samt Vorschaubild und räumt alte Einträge auf.
pub fn store(id: &str, img: &RgbaImage, max: usize) -> Result<(), String> {
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    save_png_fast(img, &png_path(id))?;
    let _ = thumbnail(img).save(thumb_path(id));
    prune(max);
    Ok(())
}

/// PNG mit schneller Kompression (Aufnahmen sollen ohne Wartezeit gesichert sein).
pub fn save_png_fast(img: &RgbaImage, path: &std::path::Path) -> Result<(), String> {
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    use image::ImageEncoder;
    let f = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let w = std::io::BufWriter::new(f);
    PngEncoder::new_with_quality(w, CompressionType::Fast, FilterType::Adaptive)
        .write_image(img.as_raw(), img.width(), img.height(), image::ExtendedColorType::Rgba8)
        .map_err(|e| e.to_string())
}

pub fn prune(max: usize) {
    let ids = list();
    for id in ids.iter().skip(max.max(1)) {
        delete(id);
    }
}

pub fn delete(id: &str) {
    let _ = std::fs::remove_file(png_path(id));
    let _ = std::fs::remove_file(json_path(id));
    let _ = std::fs::remove_file(thumb_path(id));
}

pub fn load(id: &str) -> Option<RgbaImage> {
    image::open(png_path(id)).ok().map(|i| i.to_rgba8())
}

pub fn load_thumb(id: &str) -> Option<RgbaImage> {
    image::open(thumb_path(id)).ok().map(|i| i.to_rgba8())
}

pub fn load_items(id: &str) -> Vec<Item> {
    std::fs::read(json_path(id)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save_items(id: &str, items: &[Item]) {
    if items.is_empty() {
        let _ = std::fs::remove_file(json_path(id));
    } else if let Ok(j) = serde_json::to_vec(items) {
        let _ = std::fs::write(json_path(id), j);
    }
}

pub fn save_thumb(id: &str, thumb: &RgbaImage) {
    let _ = thumb.save(thumb_path(id));
}
