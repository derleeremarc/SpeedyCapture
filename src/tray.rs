//! Hintergrund-Thread: Tray-Symbol, Befehle (Screenshot, Scrolling, Editor) und
//! die Aufnahmeabläufe. Läuft unabhängig vom (meist versteckten) Editor-Fenster.

use crate::events::{push, Event};
use crate::i18n::t;
use crate::overlay::{self, Action, Mode};
use crate::{export, history, hook, scroll, settings};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Arc;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: PCWSTR = w!("SpeedyCapture.Tray");
const WM_APP_CMD: u32 = WM_APP + 1;
const WM_APP_TRAY: u32 = WM_APP + 2;
const NIN_KEYSELECT_: u32 = NIN_SELECT | 1; // NINF_KEY

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    Capture = 1,
    Scroll = 2,
    Editor = 3,
    Quit = 4,
    Settings = 5,
    Welcome = 6,
}

impl Cmd {
    fn from(v: usize) -> Option<Cmd> {
        Some(match v {
            1 => Cmd::Capture,
            2 => Cmd::Scroll,
            3 => Cmd::Editor,
            4 => Cmd::Quit,
            5 => Cmd::Settings,
            6 => Cmd::Welcome,
            _ => return None,
        })
    }
}

static TRAY: AtomicIsize = AtomicIsize::new(0);
static BUSY: AtomicBool = AtomicBool::new(false);
static TASKBAR_CREATED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn post(cmd: Cmd) {
    post_to(HWND(TRAY.load(Ordering::SeqCst) as *mut _), cmd);
}

pub fn post_to(hwnd: HWND, cmd: Cmd) {
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_APP_CMD, WPARAM(cmd as usize), LPARAM(0));
    }
}

/// Läuft schon eine Instanz? Dann ihr den Befehl schicken.
pub fn forward_to_running(cmd: Cmd) -> bool {
    unsafe {
        if let Ok(h) = FindWindowW(CLASS, PCWSTR::null()) {
            if !h.is_invalid() {
                // dem anderen Prozess erlauben, sein Fenster nach vorne zu holen
                let mut pid = 0u32;
                GetWindowThreadProcessId(h, Some(&mut pid));
                let _ = AllowSetForegroundWindow(pid);
                post_to(h, cmd);
                return true;
            }
        }
    }
    false
}

/// Tray-Thread starten.
pub fn start(welcome: bool) {
    std::thread::Builder::new()
        .name("SpeedyCapture-Tray".into())
        .spawn(move || unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: CLASS, ..Default::default() });
            TASKBAR_CREATED.store(RegisterWindowMessageW(w!("TaskbarCreated")), Ordering::SeqCst);
            let Ok(hwnd) = CreateWindowExW(WINDOW_EX_STYLE(0), CLASS, w!("SpeedyCapture"), WS_OVERLAPPED, 0, 0, 0, 0, None, None, Some(hinst.into()), None)
            else {
                return;
            };
            TRAY.store(hwnd.0 as isize, Ordering::SeqCst);
            hook::set_tray(hwnd);
            add_icon(hwnd);
            sync_hotkeys(hwnd);
            SetTimer(Some(hwnd), TIMER_HOTKEYS, 3000, None);
            if welcome {
                post_to(hwnd, Cmd::Welcome);
            }
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        })
        .ok();
}

fn nid(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, ..Default::default() }
}

fn copy_wstr(dst: &mut [u16], s: &str) {
    let v: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
    dst[..v.len()].copy_from_slice(&v);
    dst[v.len()] = 0;
}

fn tooltip() -> String {
    let s = settings::get();
    format!("SpeedyCapture\n{}: {}\n{}: {}", t("Screenshot", "Screenshot"), s.hotkey_capture.label(), t("Scrolling", "Scrolling"), s.hotkey_scroll.label())
}

fn add_icon(hwnd: HWND) {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let cx = GetSystemMetrics(SM_CXSMICON);
        let icon = LoadImageW(Some(hinst.into()), PCWSTR(1 as *const u16), IMAGE_ICON, cx, cx, LR_DEFAULTCOLOR)
            .map(|h| HICON(h.0))
            .unwrap_or_else(|_| LoadIconW(None, IDI_APPLICATION).unwrap_or_default());
        let mut d = nid(hwnd);
        d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
        d.uCallbackMessage = WM_APP_TRAY;
        d.hIcon = icon;
        copy_wstr(&mut d.szTip, &tooltip());
        let _ = Shell_NotifyIconW(NIM_ADD, &d);
        d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &d);
    }
}

fn update_tip(hwnd: HWND) {
    let mut d = nid(hwnd);
    d.uFlags = NIF_TIP | NIF_SHOWTIP;
    copy_wstr(&mut d.szTip, &tooltip());
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
    }
}

fn remove_icon(hwnd: HWND) {
    let d = nid(hwnd);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &d);
    }
}

fn balloon(hwnd: HWND, title: &str, text: &str) {
    let mut d = nid(hwnd);
    d.uFlags = NIF_INFO;
    d.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON;
    copy_wstr(&mut d.szInfoTitle, title);
    copy_wstr(&mut d.szInfo, text);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
    }
}

const ID_CAPTURE: usize = 1;
const ID_SCROLL: usize = 2;
const ID_EDITOR: usize = 3;
const ID_AUTOSTART: usize = 4;
const ID_SETTINGS: usize = 5;
const ID_QUIT: usize = 6;
const ID_FOLDER: usize = 7;

fn show_menu(hwnd: HWND) {
    let s = settings::get();
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let item = |id: usize, text: String, flags: MENU_ITEM_FLAGS| {
            let _ = AppendMenuW(m, MF_STRING | flags, id, &HSTRING::from(text));
        };
        item(ID_CAPTURE, format!("{}\t{}", t("Screenshot", "Screenshot"), s.hotkey_capture.label()), MF_DEFAULT);
        item(ID_SCROLL, format!("{}\t{}", t("Scrolling-Screenshot", "Scrolling screenshot"), s.hotkey_scroll.label()), MENU_ITEM_FLAGS(0));
        item(ID_EDITOR, t("Editor öffnen", "Open editor").into(), MENU_ITEM_FLAGS(0));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        item(ID_FOLDER, t("Verlaufsordner öffnen", "Open history folder").into(), MENU_ITEM_FLAGS(0));
        let auto = if crate::winsys::autostart_enabled() { MF_CHECKED } else { MF_UNCHECKED };
        item(ID_AUTOSTART, t("Mit Windows starten", "Start with Windows").into(), auto);
        item(ID_SETTINGS, t("Einstellungen …", "Settings …").into(), MENU_ITEM_FLAGS(0));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        item(ID_QUIT, t("Beenden", "Quit").into(), MENU_ITEM_FLAGS(0));

        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, p.x, p.y, None, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(m);
        match cmd.0 as usize {
            ID_CAPTURE => post_to(hwnd, Cmd::Capture),
            ID_SCROLL => post_to(hwnd, Cmd::Scroll),
            ID_EDITOR => push(Event::ShowEditor),
            ID_FOLDER => {
                let _ = std::fs::create_dir_all(history::dir());
                crate::winsys::shell_open(&history::dir().display().to_string());
            }
            ID_AUTOSTART => {
                let on = !crate::winsys::autostart_enabled();
                crate::winsys::set_autostart(on);
            }
            ID_SETTINGS => post_to(hwnd, Cmd::Settings),
            ID_QUIT => post_to(hwnd, Cmd::Quit),
            _ => {}
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == TASKBAR_CREATED.load(Ordering::SeqCst) && msg != 0 {
        add_icon(hwnd);
        return LRESULT(0);
    }
    match msg {
        WM_APP_CMD => {
            if let Some(cmd) = Cmd::from(wp.0) {
                run_cmd(hwnd, cmd);
            }
            LRESULT(0)
        }
        WM_APP_TRAY => {
            // NOTIFYICON_VERSION_4: LOWORD(lParam) = Ereignis
            let ev = (lp.0 & 0xFFFF) as u32;
            match ev {
                WM_CONTEXTMENU | WM_RBUTTONUP => show_menu(hwnd),
                NIN_SELECT | NIN_KEYSELECT_ | WM_LBUTTONUP => push(Event::ShowEditor),
                _ => {}
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_HOTKEYS => {
            sync_hotkeys(hwnd);
            LRESULT(0)
        }
        WM_HOTKEY => {
            // Nur wenn der Tastatur-Hook die Taste nicht schon abgefangen hat
            match wp.0 {
                1 => run_cmd(hwnd, Cmd::Capture),
                2 => run_cmd(hwnd, Cmd::Scroll),
                _ => {}
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            remove_icon(hwnd);
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

const TIMER_HOTKEYS: usize = 7;

thread_local! {
    /// Per RegisterHotKey angemeldete Kürzel (Erfolg je Kürzel)
    static REGISTERED: std::cell::Cell<Option<(settings::Hotkey, settings::Hotkey, bool, bool)>> = const { std::cell::Cell::new(None) };
}

/// Zusätzlich zum Tastatur-Hook die Kürzel als System-Hotkeys anmelden. Sie greifen,
/// wenn der Hook die Taste nicht sieht – z. B. solange ein Administrator-Fenster im
/// Vordergrund ist. Schlägt die Anmeldung fehl (Druck noch beim Snipping Tool),
/// wird es alle paar Sekunden erneut versucht.
fn sync_hotkeys(hwnd: HWND) {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let Some((cap, scr)) = hook::hotkeys() else { return };
    let prev = REGISTERED.with(|r| r.get());
    if let Some((c, s, ok1, ok2)) = prev {
        if c == cap && s == scr && ok1 && ok2 {
            return;
        }
    }
    let reg = |id: i32, h: settings::Hotkey| -> bool {
        let mut m = MOD_NOREPEAT;
        if h.ctrl {
            m |= MOD_CONTROL;
        }
        if h.shift {
            m |= MOD_SHIFT;
        }
        if h.alt {
            m |= MOD_ALT;
        }
        if h.win {
            m |= MOD_WIN;
        }
        unsafe {
            let _ = UnregisterHotKey(Some(hwnd), id);
            RegisterHotKey(Some(hwnd), id, m, h.vk).is_ok()
        }
    };
    let ok1 = reg(1, cap);
    let ok2 = reg(2, scr);
    REGISTERED.with(|r| r.set(Some((cap, scr, ok1, ok2))));
}

fn run_cmd(hwnd: HWND, cmd: Cmd) {
    match cmd {
        Cmd::Capture => capture(Mode::Normal),
        Cmd::Scroll => capture(Mode::Scroll),
        Cmd::Editor => push(Event::ShowEditor),
        Cmd::Settings => push(Event::OpenSettings),
        Cmd::Welcome => {
            let s = settings::get();
            balloon(
                hwnd,
                t("SpeedyCapture läuft im Hintergrund", "SpeedyCapture is running in the background"),
                &format!(
                    "{}: {}\n{}: {}",
                    t("Screenshot", "Screenshot"),
                    s.hotkey_capture.label(),
                    t("Scrolling-Screenshot", "Scrolling screenshot"),
                    s.hotkey_scroll.label()
                ),
            );
        }
        Cmd::Quit => quit(hwnd),
    }
    update_tip(hwnd);
}

pub fn quit(hwnd: HWND) {
    remove_icon(hwnd);
    push(Event::Quit);
    // Falls der Editor nicht reagiert: spätestens nach kurzer Zeit beenden
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(3));
        std::process::exit(0);
    });
}

/// Tray-Symbol entfernen (beim Beenden aus dem Editor heraus)
pub fn shutdown() {
    let h = HWND(TRAY.load(Ordering::SeqCst) as *mut _);
    if !h.is_invalid() {
        remove_icon(h);
    }
}

fn capture(mode: Mode) {
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let s = settings::get();
    let default = if s.open_editor_after_capture { Action::Edit } else { Action::Copy };
    if let Some(sel) = overlay::run(mode, default, s.window_snap) {
        match mode {
            Mode::Normal => {
                let img = sel.shot.crop_rgba(sel.rect);
                drop(sel.shot);
                deliver(img, sel.action);
            }
            Mode::Scroll => {
                drop(sel.shot);
                if let Some(img) = scroll::run(sel.rect) {
                    deliver(img, default);
                }
            }
        }
    }
    BUSY.store(false, Ordering::SeqCst);
    push(Event::CaptureFinished);
}

/// Aufnahme weiterverarbeiten (eigener Thread: Kodieren und Zwischenablage dauern).
fn deliver(img: image::RgbaImage, action: Action) {
    std::thread::spawn(move || {
        let s = settings::get();
        let id = history::new_id();
        let img = Arc::new(img);
        push(Event::Captured { id: id.clone(), image: img.clone(), open: action == Action::Edit });
        let copy = action == Action::Copy || (action == Action::Edit && s.copy_after_capture);
        if copy {
            match export::copy_image(&img) {
                Ok(()) => push(Event::Status(t("In die Zwischenablage kopiert.", "Copied to the clipboard.").into())),
                Err(e) => push(Event::Message(e)),
            }
        }
        if let Err(e) = history::store(&id, &img, s.history_max) {
            push(Event::Status(format!("{}: {e}", t("Verlauf", "History"))));
        }
        if s.autosave {
            let dir = s.autosave_dir.clone().unwrap_or_else(|| crate::winsys::pictures_dir().join("Screenshots"));
            let _ = std::fs::create_dir_all(&dir);
            let p = export::unique_path(&dir, &history::file_stem(&id), s.autosave_format.ext());
            if let Err(e) = export::save_image(&img, &p) {
                push(Event::Message(e));
            }
        }
        if action == Action::Save {
            if let Some(p) = export::save_dialog(&history::file_stem(&id), s.last_dir.as_deref()) {
                match export::save_image(&img, &p) {
                    Ok(()) => {
                        push(Event::Status(format!("{} {}", t("Gespeichert:", "Saved:"), p.display())));
                    }
                    Err(e) => push(Event::Message(e)),
                }
            }
        }
    });
}
