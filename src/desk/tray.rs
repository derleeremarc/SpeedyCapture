//! Editor-Prozess unter macOS/Linux und die Befehle, die der Editor auslöst.
//! (Das Menüleisten-/Tray-Symbol selbst gehört dem Hintergrundprozess, `daemon.rs`.)

use crate::events::{push, Event};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    Capture,
    Scroll,
    Video,
}

/// Befehl aus dem Editor: Auswahl als eigenen Prozess starten (der Editor ist schon minimiert).
pub fn post(cmd: Cmd) {
    let arg = match cmd {
        Cmd::Capture => "--capture",
        Cmd::Scroll => "--scroll",
        Cmd::Video => "--video",
    };
    if !super::spawn(&[arg, "--from-editor"]) {
        push(Event::CaptureFinished);
    }
}

pub fn shutdown() {
    super::release(super::EDITOR);
}

/// Nachricht von aussen (Hintergrundprozess, Auswahl) in ein Editor-Ereignis übersetzen.
fn on_message(msg: String) {
    let (cmd, arg) = msg.split_once(' ').unwrap_or((msg.as_str(), ""));
    match cmd {
        "show" => push(Event::ShowEditor),
        "settings" => push(Event::OpenSettings),
        "open" | "added" => {
            if let Some(img) = crate::history::load(arg) {
                push(Event::Captured { id: arg.to_string(), image: Arc::new(img), open: cmd == "open" });
            }
        }
        "restore" => push(Event::CaptureFinished),
        "status" => push(Event::Status(arg.to_string())),
        "message" => push(Event::Message(arg.replace("\\n", "\n"))),
        "quit" => push(Event::Quit),
        _ => {}
    }
}

/// Editor-Prozess: läuft schon einer, bekommt er den Auftrag und dieser Prozess endet.
pub fn run_editor_process(files: Vec<PathBuf>, open: Option<String>, settings: bool) -> eframe::Result {
    let msg = match (&open, settings) {
        (Some(id), _) => format!("open {id}"),
        (None, true) => "settings".into(),
        _ => "show".into(),
    };
    let Some(listener) = super::claim(super::EDITOR) else {
        if files.is_empty() {
            super::send(super::EDITOR, &msg);
            return Ok(());
        }
        // Dateien öffnet ein laufender Editor nicht über den Socket: eigenes Fenster
        return crate::run_editor(false, files);
    };
    super::serve(listener, on_message);
    if open.is_some() {
        on_message(msg);
    } else if settings {
        push(Event::OpenSettings);
    }
    #[cfg(target_os = "macos")]
    super::mac::editor_process_setup();
    let res = crate::run_editor(false, files);
    shutdown();
    res
}
