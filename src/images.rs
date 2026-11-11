//! Eingefügte Bilder (aus der Zwischenablage). Die Pixel liegen als `img-<schlüssel>.png`
//! im Verlaufsordner, die Anmerkungen verweisen nur auf den Schlüssel. Im Speicher werden
//! sie geteilt, damit Vorschau, Export und Vorschaubilder nicht mehrfach laden.

use image::RgbaImage;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

fn store() -> &'static Mutex<HashMap<String, Arc<RgbaImage>>> {
    static S: OnceLock<Mutex<HashMap<String, Arc<RgbaImage>>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(HashMap::new()))
}

fn path(key: &str) -> PathBuf {
    crate::history::dir().join(format!("img-{key}.png"))
}

/// Neues Bild ablegen; gibt den Schlüssel zurück.
pub fn insert(img: RgbaImage) -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    let key = format!("{:x}{:x}", t, N.fetch_add(1, Ordering::Relaxed));
    let _ = std::fs::create_dir_all(crate::history::dir());
    let _ = crate::history::save_png_fast(&img, &path(&key));
    store().lock().unwrap().insert(key.clone(), Arc::new(img));
    key
}

/// Nur für Tests: Bild in den Speicher legen, ohne Datei
#[cfg(test)]
pub fn insert_mem(key: &str, img: RgbaImage) {
    store().lock().unwrap().insert(key.to_string(), Arc::new(img));
}

/// Bild zum Schlüssel (aus dem Speicher oder vom Datenträger).
pub fn get(key: &str) -> Option<Arc<RgbaImage>> {
    if let Some(i) = store().lock().unwrap().get(key) {
        return Some(i.clone());
    }
    let img = Arc::new(image::open(path(key)).ok()?.to_rgba8());
    store().lock().unwrap().insert(key.to_string(), img.clone());
    Some(img)
}

/// Bilder löschen, auf die kein Verlaufseintrag mehr verweist (und die nicht gerade
/// im Speicher in Gebrauch sind).
pub fn cleanup() {
    let dir = crate::history::dir();
    let Ok(rd) = std::fs::read_dir(&dir) else { return };
    let mut used: HashSet<String> = store().lock().unwrap().keys().cloned().collect();
    let mut files = Vec::new();
    for e in rd.filter_map(|e| e.ok()) {
        let name = e.file_name().to_string_lossy().to_string();
        if let Some(key) = name.strip_prefix("img-").and_then(|n| n.strip_suffix(".png")) {
            files.push(key.to_string());
        } else if let Some(id) = name.strip_suffix(".json") {
            for it in crate::history::load_items(id) {
                if let crate::items::Kind::Image { src, .. } = it.kind {
                    used.insert(src);
                }
            }
        }
    }
    for key in files {
        if !used.contains(&key) {
            let _ = std::fs::remove_file(path(&key));
        }
    }
}
