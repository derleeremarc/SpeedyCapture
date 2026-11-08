//! Windows-Integration: Autostart, Druck-Taste, Ordner, Vordergrund, Uhrzeit.

use std::path::{Path, PathBuf};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "SpeedyCapture";
const KEYBOARD_KEY: &str = "Control Panel\\Keyboard";
const SNIP_VALUE: &str = "PrintScreenKeyForSnippingEnabled";

fn reg_string(root: HKEY, key: &str, value: &str) -> Option<String> {
    let (k, v) = (HSTRING::from(key), HSTRING::from(value));
    let mut buf = vec![0u16; 1024];
    let mut len = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(root, &k, &v, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut len)) };
    if r != ERROR_SUCCESS {
        return None;
    }
    let n = (len as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..n]))
}

fn reg_dword(root: HKEY, key: &str, value: &str) -> Option<u32> {
    let (k, v) = (HSTRING::from(key), HSTRING::from(value));
    let mut d = 0u32;
    let mut len = 4u32;
    let r = unsafe { RegGetValueW(root, &k, &v, RRF_RT_REG_DWORD, None, Some(&mut d as *mut u32 as *mut _), Some(&mut len)) };
    (r == ERROR_SUCCESS).then_some(d)
}

fn open_key(key: &str) -> Option<HKEY> {
    let mut h = HKEY::default();
    let r = unsafe {
        RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(key), None, None, REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut h, None)
    };
    (r == ERROR_SUCCESS).then_some(h)
}

fn exe() -> String {
    std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default()
}

/// Startet SpeedyCapture mit Windows (für diesen Benutzer)?
pub fn autostart_enabled() -> bool {
    reg_string(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE).is_some()
}

pub fn set_autostart(on: bool) -> bool {
    let Some(h) = open_key(RUN_KEY) else { return false };
    let ok = unsafe {
        if on {
            let cmd = format!("\"{}\" --background", exe());
            let w: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
            let bytes = std::slice::from_raw_parts(w.as_ptr() as *const u8, w.len() * 2);
            RegSetValueExW(h, &HSTRING::from(RUN_VALUE), None, REG_SZ, Some(bytes)) == ERROR_SUCCESS
        } else {
            let r = RegDeleteValueW(h, &HSTRING::from(RUN_VALUE));
            r == ERROR_SUCCESS || autostart_enabled() == false
        }
    };
    unsafe {
        let _ = RegCloseKey(h);
    }
    ok
}

/// Zeigt ein vorhandener Autostart-Eintrag auf eine nicht mehr vorhandene Datei
/// (Programm verschoben), wird er auf diese exe aktualisiert.
pub fn refresh_autostart_path() {
    // Nicht einfach auf diese exe umbiegen: Ein Testlauf aus dem Build-Ordner würde
    // sonst den Autostart der installierten Version übernehmen.
    if let Some(v) = reg_string(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE) {
        let target = v.trim_start().strip_prefix('"').and_then(|r| r.split('"').next()).unwrap_or(&v).to_string();
        if !std::path::Path::new(&target).exists() {
            set_autostart(true);
        }
    }
}

/// Öffnet die Druck-Taste unter Windows 11 das Snipping Tool?
pub fn snipping_uses_print_key() -> bool {
    // Fehlt der Wert, ist das Snipping Tool bei Windows 11 standardmäßig aktiv.
    reg_dword(HKEY_CURRENT_USER, KEYBOARD_KEY, SNIP_VALUE).map(|v| v != 0).unwrap_or(true)
}

pub fn set_snipping_print_key(on: bool) -> bool {
    let Some(h) = open_key(KEYBOARD_KEY) else { return false };
    let v: u32 = on as u32;
    let ok = unsafe { RegSetValueExW(h, &HSTRING::from(SNIP_VALUE), None, REG_DWORD, Some(&v.to_le_bytes())) == ERROR_SUCCESS };
    unsafe {
        let _ = RegCloseKey(h);
    }
    ok
}

pub fn shell_open(target: &str) {
    let t = HSTRING::from(target);
    unsafe {
        ShellExecuteW(None, &HSTRING::from("open"), &t, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

/// Explorer öffnen und die Datei markieren.
pub fn show_in_folder(p: &Path) {
    let args = HSTRING::from(format!("/select,\"{}\"", p.display()));
    unsafe {
        ShellExecuteW(None, &HSTRING::from("open"), &HSTRING::from("explorer.exe"), &args, PCWSTR::null(), SW_SHOWNORMAL);
    }
}

/// „Bilder“-Ordner des Benutzers (berücksichtigt OneDrive-Umleitung).
pub fn pictures_dir() -> PathBuf {
    use windows::Win32::UI::Shell::{FOLDERID_Pictures, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    unsafe {
        if let Ok(p) = SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None) {
            let s = p.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
            if !s.is_empty() {
                return PathBuf::from(s);
            }
        }
    }
    std::env::var_os("USERPROFILE").map(|u| PathBuf::from(u).join("Pictures")).unwrap_or_else(std::env::temp_dir)
}

/// Lokale Uhrzeit: (Jahr, Monat, Tag, Stunde, Minute, Sekunde, Millisekunde)
pub fn local_time() -> (u16, u16, u16, u16, u16, u16, u16) {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds)
}

/// Fenster wirklich nach vorne holen. Windows erlaubt das nur dem Prozess mit der
/// letzten Eingabe – eine leere Mauseingabe erfüllt diese Bedingung; notfalls wird
/// die Eingabe kurz mit dem Vordergrund-Thread gekoppelt.
pub fn force_foreground(hwnd: HWND) {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_MOUSE};
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        if GetForegroundWindow() == hwnd {
            return;
        }
        let input = INPUT { r#type: INPUT_MOUSE, ..Default::default() };
        SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
        if SetForegroundWindow(hwnd).as_bool() && GetForegroundWindow() == hwnd {
            return;
        }
        let fg = GetForegroundWindow();
        let fg_thread = GetWindowThreadProcessId(fg, None);
        let me = GetCurrentThreadId();
        let attached = fg_thread != 0 && fg_thread != me && AttachThreadInput(me, fg_thread, true).as_bool();
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        if attached {
            let _ = AttachThreadInput(me, fg_thread, false);
        }
    }
}

/// winit meldet die Tastatur für „Raw Input“ an. Solange das Editorfenster den
/// Fokus hat, ruft Windows dann den globalen Tastatur-Hook nicht mehr auf –
/// Druck würde das Snipping Tool öffnen. egui braucht Raw Input nicht.
pub fn drop_raw_keyboard() {
    use windows::Win32::UI::Input::{RegisterRawInputDevices, RAWINPUTDEVICE, RIDEV_REMOVE};
    let dev = RAWINPUTDEVICE { usUsagePage: 0x01, usUsage: 0x06, dwFlags: RIDEV_REMOVE, hwndTarget: HWND::default() };
    unsafe {
        let _ = RegisterRawInputDevices(&[dev], std::mem::size_of::<RAWINPUTDEVICE>() as u32);
    }
}
