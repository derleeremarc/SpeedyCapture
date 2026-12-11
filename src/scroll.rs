//! Scrolling-Screenshot: Der gewählte Bereich wird automatisch per Mausrad
//! weitergescrollt, nach jedem Schritt abfotografiert und zusammengesetzt.
//!
//! Ein türkiser Rahmen markiert den Bereich, ein kleines Bedienfeld zeigt den
//! Fortschritt (Fertig / Abbrechen). Beide sind von Bildschirmaufnahmen
//! ausgenommen. Verlässt die Maus den Bereich, pausiert das Scrollen.
//!
//! Die Aufnahme endet nie von selbst: Am Seitenende (oder wenn kein Anschluss
//! mehr gefunden wird) wartet sie, bis der Nutzer mit einem Mausklick, Enter
//! oder „Fertig“ übernimmt bzw. mit Esc/✕ abbricht. Ein Low-Level-Maus-Hook
//! fängt dafür Klicks ab (sie sollen nicht in der gescrollten Seite landen) und
//! verschluckt das Mausrad des Nutzers, damit es das automatische Scrollen nicht
//! durcheinanderbringt.

use crate::capture::{self, Shot};
use crate::hook::{self, Route};
use crate::i18n::t;
use crate::overlay::{self, accent, draw_text, fill, font, rgb, round_rect, Canvas};
use crate::stitch::{Step, Stitcher};
use std::cell::Cell;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Höchste Bildhöhe (Pixel)
const MAX_H: usize = 40_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Scrolling,
    Paused,
    /// Seitenende erreicht – wartet auf Klick/Enter
    End,
    /// kein Anschluss gefunden – wartet auf Klick/Enter
    Stuck,
    /// Höchsthöhe erreicht
    Full,
}

struct Panel {
    hwnd: HWND,
    frame: HWND,
    /// Some(true) = fertig, Some(false) = abbrechen
    done: Option<bool>,
    height: usize,
    state: State,
    btns: [RECT; 2],
    hover: Option<usize>,
    scale: f32,
}

thread_local! {
    static PANEL: Cell<*mut Panel> = const { Cell::new(std::ptr::null_mut()) };
}

fn with<R>(f: impl FnOnce(&mut Panel) -> R) -> Option<R> {
    let p = PANEL.with(|c| c.get());
    if p.is_null() {
        None
    } else {
        Some(f(unsafe { &mut *p }))
    }
}

/// Nachrichten verarbeiten, bis `ms` vergangen sind.
pub fn pump(ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    loop {
        let now = Instant::now();
        if now >= end {
            break;
        }
        let left = (end - now).as_millis() as u32;
        unsafe {
            MsgWaitForMultipleObjects(None, false, left, QS_ALLINPUT);
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    PostQuitMessage(msg.wParam.0 as i32);
                    return;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if with(|p| p.done.is_some()).unwrap_or(false) {
            break;
        }
    }
}

/// Markierung für eigene Eingaben (dwExtraInfo), damit der Maus-Hook sie erkennt
const OWN_INPUT: usize = 0x5C5C_0001;

fn wheel(delta: i32) {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { mouseData: delta as u32, dwFlags: MOUSEEVENTF_WHEEL, dwExtraInfo: OWN_INPUT, ..Default::default() } },
    };
    unsafe {
        SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
    }
}

/// Aufnehmen, bis sich das Bild nicht mehr ändert (Scroll-Animationen abwarten).
fn settle(r: RECT) -> Shot {
    let mut a = capture::grab(r);
    let mut same = 0;
    for _ in 0..30 {
        pump(40);
        let b = capture::grab(r);
        if b.bgra == a.bgra {
            // zweimal hintereinander still: auch langsam auslaufende Animationen sind fertig
            same += 1;
            if same >= 2 {
                return b;
            }
        } else {
            same = 0;
        }
        a = b;
    }
    a
}

/// Um `delta` scrollen (positiv = nach unten), aufgeteilt in normale Rastungen –
/// manche Programme (z. B. Edge) scrollen bei großen Werten nicht proportional.
fn scroll_by(delta: i32) {
    let mut rest = delta.abs();
    while rest > 0 {
        let d = rest.min(120);
        wheel(if delta > 0 { -d } else { d });
        rest -= d;
        if rest > 0 {
            pump(30);
        }
    }
}

fn cursor_in(r: RECT) -> bool {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    capture::contains(&r, p)
}

// --- Maus-Hook (eigener Thread, damit er auch während der Bildaufnahme sofort antwortet)

static HOOK_PANEL: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
/// Loslassen der Taste noch verschlucken (Drücken wurde verschluckt)
static SWALLOW_UP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

unsafe extern "system" fn mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    use std::sync::atomic::Ordering;
    if code == HC_ACTION as i32 {
        let m = unsafe { &*(lp.0 as *const MSLLHOOKSTRUCT) };
        // nur das eigene Mausrad durchlassen (auch per Tool eingespeiste Klicks gelten als Nutzer)
        let own = m.dwExtraInfo == OWN_INPUT;
        let panel = HWND(HOOK_PANEL.load(Ordering::SeqCst) as *mut _);
        let mut pr = RECT::default();
        let on_panel = unsafe { GetWindowRect(panel, &mut pr) }.is_ok() && capture::contains(&pr, m.pt);
        if !own {
            match wp.0 as u32 {
                // Klicks aufs Bedienfeld normal durchlassen (Knöpfe)
                WM_LBUTTONDOWN | WM_RBUTTONDOWN if !on_panel => {
                    if wp.0 as u32 == WM_LBUTTONDOWN {
                        unsafe {
                            let _ = PostMessageW(Some(panel), overlay::WM_APP_KEY, WPARAM(0x0D), LPARAM(0));
                        }
                    }
                    SWALLOW_UP.store(true, Ordering::SeqCst);
                    return LRESULT(1);
                }
                WM_LBUTTONUP | WM_RBUTTONUP if SWALLOW_UP.swap(false, Ordering::SeqCst) => return LRESULT(1),
                WM_MOUSEWHEEL | WM_MOUSEHWHEEL => return LRESULT(1),
                _ => {}
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

/// Maus-Hook in eigenem Thread starten; liefert die Thread-ID zum Beenden.
fn start_mouse_hook(panel: HWND) -> u32 {
    use std::sync::atomic::Ordering;
    HOOK_PANEL.store(panel.0 as isize, Ordering::SeqCst);
    SWALLOW_UP.store(false, Ordering::SeqCst);
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new().name("SpeedyCapture-Maus".into()).spawn(move || unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), Some(hinst.into()), 0);
        let mut msg = MSG::default();
        // Nachrichtenschlange anlegen, bevor die ID gemeldet wird
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        let _ = tx.send(windows::Win32::System::Threading::GetCurrentThreadId());
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
        if let Ok(h) = hook {
            let _ = UnhookWindowsHookEx(h);
        }
    });
    rx.recv_timeout(Duration::from_secs(2)).unwrap_or(0)
}

fn stop_mouse_hook(tid: u32) {
    if tid != 0 {
        unsafe {
            let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

fn update_panel(f: impl FnOnce(&mut Panel)) {
    with(|p| {
        f(p);
        unsafe {
            let _ = InvalidateRect(Some(p.hwnd), None, false);
        }
    });
}

/// Scrolling-Aufnahme des Bereichs `r`. `None` bei Abbruch.
pub fn run(r: RECT) -> Option<image::RgbaImage> {
    let s = capture::scale_at(POINT { x: (r.left + r.right) / 2, y: r.bottom });
    let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
    let mut panel = Box::new(Panel {
        hwnd: HWND::default(),
        frame: HWND::default(),
        done: None,
        height: (r.bottom - r.top) as usize,
        state: State::Scrolling,
        btns: [RECT::default(); 2],
        hover: None,
        scale: s,
    });
    PANEL.with(|c| c.set(&mut *panel as *mut Panel));
    let mouse_tid;

    unsafe {
        // Rahmen
        let fc = w!("SpeedyCapture.ScrollFrame");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(frame_proc), hInstance: hinst.into(), lpszClassName: fc, ..Default::default() });
        let th = (3.0 * s).round() as i32;
        let frame = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
            fc,
            w!(""),
            WS_POPUP,
            r.left - th,
            r.top - th,
            r.right - r.left + th * 2,
            r.bottom - r.top + th * 2,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .unwrap_or_default();
        let _ = SetLayeredWindowAttributes(frame, rgb(255, 0, 255), 0, LWA_COLORKEY);
        let _ = SetWindowDisplayAffinity(frame, WDA_EXCLUDEFROMCAPTURE);
        panel.frame = frame;

        // Bedienfeld
        let pc = w!("SpeedyCapture.ScrollPanel");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(panel_proc),
            hInstance: hinst.into(),
            lpszClassName: pc,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        });
        let (pw, ph) = ((600.0 * s) as i32, (52.0 * s) as i32);
        let mon = capture::monitors()
            .into_iter()
            .find(|m| capture::contains(m, POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 }))
            .unwrap_or(capture::virtual_screen());
        let gap = (12.0 * s) as i32;
        let px = ((r.left + r.right) / 2 - pw / 2).clamp(mon.left + gap, (mon.right - gap - pw).max(mon.left));
        let py = if r.bottom + gap + ph <= mon.bottom - gap {
            r.bottom + gap
        } else if r.top - gap - ph >= mon.top + gap {
            r.top - gap - ph
        } else {
            r.bottom - gap - ph
        };
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            pc,
            w!("SpeedyCapture"),
            WS_POPUP,
            px,
            py,
            pw,
            ph,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .unwrap_or_default();
        let rgn = CreateRoundRectRgn(0, 0, pw + 1, ph + 1, (16.0 * s) as i32, (16.0 * s) as i32);
        SetWindowRgn(hwnd, Some(rgn), false);
        let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
        panel.hwnd = hwnd;
        let _ = ShowWindow(frame, SW_SHOWNOACTIVATE);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        hook::set_route(Route::Forward { hwnd, all_keys: false });
        mouse_tid = start_mouse_hook(hwnd);

        // Maus in den Bereich, damit das Mausrad dort ankommt
        let _ = SetCursorPos((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    }

    pump(300);
    let (w, h) = ((r.right - r.left) as usize, (r.bottom - r.top) as usize);
    let first = settle(r);
    let mut st = Stitcher::new(first.bgra, w, h, 4);
    let mut delta: i32 = 120;
    let mut unchanged = 0;
    let mut fails = 0;
    // Zustand ohne Pause (Scrollen / Ende / kein Anschluss / voll)
    let mut state = State::Scrolling;
    loop {
        if with(|p| p.done.is_some()).unwrap_or(true) {
            break;
        }
        if matches!(state, State::Stuck | State::Full) {
            // nichts mehr zu tun – auf Klick/Enter warten
            pump(200);
            continue;
        }
        if !cursor_in(r) {
            update_panel(|p| p.state = State::Paused);
            pump(120);
            continue;
        }
        update_panel(|p| p.state = state);
        if state == State::End {
            // Seitenende: gelegentlich nachsehen, ob noch Inhalt nachgeladen wurde
            pump(600);
            if with(|p| p.done.is_some()).unwrap_or(true) || !cursor_in(r) {
                continue;
            }
        }
        scroll_by(delta);
        pump(120);
        let f = settle(r);
        if with(|p| p.done == Some(false)).unwrap_or(true) {
            break;
        }
        match st.push(f.bgra) {
            Step::Unchanged => {
                if delta < 120 {
                    delta = 120;
                } else {
                    unchanged += 1;
                    if unchanged >= 3 {
                        state = State::End;
                    }
                }
            }
            Step::Appended(dy) => {
                unchanged = 0;
                fails = 0;
                state = State::Scrolling;
                // Schrittweite anpassen: etwa die halbe Bereichshöhe pro Schritt, damit
                // sich die Bilder sicher überlappen; höchstens verdoppeln/halbieren
                let per_unit = dy as f32 / delta as f32;
                if per_unit > 0.0 {
                    let target = (h as f32 * 0.5 / per_unit / 30.0).floor() as i32 * 30;
                    delta = target.clamp(delta / 2, delta * 2).clamp(30, 1200);
                    if dy as f32 > h as f32 * 0.7 {
                        delta = (delta / 2).max(30);
                    }
                }
            }
            Step::NoMatch => {
                // zu weit: zurück und kleiner
                fails += 1;
                scroll_by(-delta);
                pump(120);
                let _ = settle(r);
                delta = (delta / 2).max(30);
                if fails >= 5 {
                    // nicht weiter hin- und herscrollen: Bisheriges behalten und warten
                    state = State::Stuck;
                }
            }
        }
        let height = st.height();
        if height >= MAX_H {
            state = State::Full;
        }
        update_panel(|p| {
            p.height = height;
            if p.state != State::Paused {
                p.state = state;
            }
        });
    }
    let ok = with(|p| p.done != Some(false)).unwrap_or(false);
    stop_mouse_hook(mouse_tid);
    hook::set_route(Route::Hotkeys);
    unsafe {
        let _ = DestroyWindow(panel.hwnd);
        let _ = DestroyWindow(panel.frame);
    }
    PANEL.with(|c| c.set(std::ptr::null_mut()));
    if !ok {
        return None;
    }
    let (w, rows, bgra) = st.finish();
    let mut rgba = bgra;
    for px in rgba.chunks_exact_mut(4) {
        px.swap(0, 2);
        px[3] = 255;
    }
    image::RgbaImage::from_raw(w as u32, rows as u32, rgba)
}

unsafe extern "system" fn frame_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            fill(dc, rc, accent());
            let th = with(|p| (3.0 * p.scale).round() as i32).unwrap_or(3);
            fill(dc, RECT { left: th, top: th, right: rc.right - th, bottom: rc.bottom - th }, rgb(255, 0, 255));
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        },
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

fn paint_panel(p: &mut Panel, dc: HDC, rc: RECT) {
    let s = p.scale;
    let back = Canvas::new(rc.right, rc.bottom, None);
    let b = back.dc;
    fill(b, rc, rgb(255, 255, 255));
    round_rect(b, rc, (16.0 * s) as i32, rgb(255, 255, 255), Some(rgb(205, 208, 214)));
    let ft = font((13.0 * s) as i32, 400, w!("Segoe UI"));
    let fb = font((14.0 * s) as i32, 600, w!("Segoe UI"));
    let fi = font((16.0 * s) as i32, 400, overlay::icon_face());
    let pad = (14.0 * s) as i32;
    // Status
    let dot = RECT { left: pad, top: rc.bottom / 2 - (5.0 * s) as i32, right: pad + (10.0 * s) as i32, bottom: rc.bottom / 2 + (5.0 * s) as i32 };
    let dot_color = match p.state {
        State::Paused | State::Stuck => rgb(251, 140, 0),
        State::End | State::Full => rgb(46, 160, 67),
        State::Scrolling => accent(),
    };
    round_rect(b, dot, (10.0 * s) as i32, dot_color, None);
    let px = fmt_thousands(p.height);
    let status = match p.state {
        State::Paused => t("Pausiert – Maus in den Bereich bewegen · Klick/Enter beendet", "Paused – move the mouse into the area · click/Enter finishes").to_string(),
        State::Scrolling => format!("{} {px} px · {}", t("Scrollt …", "Scrolling …"), t("Klick oder Enter beendet", "click or Enter finishes")),
        State::End => format!("{} · {px} px · {}", t("Ende erreicht", "End reached"), t("Klick oder Enter übernimmt", "click or Enter to finish")),
        State::Stuck => format!("{} · {px} px · {}", t("Kein Weiterscrollen möglich", "Can't scroll further"), t("Klick oder Enter übernimmt", "click or Enter to finish")),
        State::Full => format!("{} · {px} px · {}", t("Maximale Höhe erreicht", "Maximum height reached"), t("Klick oder Enter übernimmt", "click or Enter to finish")),
    };
    let bw = (96.0 * s) as i32;
    let bh = (34.0 * s) as i32;
    let gap = (6.0 * s) as i32;
    let cancel = RECT { left: rc.right - pad + (6.0 * s) as i32 - bh, top: (rc.bottom - bh) / 2, right: rc.right - pad + (6.0 * s) as i32, bottom: (rc.bottom + bh) / 2 };
    let done = RECT { left: cancel.left - gap - bw, top: cancel.top, right: cancel.left - gap, bottom: cancel.bottom };
    p.btns = [done, cancel];
    let tr = RECT { left: dot.right + (10.0 * s) as i32, top: 0, right: done.left - gap, bottom: rc.bottom };
    draw_text(b, ft, &status, tr, rgb(35, 38, 43), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    let hd = p.hover == Some(0);
    round_rect(b, done, (10.0 * s) as i32, if hd { rgb(0, 128, 133) } else { accent() }, None);
    draw_text(b, fb, t("Fertig", "Done"), done, rgb(255, 255, 255), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    let hc = p.hover == Some(1);
    round_rect(b, cancel, (10.0 * s) as i32, if hc { rgb(251, 233, 233) } else { rgb(255, 255, 255) }, None);
    draw_text(b, fi, "\u{E711}", cancel, if hc { rgb(198, 40, 40) } else { rgb(35, 38, 43) }, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    unsafe {
        let _ = BitBlt(dc, 0, 0, rc.right, rc.bottom, Some(b), 0, 0, SRCCOPY);
        for f in [ft, fb, fi] {
            let _ = DeleteObject(f.into());
        }
    }
}

fn fmt_thousands(n: usize) -> String {
    let s = n.to_string();
    let sep = if crate::i18n::get() == crate::i18n::Lang::De { '.' } else { ',' };
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(sep);
        }
        out.push(c);
    }
    out
}

unsafe extern "system" fn panel_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let pt = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
    let r = with(|p| {
        match msg {
            WM_PAINT => unsafe {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                paint_panel(p, dc, rc);
                let _ = EndPaint(hwnd, &ps);
                Some(LRESULT(0))
            },
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_MOUSEACTIVATE => Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_MOUSEMOVE => {
                let h = p.btns.iter().position(|b| capture::contains(b, pt));
                if h != p.hover {
                    p.hover = h;
                    unsafe {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                        let mut tme = TRACKMOUSEEVENT {
                            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        let _ = TrackMouseEvent(&mut tme);
                    }
                }
                Some(LRESULT(0))
            }
            0x02A3 /* WM_MOUSELEAVE */ => {
                p.hover = None;
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                match p.btns.iter().position(|b| capture::contains(b, pt)) {
                    Some(0) => p.done = Some(true),
                    Some(1) => p.done = Some(false),
                    _ => {}
                }
                Some(LRESULT(0))
            }
            overlay::WM_APP_KEY => {
                match wp.0 {
                    0x0D => p.done = Some(true),
                    0x1B => p.done = Some(false),
                    _ => {}
                }
                Some(LRESULT(0))
            }
            _ => None,
        }
    })
    .flatten();
    r.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wp, lp) })
}
