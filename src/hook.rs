//! Globaler Tastatur-Hook (WH_KEYBOARD_LL) in einem eigenen Thread.
//!
//! Ein Low-Level-Hook sieht die Druck-Taste, bevor Windows sie dem Snipping Tool
//! gibt, und kann sie verschlucken. Der Hook selbst tut nichts Aufwendiges: Er
//! schickt nur Nachrichten an das Tray-Fenster bzw. an das gerade aktive Overlay.

use crate::settings::Hotkey;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8, Ordering};
use std::sync::Mutex;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Wohin Tastendrücke gehen
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// Normalbetrieb: nur die Tastenkürzel auswerten
    Hotkeys,
    /// An ein Overlay weiterreichen (`all_keys`: alle Tasten, sonst nur Enter/Esc)
    Forward { hwnd: HWND, all_keys: bool },
    /// Nächste Taste(nkombination) als neues Kürzel aufnehmen
    Record,
}

// 0 = Hotkeys, 1 = Forward(all), 2 = Forward(Enter/Esc), 3 = Record
static ROUTE: AtomicU8 = AtomicU8::new(0);
static TARGET: AtomicIsize = AtomicIsize::new(0);
static TRAY: AtomicIsize = AtomicIsize::new(0);
/// Screenshot, Scrolling, Video
static HOTKEYS: Mutex<Option<[Hotkey; 3]>> = Mutex::new(None);
/// Ein Kürzel ist gerade gedrückt (gegen Tastenwiederholung)
static HELD: AtomicBool = AtomicBool::new(false);
/// Loslassen dieser Taste noch verschlucken (gerade als Kürzel aufgenommen)
static SKIP_UP: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn set_route(r: Route) {
    match r {
        Route::Hotkeys => ROUTE.store(0, Ordering::SeqCst),
        Route::Forward { hwnd, all_keys } => {
            TARGET.store(hwnd.0 as isize, Ordering::SeqCst);
            ROUTE.store(if all_keys { 1 } else { 2 }, Ordering::SeqCst);
        }
        Route::Record => ROUTE.store(3, Ordering::SeqCst),
    }
}

pub fn hotkeys() -> Option<[Hotkey; 3]> {
    *HOTKEYS.lock().unwrap()
}

pub fn set_hotkeys(capture: Hotkey, scroll: Hotkey, video: Hotkey) {
    *HOTKEYS.lock().unwrap() = Some([capture, scroll, video]);
}

pub fn set_tray(hwnd: HWND) {
    TRAY.store(hwnd.0 as isize, Ordering::SeqCst);
}

/// Eine unbelegte Taste einspeisen, damit das spätere Loslassen von Alt/Win nicht
/// als „nur Alt“ (Menüleiste) bzw. „nur Win“ (Startmenü) gilt.
fn mask_modifier_release() {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let key = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xE8), dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } },
    };
    unsafe {
        SendInput(&[key(false), key(true)], std::mem::size_of::<INPUT>() as i32);
    }
}

fn down(vk: i32) -> bool {
    unsafe { GetAsyncKeyState(vk) as u16 & 0x8000 != 0 }
}

fn is_modifier(vk: u32) -> bool {
    matches!(vk, 0x10 | 0x11 | 0x12 | 0xA0..=0xA5 | 0x5B | 0x5C)
}

fn current(vk: u32) -> Hotkey {
    Hotkey {
        vk,
        ctrl: down(0x11),
        shift: down(0x10),
        alt: down(0x12),
        win: down(0x5B) || down(0x5C),
    }
}

unsafe extern "system" fn proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let k = unsafe { &*(lp.0 as *const KBDLLHOOKSTRUCT) };
        let is_down = wp.0 as u32 == WM_KEYDOWN || wp.0 as u32 == WM_SYSKEYDOWN;
        let vk = k.vkCode;
        // Auch injizierte Tasten zählen (z. B. per PowerToys/AutoHotkey auf Druck umgelegt)
        if !is_modifier(vk) {
            match ROUTE.load(Ordering::SeqCst) {
                1 | 2 => {
                    let all = ROUTE.load(Ordering::SeqCst) == 1;
                    if all || vk == 0x0D || vk == 0x1B {
                        if is_down {
                            let h = current(vk);
                            let mods = (h.ctrl as u32) | (h.shift as u32) << 1 | (h.alt as u32) << 2;
                            let target = HWND(TARGET.load(Ordering::SeqCst) as *mut _);
                            unsafe {
                                let _ = PostMessageW(Some(target), crate::overlay::WM_APP_KEY, WPARAM(vk as usize), LPARAM(mods as isize));
                            }
                        }
                        return LRESULT(1);
                    }
                }
                3 => {
                    if is_down {
                        let h = current(vk);
                        SKIP_UP.store(vk, Ordering::SeqCst);
                        ROUTE.store(0, Ordering::SeqCst);
                        let rec = if vk == 0x1B && !h.ctrl && !h.alt && !h.shift { None } else { Some(h) };
                        crate::events::push(crate::events::Event::HotkeyRecorded(rec));
                    }
                    return LRESULT(1);
                }
                _ => {
                    if !is_down && SKIP_UP.load(Ordering::SeqCst) == vk {
                        SKIP_UP.store(0, Ordering::SeqCst);
                        return LRESULT(1);
                    }
                    let keys = *HOTKEYS.lock().unwrap();
                    if let Some(keys) = keys {
                        if keys.iter().any(|k| k.vk == vk) {
                            let now = current(vk);
                            let cmds = [crate::tray::Cmd::Capture, crate::tray::Cmd::Scroll, crate::tray::Cmd::Video];
                            let which = keys.iter().position(|k| *k == now).map(|i| cmds[i]);
                            if let Some(cmd) = which {
                                if is_down && (now.alt || now.win) {
                                    // Alt/Win allein losgelassen würde sonst das Menü des
                                    // Programms bzw. das Startmenü öffnen
                                    mask_modifier_release();
                                }
                                if is_down {
                                    if !HELD.swap(true, Ordering::SeqCst) {
                                        crate::tray::post_to(HWND(TRAY.load(Ordering::SeqCst) as *mut _), cmd);
                                    }
                                } else {
                                    // Druck meldet manchmal nur das Loslassen
                                    if !HELD.swap(false, Ordering::SeqCst) {
                                        crate::tray::post_to(HWND(TRAY.load(Ordering::SeqCst) as *mut _), cmd);
                                    }
                                }
                                return LRESULT(1);
                            }
                            if !is_down {
                                HELD.store(false, Ordering::SeqCst);
                            }
                        }
                    }
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

/// Hook-Thread starten (läuft bis Programmende).
pub fn start() {
    std::thread::Builder::new()
        .name("SpeedyCapture-Tastatur".into())
        .spawn(|| unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let mut hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc), Some(hinst.into()), 0);
            if hook.is_err() {
                crate::events::push(crate::events::Event::Message(
                    crate::i18n::t(
                        "Die Tastenkürzel konnten nicht eingerichtet werden. Screenshots sind weiterhin über das Tray-Symbol möglich.",
                        "The keyboard shortcuts could not be set up. Screenshots are still available from the tray icon.",
                    )
                    .into(),
                ));
                return;
            }
            // Windows entfernt Low-Level-Hooks stillschweigend, wenn sie einmal zu lange
            // brauchen (z. B. bei hoher Systemlast). Darum regelmäßig neu anmelden.
            SetTimer(None, 0, 20_000, None);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == WM_TIMER && msg.hwnd.is_invalid() {
                    if let Ok(h) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc), Some(hinst.into()), 0) {
                        if let Ok(old) = hook {
                            let _ = UnhookWindowsHookEx(old);
                        }
                        hook = Ok(h);
                    }
                    continue;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        })
        .ok();
}
