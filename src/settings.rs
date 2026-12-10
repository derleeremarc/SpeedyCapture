//! Einstellungen – liegen als JSON in %APPDATA%\SpeedyCapture\settings.json (macOS:
//! ~/Library/Application Support/SpeedyCapture, Linux: ~/.config/speedycapture), weil
//! sie schon vor dem Editor (im Hintergrund) gebraucht werden.

use crate::i18n::{t, Lang};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

pub const VK_SNAPSHOT: u32 = 0x2C;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hotkey {
    pub vk: u32,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub win: bool,
}

impl Hotkey {
    pub const fn plain(vk: u32) -> Self {
        Hotkey { vk, ctrl: false, shift: false, alt: false, win: false }
    }

    pub fn label(&self) -> String {
        // macOS: Symbole in Apples Reihenfolge ⌃⌥⇧⌘ ohne Pluszeichen
        if cfg!(target_os = "macos") {
            let mut s = String::new();
            for (on, sym) in [(self.ctrl, "⌃"), (self.alt, "⌥"), (self.shift, "⇧"), (self.win, "⌘")] {
                if on {
                    s.push_str(sym);
                }
            }
            return s + &key_name(self.vk);
        }
        let mut parts: Vec<String> = Vec::new();
        if self.ctrl {
            parts.push(t("Strg", "Ctrl").into());
        }
        if self.alt {
            parts.push("Alt".into());
        }
        if self.shift {
            parts.push(t("Umschalt", "Shift").into());
        }
        if self.win {
            parts.push(if cfg!(windows) { "Win" } else { t("Super", "Super") }.into());
        }
        parts.push(key_name(self.vk));
        parts.join("+")
    }
}

/// Lesbarer Tastenname („Druck“, „F12“, „S“ …).
pub fn key_name(vk: u32) -> String {
    match vk {
        VK_SNAPSHOT => return t("Druck", "Print Screen").into(),
        0x30..=0x39 | 0x41..=0x5A => return char::from_u32(vk).unwrap().to_string(),
        0x70..=0x87 => return format!("F{}", vk - 0x6F),
        0x13 => return t("Pause", "Pause").into(),
        0x91 => return t("Rollen", "Scroll Lock").into(),
        0x2D => return t("Einfg", "Insert").into(),
        #[cfg(not(windows))]
        0x2E => return t("Entf", "Delete").into(),
        #[cfg(not(windows))]
        0x20 => return t("Leertaste", "Space").into(),
        #[cfg(not(windows))]
        0x24 => return "Pos1".into(),
        #[cfg(not(windows))]
        0x23 => return t("Ende", "End").into(),
        _ => {}
    }
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyNameTextW, MapVirtualKeyW, MAPVK_VK_TO_VSC};
        let sc = MapVirtualKeyW(vk, MAPVK_VK_TO_VSC);
        let mut lp = (sc as i32) << 16;
        // erweiterte Tasten (Pfeile, Navigationsblock)
        if matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x5B | 0x5C | 0x6F | 0x90) {
            lp |= 1 << 24;
        }
        let mut buf = [0u16; 64];
        let n = GetKeyNameTextW(lp, &mut buf);
        if n > 0 {
            return String::from_utf16_lossy(&buf[..n as usize]);
        }
    }
    format!("#{vk}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Format {
    #[default]
    Png,
    Jpg,
}

impl Format {
    pub fn ext(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpg => "jpg",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub lang: Option<Lang>,
    pub hotkey_capture: Hotkey,
    pub hotkey_scroll: Hotkey,
    pub hotkey_video: Hotkey,
    /// Countdown vor der Videoaufnahme (Sekunden)
    pub video_countdown: u32,
    /// Ordner für Videos (None: Videos\SpeedyCapture)
    pub video_dir: Option<PathBuf>,
    pub copy_after_capture: bool,
    pub open_editor_after_capture: bool,
    pub autosave: bool,
    pub autosave_dir: Option<PathBuf>,
    pub autosave_format: Format,
    pub history_max: usize,
    pub window_snap: bool,
    /// Wurde der Willkommenshinweis im Tray schon gezeigt?
    pub welcomed: bool,
    /// Druck-Taste dem Windows-Snipping-Tool entziehen (bei jedem Start sichergestellt)
    pub take_print_key: bool,
    // Editor
    pub color: usize,
    pub hl_color: usize,
    pub width: f32,
    pub hl_width: f32,
    pub text_size: f32,
    pub text_boxed: bool,
    pub rounded: bool,
    pub cover_color: usize,
    pub blur: f32,
    pub hide_recent: bool,
    pub last_dir: Option<PathBuf>,
}

/// Standardkürzel: Druck / Umschalt+Druck / Alt+Druck; macOS (ohne Druck-Taste): ⇧⌘2 / ⌥⇧⌘2 / ⌃⇧⌘2
fn default_hotkeys() -> [Hotkey; 3] {
    if cfg!(target_os = "macos") {
        let base = Hotkey { vk: 0x32, ctrl: false, shift: true, alt: false, win: true };
        [base, Hotkey { alt: true, ..base }, Hotkey { ctrl: true, ..base }]
    } else {
        [Hotkey::plain(VK_SNAPSHOT), Hotkey { shift: true, ..Hotkey::plain(VK_SNAPSHOT) }, Hotkey { alt: true, ..Hotkey::plain(VK_SNAPSHOT) }]
    }
}

impl Default for Settings {
    fn default() -> Self {
        let [hotkey_capture, hotkey_scroll, hotkey_video] = default_hotkeys();
        Settings {
            lang: None,
            hotkey_capture,
            hotkey_scroll,
            hotkey_video,
            video_countdown: 3,
            video_dir: None,
            copy_after_capture: true,
            open_editor_after_capture: true,
            autosave: false,
            autosave_dir: None,
            autosave_format: Format::Png,
            history_max: 60,
            window_snap: true,
            welcomed: false,
            take_print_key: true,
            color: 0,
            hl_color: 0,
            width: 6.0,
            hl_width: 24.0,
            text_size: 28.0,
            text_boxed: true,
            rounded: false,
            cover_color: 0,
            blur: 10.0,
            hide_recent: false,
            last_dir: None,
        }
    }
}

pub fn config_dir() -> PathBuf {
    #[cfg(windows)]
    return std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("SpeedyCapture");
    #[cfg(not(windows))]
    return crate::winsys::config_dir();
}

fn load() -> Settings {
    std::fs::read(path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn path() -> PathBuf {
    config_dir().join("settings.json")
}

fn global() -> &'static Mutex<Settings> {
    static S: OnceLock<Mutex<Settings>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(load()))
}

pub fn get() -> Settings {
    global().lock().unwrap().clone()
}

/// Ändern und sofort speichern.
pub fn set(s: Settings) {
    let mut g = global().lock().unwrap();
    if *g == s {
        return;
    }
    *g = s;
    let _ = std::fs::create_dir_all(config_dir());
    if let Ok(json) = serde_json::to_vec_pretty(&*g) {
        let tmp = path().with_extension("tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, path());
        }
    }
}

/// Neu von der Platte lesen (macOS/Linux: ein anderer Prozess hat sie geändert)
#[cfg(not(windows))]
pub fn reload() {
    *global().lock().unwrap() = load();
}
