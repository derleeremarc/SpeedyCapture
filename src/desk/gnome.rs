//! GNOME (Ubuntu, Fedora …): Tastenkürzel über die GNOME-Einstellungen.
//!
//! Unter Wayland dürfen Programme keine Tasten systemweit abfangen, und auch unter X11 hält
//! GNOME die Druck-Taste selbst fest. Deshalb trägt SpeedyCapture ein eigenes GNOME-Tastenkürzel
//! ein („speedycapture --capture“) und nimmt dem eingebauten Bildschirmfoto-Werkzeug dieselbe
//! Taste weg. Die ursprüngliche Belegung wird gemerkt und beim Zurückgeben wiederhergestellt.

use crate::settings::Settings;
use std::process::Command;

const MEDIA: &str = "org.gnome.settings-daemon.plugins.media-keys";
const CUSTOM: &str = "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding";
const PATH: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/speedycapture-capture/";
const SHELL: &str = "org.gnome.shell.keybindings";
/// GNOMEs eigene Bildschirmfoto-Kürzel
const SHELL_KEYS: [&str; 4] = ["show-screenshot-ui", "screenshot", "screenshot-window", "show-screen-recording-ui"];

pub fn is_gnome() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.split(':').any(|p| p.eq_ignore_ascii_case("GNOME")))
}

fn get(schema: &str, key: &str) -> Option<String> {
    let o = Command::new("gsettings").args(["get", schema, key]).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

fn set(schema: &str, key: &str, value: &str) -> bool {
    Command::new("gsettings").args(["set", schema, key, value]).status().is_ok_and(|s| s.success())
}

/// GVariant-Stringliste `['a', 'b']` bzw. `@as []` lesen
fn parse_list(v: &str) -> Vec<String> {
    let v = v.trim().trim_start_matches("@as").trim();
    let inner = v.trim_start_matches('[').trim_end_matches(']');
    inner.split(',').map(|s| s.trim().trim_matches('\'').trim_matches('"').to_string()).filter(|s| !s.is_empty()).collect()
}

fn format_list(items: &[String]) -> String {
    if items.is_empty() {
        return "@as []".into();
    }
    format!("[{}]", items.iter().map(|s| format!("'{}'", s.replace('\'', "\\'"))).collect::<Vec<_>>().join(", "))
}

fn saved_file() -> std::path::PathBuf {
    super::sys::config_dir().join("gnome-tasten.json")
}

/// Ursprüngliche GNOME-Belegung merken (nur beim ersten Wegnehmen)
fn remember(key: &str, value: &[String]) {
    let mut map: std::collections::BTreeMap<String, Vec<String>> = std::fs::read(saved_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    map.entry(key.to_string()).or_insert_with(|| value.to_vec());
    let _ = std::fs::create_dir_all(super::sys::config_dir());
    let _ = std::fs::write(saved_file(), serde_json::to_vec_pretty(&map).unwrap_or_default());
}

/// Eigenes Kürzel eintragen und GNOME dieselbe Taste wegnehmen; `paused`/`take_print_key` aus: austragen.
pub fn install(s: &Settings, paused: bool) {
    let accel = super::hook::gnome_accel(s.hotkey_capture);
    let mut list = get(MEDIA, "custom-keybindings").map(|v| parse_list(&v)).unwrap_or_default();
    let has = list.iter().any(|p| p == PATH);
    let wants = accel.is_some() && !paused && (s.take_print_key || s.hotkey_capture.vk != crate::settings::VK_SNAPSHOT);
    let schema = format!("{CUSTOM}:{PATH}");
    if !wants {
        if has {
            list.retain(|p| p != PATH);
            set(MEDIA, "custom-keybindings", &format_list(&list));
        }
        return;
    }
    let accel = accel.unwrap();
    let exe = super::sys::exe().display().to_string();
    let command = if exe.contains(' ') { format!("'{exe}' --capture") } else { format!("{exe} --capture") };
    set(&schema, "name", "'SpeedyCapture'");
    set(&schema, "command", &format!("\"{}\"", command.replace('"', "\\\"")));
    set(&schema, "binding", &format!("'{accel}'"));
    if !has {
        list.push(PATH.into());
        set(MEDIA, "custom-keybindings", &format_list(&list));
    }
    // GNOMEs eigene Kürzel mit derselben Taste freigeben
    for key in SHELL_KEYS {
        let Some(v) = get(SHELL, key) else { continue };
        let cur = parse_list(&v);
        if cur.iter().any(|a| a.eq_ignore_ascii_case(&accel)) {
            remember(key, &cur);
            let rest: Vec<String> = cur.into_iter().filter(|a| !a.eq_ignore_ascii_case(&accel)).collect();
            set(SHELL, key, &format_list(&rest));
        }
    }
}

/// Öffnet die Druck-Taste noch GNOMEs Bildschirmfoto-Werkzeug?
pub fn system_uses_print_key() -> bool {
    if !is_gnome() {
        return false;
    }
    get(SHELL, "show-screenshot-ui").is_some_and(|v| parse_list(&v).iter().any(|a| a == "Print"))
}

/// Druck-Taste an GNOME zurückgeben (`on`) bzw. wegnehmen. Das eigene Kürzel trägt der
/// Hintergrundprozess danach passend ein bzw. aus.
pub fn set_system_print_key(on: bool) -> bool {
    if !is_gnome() {
        return false;
    }
    if on {
        let map: std::collections::BTreeMap<String, Vec<String>> = std::fs::read(saved_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        for key in SHELL_KEYS {
            if let Some(orig) = map.get(key) {
                set(SHELL, key, &format_list(orig));
            }
        }
        if map.is_empty() {
            set(SHELL, "show-screenshot-ui", "['Print']");
        }
        let _ = std::fs::remove_file(saved_file());
        // eigenes Kürzel sofort austragen, sonst kämpfen beide um die Taste
        let mut list = get(MEDIA, "custom-keybindings").map(|v| parse_list(&v)).unwrap_or_default();
        list.retain(|p| p != PATH);
        set(MEDIA, "custom-keybindings", &format_list(&list));
        true
    } else {
        let mut s = crate::settings::get();
        s.take_print_key = true;
        install(&s, false);
        true
    }
}
