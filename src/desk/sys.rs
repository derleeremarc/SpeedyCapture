//! Systemfunktionen für macOS und Linux (unter Windows: `winsys.rs`).
//! Wird im Code als `winsys` angesprochen, damit Editor und Verlauf unverändert bleiben.

use std::path::{Path, PathBuf};
use std::process::Command;

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

/// Programmdatei für Neustarts: beim AppImage die AppImage-Datei selbst, sonst das laufende Programm.
pub fn exe() -> PathBuf {
    #[cfg(target_os = "linux")]
    if let Some(a) = std::env::var_os("APPIMAGE") {
        return PathBuf::from(a);
    }
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from("speedycapture"))
}

// ---------------------------------------------------------------------------
// Ordner

/// Einstellungen: ~/Library/Application Support/SpeedyCapture bzw. ~/.config/speedycapture
pub fn config_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    return home().join("Library/Application Support/SpeedyCapture");
    #[cfg(not(target_os = "macos"))]
    return std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".config")).join("speedycapture");
}

/// Daten (Verlauf): ~/Library/Application Support/SpeedyCapture bzw. ~/.local/share/speedycapture
pub fn data_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    return home().join("Library/Application Support/SpeedyCapture");
    #[cfg(not(target_os = "macos"))]
    return std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".local/share")).join("speedycapture");
}

/// Sockets und Sperren (nur für diesen Benutzer)
pub fn runtime_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    let dir = std::env::temp_dir().join("ch.sabineundmarc.speedycapture");
    #[cfg(not(target_os = "macos"))]
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(|| home().join(".cache")).join("speedycapture");
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    dir
}

#[cfg(target_os = "linux")]
fn xdg_user_dir(kind: &str) -> Option<PathBuf> {
    let o = Command::new("xdg-user-dir").arg(kind).output().ok()?;
    let p = String::from_utf8_lossy(&o.stdout).trim().to_string();
    (!p.is_empty() && Path::new(&p) != home()).then(|| PathBuf::from(p))
}

pub fn pictures_dir() -> PathBuf {
    #[cfg(target_os = "linux")]
    if let Some(p) = xdg_user_dir("PICTURES") {
        return p;
    }
    home().join("Pictures")
}

pub fn videos_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    return home().join("Movies");
    #[cfg(target_os = "linux")]
    return xdg_user_dir("VIDEOS").unwrap_or_else(|| home().join("Videos"));
}

// ---------------------------------------------------------------------------
// Öffnen

pub fn shell_open(target: &str) {
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg(target).spawn();
    #[cfg(target_os = "linux")]
    let _ = Command::new("xdg-open").arg(target).spawn();
}

/// Datei im Dateimanager zeigen (macOS: markiert; Linux: Ordner öffnen, wenn möglich markiert)
pub fn show_in_folder(p: &Path) {
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg("-R").arg(p).spawn();
    #[cfg(target_os = "linux")]
    {
        // Dateimanager mit Markierung (Nautilus, Dolphin, Nemo …) über D-Bus; sonst Ordner öffnen
        let uri = format!("file://{}", p.display());
        let ok = Command::new("dbus-send")
            .args([
                "--session",
                "--dest=org.freedesktop.FileManager1",
                "--type=method_call",
                "/org/freedesktop/FileManager1",
                "org.freedesktop.FileManager1.ShowItems",
            ])
            .arg(format!("array:string:{uri}"))
            .arg("string:")
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            if let Some(dir) = p.parent() {
                shell_open(&dir.display().to_string());
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Autostart (macOS: LaunchAgent, Linux: ~/.config/autostart)

#[cfg(target_os = "macos")]
fn autostart_file() -> PathBuf {
    home().join("Library/LaunchAgents/ch.sabineundmarc.speedycapture.plist")
}
#[cfg(target_os = "linux")]
fn autostart_file() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".config")).join("autostart/ch.sabineundmarc.speedycapture.desktop")
}

pub fn autostart_enabled() -> bool {
    autostart_file().exists()
}

#[cfg(target_os = "macos")]
fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn set_autostart(on: bool) -> bool {
    let f = autostart_file();
    if !on {
        return std::fs::remove_file(&f).is_ok() || !f.exists();
    }
    if let Some(dir) = f.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let exe = exe().display().to_string();
    #[cfg(target_os = "macos")]
    let text = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n\t<key>Label</key>\n\t<string>ch.sabineundmarc.speedycapture</string>\n\t<key>ProgramArguments</key>\n\t<array>\n\t\t<string>{}</string>\n\t\t<string>--background</string>\n\t</array>\n\t<key>RunAtLoad</key>\n\t<true/>\n\t<key>ProcessType</key>\n\t<string>Interactive</string>\n</dict>\n</plist>\n",
        xml_escape(&exe)
    );
    #[cfg(target_os = "linux")]
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=SpeedyCapture\nExec=\"{}\" --background\nIcon=ch.sabineundmarc.speedycapture\nX-GNOME-Autostart-enabled=true\nNoDisplay=true\n",
        exe.replace('\\', "\\\\").replace('"', "\\\"")
    );
    std::fs::write(&f, text).is_ok()
}

/// Nach einem Update (anderer Pfad, z. B. neues AppImage) den Autostart nachführen
pub fn refresh_autostart_path() {
    if autostart_enabled() {
        let cur = std::fs::read_to_string(autostart_file()).unwrap_or_default();
        if !cur.contains(&exe().display().to_string()) {
            set_autostart(true);
        }
    }
}

// ---------------------------------------------------------------------------
// Druck-Taste (nur GNOME: dem eingebauten Bildschirmfoto-Werkzeug entziehen)

pub fn snipping_uses_print_key() -> bool {
    #[cfg(target_os = "linux")]
    return super::gnome::system_uses_print_key();
    #[cfg(not(target_os = "linux"))]
    return false;
}

pub fn set_snipping_print_key(on: bool) -> bool {
    #[cfg(target_os = "linux")]
    return super::gnome::set_system_print_key(on);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = on;
        false
    }
}

// ---------------------------------------------------------------------------

/// Lokale Zeit: (Jahr, Monat, Tag, Stunde, Minute, Sekunde, Millisekunde)
pub fn local_time() -> (u16, u16, u16, u16, u16, u16, u16) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let secs = now.as_secs() as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe {
        libc::localtime_r(&secs, &mut tm);
    }
    (
        (tm.tm_year + 1900) as u16,
        (tm.tm_mon + 1) as u16,
        tm.tm_mday as u16,
        tm.tm_hour as u16,
        tm.tm_min as u16,
        tm.tm_sec as u16,
        now.subsec_millis() as u16,
    )
}

/// Bildschirmskalierung (für die Standardgrössen der Werkzeuge): 2 bei Retina
pub fn system_scale() -> f32 {
    #[cfg(target_os = "macos")]
    return super::mac::main_screen_scale();
    #[cfg(target_os = "linux")]
    return std::env::var("GDK_SCALE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0).max(1.0);
}

/// Unter Windows nötig, hier ohne Bedeutung
pub fn drop_raw_keyboard() {}
