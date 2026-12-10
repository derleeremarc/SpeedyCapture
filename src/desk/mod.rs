//! macOS und Linux.
//!
//! Anders als unter Windows (ein Prozess mit verstecktem Editor-Fenster) gibt es hier drei Rollen,
//! alle im selben Programm:
//! - **Hintergrundprozess** (`daemon.rs`): Menüleisten-/Tray-Symbol, globale Kürzel, unter Linux
//!   die Zwischenablage (sie gehört dem Prozess, der sie füllt). Kein Fenster.
//! - **Auswahl** (`overlay.rs`, Aufruf mit `--capture`): Bildschirm abgreifen, Bereich wählen, Ergebnis
//!   weitergeben, beenden. Unter GNOME startet die Druck-Taste genau diesen Aufruf.
//! - **Editor** (`--editor`): das normale Editor-Fenster; Schliessen beendet den Prozess.
//!
//! Die Prozesse sprechen über Unix-Sockets im Laufzeitordner miteinander (eine Textzeile je Verbindung).

pub mod daemon;
pub mod grab;
pub mod hook;
pub mod overlay;
pub mod sys;
pub mod tray;
pub mod video;

#[cfg(target_os = "linux")]
pub mod gnome;
#[cfg(target_os = "macos")]
pub mod mac;

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;

pub const DAEMON: &str = "daemon";
pub const EDITOR: &str = "editor";
pub const OVERLAY: &str = "overlay";

fn sock(name: &str) -> PathBuf {
    sys::runtime_dir().join(format!("{name}.sock"))
}

/// Nachricht an einen laufenden Prozess; `false`, wenn keiner läuft.
pub fn send(name: &str, msg: &str) -> bool {
    match UnixStream::connect(sock(name)) {
        Ok(mut s) => {
            let _ = s.set_write_timeout(Some(std::time::Duration::from_secs(2)));
            s.write_all(format!("{msg}\n").as_bytes()).is_ok()
        }
        Err(_) => false,
    }
}

pub fn send_daemon(msg: &str) -> bool {
    send(DAEMON, msg)
}

/// Rolle übernehmen: Socket anlegen. `None`, wenn schon ein Prozess dieser Rolle läuft.
pub fn claim(name: &str) -> Option<UnixListener> {
    let p = sock(name);
    if UnixStream::connect(&p).is_ok() {
        return None;
    }
    let _ = std::fs::remove_file(&p);
    UnixListener::bind(&p).ok()
}

/// Nachrichten in einem eigenen Thread entgegennehmen.
pub fn serve(listener: UnixListener, on_msg: impl Fn(String) + Send + 'static) {
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut line = String::new();
            if BufReader::new(stream).read_line(&mut line).is_ok() {
                let line = line.trim().to_string();
                if !line.is_empty() {
                    on_msg(line);
                }
            }
        }
    });
}

/// Rolle beim Beenden freigeben
pub fn release(name: &str) {
    let _ = std::fs::remove_file(sock(name));
}

/// Neuen Prozess dieses Programms starten (Auswahl, Editor, Hintergrund).
pub fn spawn(args: &[&str]) -> bool {
    match std::process::Command::new(sys::exe()).args(args).spawn() {
        Ok(mut child) => {
            // auf das Ende warten, sonst bleibt der Prozess als Zombie stehen
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            true
        }
        Err(_) => false,
    }
}

/// Editor zeigen: laufendem Editor Bescheid geben oder einen starten.
pub fn show_editor(msg: &str) {
    if !send(EDITOR, msg) {
        let mut args = vec!["--editor"];
        let rest: Vec<&str> = msg.splitn(2, ' ').collect();
        match rest.as_slice() {
            ["open", id] => args.extend(["--open", id]),
            ["settings"] => args.push("--settings"),
            _ => {}
        }
        spawn(&args);
    }
}

/// Einstieg für macOS/Linux.
pub fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|x| x == a);
    let value = |a: &str| args.iter().position(|x| x == a).and_then(|i| args.get(i + 1)).cloned();

    let s = crate::settings::get();
    crate::i18n::set(s.lang.unwrap_or_else(crate::i18n::system));

    // Auswahl (Druck-Taste / Menü)
    let mode = if has("--capture") {
        Some(overlay::Mode::Normal)
    } else if has("--scroll") {
        Some(overlay::Mode::Scroll)
    } else if has("--video") {
        Some(overlay::Mode::Video)
    } else {
        None
    };
    if let Some(mode) = mode {
        // Ohne Hintergrundprozess (z. B. erster Start über die Druck-Taste) ihn mitstarten
        if !has("--no-daemon") && !send_daemon("ping") {
            spawn(&["--background"]);
        }
        return overlay::run(mode, has("--from-editor"));
    }

    // Editor
    if has("--editor") {
        // Dateien: alles ausser Schaltern und dem Wert von --open
        let files: Vec<PathBuf> = args
            .iter()
            .enumerate()
            .filter(|(i, a)| !a.starts_with("--") && (*i == 0 || args[i - 1] != "--open"))
            .map(|(_, a)| PathBuf::from(a))
            .collect();
        let open = value("--open");
        let settings = has("--settings");
        return tray::run_editor_process(files, open, settings);
    }

    // Start ohne Befehl (Menü, Doppelklick, Autostart mit --background):
    // Hintergrundprozess werden, falls noch keiner läuft, und den Editor zeigen.
    let files: Vec<String> = args.iter().filter(|a| !a.starts_with("--")).cloned().collect();
    let background = has("--background");
    let editor_msg = if has("--settings") { "settings".to_string() } else { "show".to_string() };
    match claim(DAEMON) {
        None => {
            // läuft schon
            if !files.is_empty() {
                let mut a = vec!["--editor"];
                a.extend(files.iter().map(String::as_str));
                spawn(&a);
            } else if !background {
                show_editor(&editor_msg);
            }
            Ok(())
        }
        Some(listener) => {
            if !files.is_empty() {
                let mut a = vec!["--editor"];
                a.extend(files.iter().map(String::as_str));
                spawn(&a);
            } else if !background {
                show_editor(&editor_msg);
            }
            daemon::run(listener, !s.welcomed);
            Ok(())
        }
    }
}
