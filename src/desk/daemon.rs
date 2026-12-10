//! Hintergrundprozess (macOS, Linux): Menüleisten-/Tray-Symbol, globale Kürzel, Zwischenablage.
//!
//! Kürzel: macOS und Linux/X11 über `global-hotkey`; unter GNOME (X11 und Wayland) als
//! GNOME-Tastenkürzel, das `speedycapture --capture` startet (`gnome.rs`).

use super::{show_editor, spawn};
use crate::i18n::t;
use crate::settings::{self, Hotkey};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager};
use std::collections::HashMap;
use std::sync::mpsc;
use std::time::Duration;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

struct Daemon {
    manager: Option<GlobalHotKeyManager>,
    /// angemeldete Kürzel: ID → Befehl
    keys: HashMap<u32, &'static str>,
    regs: Vec<global_hotkey::hotkey::HotKey>,
    tray: Option<TrayIcon>,
    item_capture: MenuItem,
    item_autostart: CheckMenuItem,
    paused: bool,
}

const M_CAPTURE: &str = "capture";
const M_EDITOR: &str = "show";
const M_FOLDER: &str = "folder";
const M_AUTOSTART: &str = "autostart";
const M_SETTINGS: &str = "settings";
const M_QUIT: &str = "quit";

fn tray_icon_image() -> Option<tray_icon::Icon> {
    let img = image::load_from_memory(include_bytes!("../../assets/speedycapture-64.png")).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    tray_icon::Icon::from_rgba(img.into_raw(), w, h).ok()
}

fn autostart_label() -> &'static str {
    if cfg!(target_os = "macos") {
        t("Beim Anmelden öffnen", "Open at login")
    } else {
        t("Beim Anmelden starten", "Start at login")
    }
}

impl Daemon {
    fn new() -> Daemon {
        let s = settings::get();
        let item_capture = MenuItem::with_id(M_CAPTURE, capture_label(&s), true, None);
        let item_autostart = CheckMenuItem::with_id(M_AUTOSTART, autostart_label(), true, super::sys::autostart_enabled(), None);
        Daemon { manager: None, keys: HashMap::new(), regs: Vec::new(), tray: None, item_capture, item_autostart, paused: false }
    }

    fn build_tray(&mut self) {
        let menu = Menu::new();
        let _ = menu.append(&self.item_capture);
        let _ = menu.append(&MenuItem::with_id(M_EDITOR, t("Editor öffnen", "Open editor"), true, None));
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&MenuItem::with_id(M_FOLDER, t("Verlaufsordner öffnen", "Open history folder"), true, None));
        let _ = menu.append(&self.item_autostart);
        let _ = menu.append(&MenuItem::with_id(M_SETTINGS, t("Einstellungen …", "Settings …"), true, None));
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&MenuItem::with_id(M_QUIT, t("SpeedyCapture beenden", "Quit SpeedyCapture"), true, None));
        let mut b = TrayIconBuilder::new().with_menu(Box::new(menu)).with_tooltip("SpeedyCapture").with_id("speedycapture");
        if let Some(icon) = tray_icon_image() {
            b = b.with_icon(icon);
        }
        #[cfg(target_os = "macos")]
        {
            b = b.with_menu_on_left_click(true);
        }
        match b.build() {
            Ok(t) => self.tray = Some(t),
            Err(e) => log::warn!("Tray: {e}"),
        }
    }

    /// Kürzel (neu) anmelden
    fn register(&mut self) {
        let s = settings::get();
        if let Some(m) = &self.manager {
            for hk in self.regs.drain(..) {
                let _ = m.unregister(hk);
            }
        }
        self.keys.clear();
        #[cfg(target_os = "linux")]
        if super::gnome::is_gnome() {
            // GNOME: Kürzel gehören dem Desktop, er startet „--capture“
            super::gnome::install(&s, self.paused);
            self.item_capture.set_text(capture_label(&s));
            return;
        }
        if self.paused {
            return;
        }
        if self.manager.is_none() {
            self.manager = GlobalHotKeyManager::new().map_err(|e| eprintln!("Kürzel: {e}")).ok();
        }
        let Some(m) = &self.manager else { return };
        for (h, cmd) in registered(&s) {
            if let Some(hk) = super::hook::global(h) {
                if let Err(e) = m.register(hk) {
                    eprintln!("Kürzel {} nicht verfügbar: {e}", h.label());
                    if cmd == "capture" && h == s.hotkey_capture {
                        busy_hint(h.label());
                    }
                } else {
                    self.keys.insert(hk.id(), cmd);
                    self.regs.push(hk);
                }
            }
        }
        self.item_capture.set_text(capture_label(&s));
    }

    fn handle(&mut self, msg: &str) -> bool {
        let (cmd, arg) = msg.split_once(' ').unwrap_or((msg, ""));
        match cmd {
            "capture" => {
                spawn(&["--capture"]);
            }
            "scroll" | "video" => {
                spawn(&[&format!("--{cmd}")]);
            }
            "show" | "editor" => show_editor("show"),
            "settings" => show_editor("settings"),
            M_FOLDER => {
                let dir = crate::history::dir();
                let _ = std::fs::create_dir_all(&dir);
                super::sys::shell_open(&dir.display().to_string());
            }
            M_AUTOSTART => {
                let on = !super::sys::autostart_enabled();
                super::sys::set_autostart(on);
                self.item_autostart.set_checked(super::sys::autostart_enabled());
            }
            "reload" => {
                // der Editor hat die Einstellungen vor dieser Nachricht gespeichert
                settings::reload();
                self.register();
                self.item_autostart.set_checked(super::sys::autostart_enabled());
            }
            "pause" => {
                self.paused = true;
                self.register();
            }
            "resume" => {
                self.paused = false;
                self.register();
            }
            #[cfg(target_os = "linux")]
            "copy" => copy_file(arg.to_string()),
            M_QUIT => {
                super::send(super::EDITOR, "quit");
                return false;
            }
            _ => {}
        }
        let _ = arg;
        true
    }
}

/// Kürzel und ihr Befehl. Scrolling und Video folgen später; macOS zusätzlich F13
/// (Druck-Taste einer PC-Tastatur).
fn registered(s: &settings::Settings) -> Vec<(Hotkey, &'static str)> {
    let mut v = vec![(s.hotkey_capture, "capture")];
    if cfg!(target_os = "macos") {
        let f13 = Hotkey::plain(0x7C);
        if s.hotkey_capture != f13 {
            v.push((f13, "capture"));
        }
    }
    v
}

/// Kürzel gehört schon einem anderen Programm: einmal pro Taste darauf hinweisen
fn busy_hint(key: String) {
    static SHOWN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    {
        let mut shown = SHOWN.lock().unwrap();
        if shown.contains(&key) {
            return;
        }
        shown.push(key.clone());
    }
    std::thread::spawn(move || {
        rfd::MessageDialog::new()
            .set_title("SpeedyCapture")
            .set_level(rfd::MessageLevel::Warning)
            .set_description(match crate::i18n::get() {
                crate::i18n::Lang::De => format!(
                    "Das Kürzel „{key}“ wird schon von einem anderen Programm verwendet.\n\nBitte in den SpeedyCapture-Einstellungen ein anderes Kürzel wählen oder die Taste im anderen Programm freigeben."
                ),
                _ => format!("The shortcut “{key}” is already used by another program.\n\nPlease choose another shortcut in the SpeedyCapture settings, or free the key in the other program."),
            })
            .show();
    });
}

fn capture_label(s: &settings::Settings) -> String {
    format!("{}  ({})", t("Screenshot", "Screenshot"), s.hotkey_capture.label())
}

/// Linux: Bild in die Zwischenablage legen und bereithalten, bis ein anderes Programm sie übernimmt
/// (unter X11/Wayland gehört der Inhalt dem Prozess, der ihn hineingelegt hat).
#[cfg(target_os = "linux")]
fn copy_file(path: String) {
    std::thread::spawn(move || {
        let Ok(img) = image::open(&path) else { return };
        let _ = std::fs::remove_file(&path);
        let img = img.to_rgba8();
        crate::export::copy_image_blocking(&img);
    });
}

/// Hintergrundprozess ausführen (kehrt erst beim Beenden zurück).
pub fn run(listener: std::os::unix::net::UnixListener, first_run: bool) {
    let (tx, rx) = mpsc::channel::<String>();
    super::serve(listener, move |m| {
        let _ = tx.send(m);
    });

    #[cfg(target_os = "macos")]
    let mtm = super::mac::daemon_setup();

    let mut d = Daemon::new();
    d.build_tray();
    d.register();
    super::sys::refresh_autostart_path();
    if first_run {
        let mut s = settings::get();
        s.welcomed = true;
        let sc = super::sys::system_scale();
        if sc > 1.1 {
            // Strich- und Textgrössen sind Bildpixel: auf hochauflösenden Bildschirmen grösser
            s.width = (s.width * sc).round();
            s.hl_width = (s.hl_width * sc).round();
            s.text_size = (s.text_size * sc).round();
        }
        settings::set(s);
    }

    loop {
        #[cfg(target_os = "macos")]
        super::mac::pump_events(mtm, 0.05);
        let mut msgs: Vec<String> = Vec::new();
        #[cfg(target_os = "macos")]
        msgs.extend(rx.try_iter());
        #[cfg(not(target_os = "macos"))]
        if let Ok(m) = rx.recv_timeout(Duration::from_millis(50)) {
            msgs.push(m);
            msgs.extend(rx.try_iter());
        }
        while let Ok(ev) = GlobalHotKeyEvent::receiver().try_recv() {
            if ev.state == global_hotkey::HotKeyState::Pressed {
                if let Some(cmd) = d.keys.get(&ev.id) {
                    msgs.push(cmd.to_string());
                }
            }
        }
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            msgs.push(ev.id.0.clone());
        }
        while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
            // Linux: Linksklick aufs Symbol öffnet den Editor (Rechtsklick: Menü)
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                if cfg!(target_os = "linux") {
                    msgs.push("show".into());
                }
            }
        }
        #[cfg(target_os = "macos")]
        for m in super::mac::take_reopen() {
            msgs.push(m);
        }
        for m in msgs {
            if !d.handle(&m) {
                super::release(super::DAEMON);
                drop(d.tray.take());
                std::process::exit(0);
            }
        }
    }
}
