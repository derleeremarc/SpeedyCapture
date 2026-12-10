//! Bilder speichern und in die Zwischenablage legen.

use crate::i18n::t;
use image::RgbaImage;
use std::path::{Path, PathBuf};

/// Speichern; das Format ergibt sich aus der Endung (png, jpg, bmp, webp).
pub fn save_image(img: &RgbaImage, path: &Path) -> Result<(), String> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let res = match ext.as_str() {
        "jpg" | "jpeg" => {
            let rgb = image::DynamicImage::ImageRgba8(img.clone()).to_rgb8();
            let f = std::fs::File::create(path).map_err(|e| e.to_string())?;
            let mut w = std::io::BufWriter::new(f);
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut w, 92).encode_image(&rgb).map_err(|e| e.to_string())
        }
        "bmp" => image::DynamicImage::ImageRgba8(img.clone()).to_rgb8().save(path).map_err(|e| e.to_string()),
        _ => img.save(path).map_err(|e| e.to_string()),
    };
    res.map_err(|e| format!("{}\n{}\n\n{e}", t("Das Bild konnte nicht gespeichert werden:", "The image could not be saved:"), path.display()))
}

/// In die Zwischenablage. Linux: über den Hintergrundprozess, damit der Inhalt auch nach dem
/// Schliessen dieses Fensters erhalten bleibt (unter X11/Wayland gehört er dem Prozess, der ihn hineinlegt).
pub fn copy_image(img: &RgbaImage) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let p = crate::winsys::runtime_dir().join(format!("copy-{}.png", std::process::id()));
        if crate::history::save_png_fast(img, &p).is_ok() && crate::desk::send_daemon(&format!("copy {}", p.display())) {
            return Ok(());
        }
        let _ = std::fs::remove_file(&p);
    }
    copy_now(img)
}

fn copy_now(img: &RgbaImage) -> Result<(), String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    cb.set_image(arboard::ImageData {
        width: img.width() as usize,
        height: img.height() as usize,
        bytes: std::borrow::Cow::Borrowed(img.as_raw()),
    })
    .map_err(|e| format!("{}\n{e}", t("Kopieren in die Zwischenablage fehlgeschlagen.", "Copying to the clipboard failed.")))
}

/// „Speichern unter“-Dialog
pub fn save_dialog(stem: &str, dir: Option<&Path>) -> Option<PathBuf> {
    let mut dlg = rfd::FileDialog::new()
        .set_title(t("Screenshot speichern", "Save screenshot"))
        .set_file_name(format!("{stem}.png"))
        .add_filter("PNG", &["png"])
        .add_filter("JPEG", &["jpg", "jpeg"])
        .add_filter("BMP", &["bmp"])
        .add_filter("WebP", &["webp"]);
    let mut start = dir.map(Path::to_path_buf).filter(|d| d.is_dir()).unwrap_or_else(crate::winsys::pictures_dir);
    if !start.is_dir() {
        if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
            start = PathBuf::from(home);
        }
    }
    // Linux ohne Desktop-Portal: rfd ruft zenity ohne Startordner auf, zenity beginnt im Arbeitsverzeichnis
    #[cfg(target_os = "linux")]
    if start.is_dir() {
        let _ = std::env::set_current_dir(&start);
    }
    dlg = dlg.set_directory(start);
    let mut p = dlg.save_file()?;
    if p.extension().is_none() {
        p.set_extension("png");
    }
    Some(p)
}

/// Freier Dateiname im Ordner (hängt „ (2)“ usw. an).
pub fn unique_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let mut p = dir.join(format!("{stem}.{ext}"));
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{stem} ({n}).{ext}"));
        n += 1;
    }
    p
}

/// Linux: in die Zwischenablage legen und warten, bis ein anderes Programm sie übernimmt.
#[cfg(target_os = "linux")]
pub fn copy_image_blocking(img: &RgbaImage) {
    use arboard::SetExtLinux;
    if let Ok(mut cb) = arboard::Clipboard::new() {
        let _ = cb.set().wait().image(arboard::ImageData {
            width: img.width() as usize,
            height: img.height() as usize,
            bytes: std::borrow::Cow::Borrowed(img.as_raw()),
        });
    }
}
