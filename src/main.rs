#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

//! SpeedyCapture – Bildschirmaufnahmen mit Editor.
//!
//! Aufbau:
//! - `hook`: globaler Tastatur-Hook (Druck / Umschalt+Druck) in eigenem Thread
//! - `tray`: Tray-Symbol und Aufnahmeabläufe im Hintergrund-Thread
//! - `overlay`, `scroll`, `stitch`, `capture`: Auswahl und Aufnahme (Win32/GDI)
//! - `app`: Editor (egui), meist versteckt; Schließen blendet ihn nur aus
//!
//! macOS und Linux (`desk`): Ein Hintergrundprozess hält Menüleisten-/Tray-Symbol,
//! Kürzel und Zwischenablage; Auswahl und Editor laufen als eigene Fenster-Prozesse.

mod app;
mod events;
mod export;
mod history;
mod i18n;
mod images;
mod items;
mod render;
mod settings;
#[cfg_attr(not(windows), allow(dead_code))]
mod stitch;

#[cfg(windows)]
mod capture;
#[cfg(windows)]
mod hook;
#[cfg(windows)]
mod overlay;
#[cfg(windows)]
mod scroll;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod video;
#[cfg(windows)]
mod winsys;

#[cfg(not(windows))]
mod desk;
#[cfg(not(windows))]
use desk::{hook, sys as winsys, tray, video};

use std::sync::Arc;

#[cfg(not(windows))]
fn main() -> eframe::Result {
    desk::main()
}

#[cfg(windows)]
fn main() -> eframe::Result {
    use tray::Cmd;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|x| x == a);
    let cmd = if has("--capture") {
        Cmd::Capture
    } else if has("--scroll") {
        Cmd::Scroll
    } else if has("--video") {
        Cmd::Video
    } else if has("--settings") {
        Cmd::Settings
    } else {
        Cmd::Editor
    };
    let background = has("--background");
    let files: Vec<std::path::PathBuf> = args.iter().filter(|a| !a.starts_with("--")).map(std::path::PathBuf::from).collect();

    unsafe {
        use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    // Nur eine Instanz: sonst der laufenden den Befehl schicken
    let _mutex = unsafe {
        use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
        let m = windows::Win32::System::Threading::CreateMutexW(None, false, windows::core::w!("SpeedyCapture.SingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if background {
                return Ok(());
            }
            for _ in 0..20 {
                if tray::forward_to_running(cmd) {
                    return Ok(());
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            return Ok(());
        }
        m
    };

    let mut s = settings::get();
    i18n::set(s.lang.unwrap_or_else(i18n::system));
    let first_run = !s.welcomed;
    // Druck-Taste gehört SpeedyCapture, sonst öffnet Windows das Snipping Tool, sobald
    // der Hook die Taste einmal nicht sieht (Programm beendet, Admin-Fenster im Vordergrund)
    let uses_print = [s.hotkey_capture, s.hotkey_scroll, s.hotkey_video].iter().any(|h| h.vk == settings::VK_SNAPSHOT);
    if s.take_print_key && uses_print && winsys::snipping_uses_print_key() {
        winsys::set_snipping_print_key(false);
    }
    if first_run {
        s.welcomed = true;
        // Strich- und Textgrößen sind Bildpixel: auf hochauflösenden Bildschirmen größer
        let dpi = unsafe { windows::Win32::UI::HiDpi::GetDpiForSystem() } as f32 / 96.0;
        if dpi > 1.1 {
            s.width = (s.width * dpi).round();
            s.hl_width = (s.hl_width * dpi).round();
            s.text_size = (s.text_size * dpi).round();
        }
        settings::set(s.clone());
    }
    winsys::refresh_autostart_path();

    hook::set_hotkeys(s.hotkey_capture, s.hotkey_scroll, s.hotkey_video);
    hook::start();
    tray::start(first_run);

    let start_hidden = background || matches!(cmd, Cmd::Capture | Cmd::Scroll | Cmd::Video);
    match cmd {
        Cmd::Capture | Cmd::Scroll | Cmd::Video => {
            // kurz warten, bis der Tray-Thread läuft
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(300));
                tray::post(cmd);
            });
        }
        Cmd::Settings => events::push(events::Event::OpenSettings),
        _ => {}
    }

    let res = run_editor(start_hidden, files);
    tray::shutdown();
    // Hintergrund-Threads (Hook, Tray) mitbeenden
    std::process::exit(if res.is_ok() { 0 } else { 1 });
}

/// Editor-Fenster starten (unter Windows meist versteckt im Hintergrund).
fn run_editor(start_hidden: bool, files: Vec<std::path::PathBuf>) -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("SpeedyCapture")
        .with_app_id(if cfg!(target_os = "linux") { "ch.sabineundmarc.speedycapture" } else { "SpeedyCapture" })
        .with_inner_size([1180.0, 760.0])
        .with_min_inner_size([720.0, 460.0])
        .with_drag_and_drop(true);
    if let Ok(img) = image::load_from_memory(include_bytes!("../assets/speedycapture-256.png")) {
        let rgba = img.to_rgba8();
        let (width, height) = rgba.dimensions();
        viewport = viewport.with_icon(Arc::new(egui::IconData { rgba: rgba.into_raw(), width, height }));
    }
    let options = eframe::NativeOptions { viewport, persist_window: true, centered: true, run_and_return: false, ..Default::default() };
    eframe::run_native("SpeedyCapture", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, start_hidden, files)))))
}
