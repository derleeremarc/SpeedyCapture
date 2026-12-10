//! Tastenkürzel unter macOS und Linux.
//!
//! Die Kürzel selbst meldet der Hintergrundprozess beim System an (`daemon.rs`). Der Editor
//! ändert sie nur in den Einstellungen und sagt dem Hintergrundprozess Bescheid.
//! Tastencodes bleiben die Windows-Codes (VK_…), damit die Einstellungsdatei gleich aussieht.

use crate::settings::Hotkey;
use std::sync::Mutex;

/// Wohin Tastendrücke gehen (wie unter Windows)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// Normalbetrieb
    Hotkeys,
    /// Nächste Taste als neues Kürzel aufnehmen (der Editor liest sie selbst)
    Record,
}

static HOTKEYS: Mutex<Option<[Hotkey; 3]>> = Mutex::new(None);

/// Beim Aufnehmen eines neuen Kürzels die globalen Kürzel kurz abmelden,
/// sonst löst das bisherige Kürzel eine Aufnahme aus.
pub fn set_route(r: Route) {
    super::send_daemon(if r == Route::Record { "pause" } else { "resume" });
}

#[allow(dead_code)]
pub fn hotkeys() -> Option<[Hotkey; 3]> {
    *HOTKEYS.lock().unwrap()
}

/// Kürzel geändert: Hintergrundprozess liest die Einstellungen neu ein
/// (verzögert, weil der Editor sie direkt danach speichert).
pub fn set_hotkeys(capture: Hotkey, scroll: Hotkey, video: Hotkey) {
    // Einstellungen sind schon gespeichert: Hintergrundprozess liest sie neu und meldet die Kürzel an
    let old = HOTKEYS.lock().unwrap().replace([capture, scroll, video]);
    if old != Some([capture, scroll, video]) {
        super::send_daemon("reload");
    }
}

// ---------------------------------------------------------------------------
// Tastencodes

/// egui-Taste → Windows-Tastencode (für das Aufnehmen neuer Kürzel)
pub fn vk_from_egui(k: egui::Key) -> Option<u32> {
    use egui::Key::*;
    let name = k.name();
    // Buchstaben und Ziffern
    if name.len() == 1 {
        let c = name.chars().next()?.to_ascii_uppercase();
        if c.is_ascii_uppercase() || c.is_ascii_digit() {
            return Some(c as u32);
        }
    }
    Some(match k {
        F1 => 0x70,
        F2 => 0x71,
        F3 => 0x72,
        F4 => 0x73,
        F5 => 0x74,
        F6 => 0x75,
        F7 => 0x76,
        F8 => 0x77,
        F9 => 0x78,
        F10 => 0x79,
        F11 => 0x7A,
        F12 => 0x7B,
        F13 => 0x7C,
        F14 => 0x7D,
        F15 => 0x7E,
        F16 => 0x7F,
        F17 => 0x80,
        F18 => 0x81,
        F19 => 0x82,
        F20 => 0x83,
        Insert => 0x2D,
        Delete => 0x2E,
        Home => 0x24,
        End => 0x23,
        PageUp => 0x21,
        PageDown => 0x22,
        Space => 0x20,
        _ => return None,
    })
}

/// Windows-Tastencode → Taste für `global-hotkey`
pub fn code_of(vk: u32) -> Option<global_hotkey::hotkey::Code> {
    use global_hotkey::hotkey::Code::*;
    Some(match vk {
        0x30 => Digit0,
        0x31 => Digit1,
        0x32 => Digit2,
        0x33 => Digit3,
        0x34 => Digit4,
        0x35 => Digit5,
        0x36 => Digit6,
        0x37 => Digit7,
        0x38 => Digit8,
        0x39 => Digit9,
        0x41 => KeyA,
        0x42 => KeyB,
        0x43 => KeyC,
        0x44 => KeyD,
        0x45 => KeyE,
        0x46 => KeyF,
        0x47 => KeyG,
        0x48 => KeyH,
        0x49 => KeyI,
        0x4A => KeyJ,
        0x4B => KeyK,
        0x4C => KeyL,
        0x4D => KeyM,
        0x4E => KeyN,
        0x4F => KeyO,
        0x50 => KeyP,
        0x51 => KeyQ,
        0x52 => KeyR,
        0x53 => KeyS,
        0x54 => KeyT,
        0x55 => KeyU,
        0x56 => KeyV,
        0x57 => KeyW,
        0x58 => KeyX,
        0x59 => KeyY,
        0x5A => KeyZ,
        0x70 => F1,
        0x71 => F2,
        0x72 => F3,
        0x73 => F4,
        0x74 => F5,
        0x75 => F6,
        0x76 => F7,
        0x77 => F8,
        0x78 => F9,
        0x79 => F10,
        0x7A => F11,
        0x7B => F12,
        0x7C => F13,
        0x7D => F14,
        0x7E => F15,
        0x7F => F16,
        0x80 => F17,
        0x81 => F18,
        0x82 => F19,
        0x83 => F20,
        0x2C => PrintScreen,
        0x13 => Pause,
        0x91 => ScrollLock,
        0x2D => Insert,
        0x2E => Delete,
        0x24 => Home,
        0x23 => End,
        0x21 => PageUp,
        0x22 => PageDown,
        0x20 => Space,
        _ => return None,
    })
}

/// Kürzel für `global-hotkey`
pub fn global(h: Hotkey) -> Option<global_hotkey::hotkey::HotKey> {
    use global_hotkey::hotkey::{HotKey, Modifiers};
    let mut m = Modifiers::empty();
    if h.ctrl {
        m |= Modifiers::CONTROL;
    }
    if h.shift {
        m |= Modifiers::SHIFT;
    }
    if h.alt {
        m |= Modifiers::ALT;
    }
    if h.win {
        m |= Modifiers::META;
    }
    Some(HotKey::new(Some(m).filter(|m| !m.is_empty()), code_of(h.vk)?))
}

/// Kürzel in GNOME-Schreibweise (`<Shift>Print`)
#[cfg(target_os = "linux")]
pub fn gnome_accel(h: Hotkey) -> Option<String> {
    let key = match h.vk {
        0x2C => "Print".to_string(),
        0x13 => "Pause".into(),
        0x91 => "Scroll_Lock".into(),
        0x2D => "Insert".into(),
        0x2E => "Delete".into(),
        0x24 => "Home".into(),
        0x23 => "End".into(),
        0x21 => "Page_Up".into(),
        0x22 => "Page_Down".into(),
        0x20 => "space".into(),
        0x30..=0x39 => char::from_u32(h.vk)?.to_string(),
        0x41..=0x5A => char::from_u32(h.vk)?.to_ascii_lowercase().to_string(),
        0x70..=0x87 => format!("F{}", h.vk - 0x6F),
        _ => return None,
    };
    let mut s = String::new();
    for (on, m) in [(h.ctrl, "<Control>"), (h.alt, "<Alt>"), (h.shift, "<Shift>"), (h.win, "<Super>")] {
        if on {
            s.push_str(m);
        }
    }
    Some(s + &key)
}

/// Neues Kürzel aus der egui-Eingabe (Editor, Einstellungen); Esc bricht ab.
pub fn recorded(ctx: &egui::Context) -> Option<Option<Hotkey>> {
    let r = recorded_key(ctx);
    if r.is_some() {
        // Aufnahme beendet: Kürzel wieder aktivieren
        set_route(Route::Hotkeys);
    }
    r
}

fn recorded_key(ctx: &egui::Context) -> Option<Option<Hotkey>> {
    ctx.input(|i| {
        for e in &i.events {
            if let egui::Event::Key { key, pressed: true, modifiers, .. } = e {
                if *key == egui::Key::Escape {
                    return Some(None);
                }
                if let Some(vk) = vk_from_egui(*key) {
                    // ⌘ (macOS) als „win“; die Super-Taste meldet egui unter Linux nicht
                    let h = Hotkey { vk, ctrl: modifiers.ctrl, shift: modifiers.shift, alt: modifiers.alt, win: modifiers.mac_cmd };
                    // Buchstaben, Ziffern und Leertaste nur mit Zusatztaste – sonst wäre die Taste zum Schreiben weg
                    let bare = !(h.ctrl || h.alt || h.win);
                    if bare && matches!(vk, 0x20 | 0x30..=0x39 | 0x41..=0x5A) {
                        continue;
                    }
                    return Some(Some(h));
                }
            }
        }
        None
    })
}
