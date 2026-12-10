//! Nachrichten vom Hintergrund (Tray, Tastenkürzel, Aufnahme) an den Editor.
//!
//! Der Hintergrund-Thread legt Ereignisse in eine Warteschlange und weckt egui auf;
//! eframe ruft `App::logic` auch bei unsichtbarem Fenster auf, holt sie dort ab
//! und blendet bei Bedarf den Editor ein.

use crate::settings::Hotkey;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock};

pub enum Event {
    /// Neue Aufnahme (ID im Verlauf, Bild). `open`: Editor zeigen.
    Captured { id: String, image: Arc<image::RgbaImage>, open: bool },
    /// Aufnahmevorgang beendet (auch bei Abbruch)
    CaptureFinished,
    /// Editor-Fenster zeigen
    ShowEditor,
    /// Editor mit Einstellungen zeigen
    OpenSettings,
    /// Video gespeichert (Pfad)
    #[cfg_attr(not(windows), allow(dead_code))]
    VideoSaved(std::path::PathBuf),
    /// Hinweis in der Statusleiste
    Status(String),
    /// Fehlermeldung als Dialog
    Message(String),
    /// Neues Tastenkürzel aufgenommen (`None`: abgebrochen)
    HotkeyRecorded(Option<Hotkey>),
    /// Programm beenden
    Quit,
}

fn queue() -> &'static Mutex<VecDeque<Event>> {
    static Q: OnceLock<Mutex<VecDeque<Event>>> = OnceLock::new();
    Q.get_or_init(|| Mutex::new(VecDeque::new()))
}

static CTX: OnceLock<egui::Context> = OnceLock::new();

pub fn set_context(ctx: &egui::Context) {
    let _ = CTX.set(ctx.clone());
}

pub fn push(ev: Event) {
    queue().lock().unwrap().push_back(ev);
    if let Some(c) = CTX.get() {
        c.request_repaint();
    }
}

pub fn poll() -> Vec<Event> {
    queue().lock().unwrap().drain(..).collect()
}
