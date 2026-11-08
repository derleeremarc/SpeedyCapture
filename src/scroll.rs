//! Scrolling-Screenshot: Der gewählte Bereich wird automatisch per Mausrad
//! weitergescrollt, nach jedem Schritt abfotografiert und zusammengesetzt.
//!
//! Ein türkiser Rahmen markiert den Bereich, ein kleines Bedienfeld zeigt den
//! Fortschritt (Fertig / Abbrechen). Beide sind von Bildschirmaufnahmen
//! ausgenommen. Verlässt die Maus den Bereich, pausiert das Scrollen.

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

struct Panel {
    hwnd: HWND,
    frame: HWND,
    /// Some(true) = fertig, Some(false) = abbrechen
    done: Option<bool>,
    height: usize,
    paused: bool,
    end: bool,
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

fn wheel(delta: i32) {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { mouseData: delta as u32, dwFlags: MOUSEEVENTF_WHEEL, ..Default::default() } },
    };
    unsafe {
        SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
    }
}

/// Aufnehmen, bis sich das Bild nicht mehr ändert (Scroll-Animationen abwarten).
fn settle(r: RECT) -> Shot {
    let mut a = capture::grab(r);
    for _ in 0..14 {
        pump(45);
        let b = capture::grab(r);
        if b.bgra == a.bgra {
            return b;
        }
        a = b;
    }
    a
}

fn cursor_in(r: RECT) -> bool {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    capture::contains(&r, p)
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
        paused: false,
        end: false,
        btns: [RECT::default(); 2],
        hover: None,
        scale: s,
    });
    PANEL.with(|c| c.set(&mut *panel as *mut Panel));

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
        let (pw, ph) = ((470.0 * s) as i32, (52.0 * s) as i32);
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
    loop {
        if with(|p| p.done.is_some()).unwrap_or(true) {
            break;
        }
        if !cursor_in(r) {
            update_panel(|p| p.paused = true);
            pump(120);
            continue;
        }
        update_panel(|p| p.paused = false);
        wheel(-delta);
        pump(70);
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
                        break; // Ende erreicht
                    }
                }
            }
            Step::Appended(dy) => {
                unchanged = 0;
                fails = 0;
                // Schrittweite anpassen: knapp zwei Drittel der Bereichshöhe pro Schritt
                let per_unit = dy as f32 / delta as f32;
                if per_unit > 0.0 {
                    let target = h as f32 * 0.62 / per_unit;
                    delta = (target / 40.0).round() as i32 * 40;
                    delta = delta.clamp(120, 1200);
                    if dy as f32 > h as f32 * 0.75 {
                        delta = 120;
                    }
                }
            }
            Step::NoMatch => {
                // zu weit: zurück und kleiner
                fails += 1;
                if fails > 4 {
                    break;
                }
                wheel(delta);
                pump(70);
                let _ = settle(r);
                delta = (delta / 2).max(30);
            }
        }
        let height = st.height();
        update_panel(|p| p.height = height);
        if height >= MAX_H {
            break;
        }
    }
    let ok = with(|p| p.done != Some(false)).unwrap_or(false);
    update_panel(|p| p.end = true);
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
    round_rect(b, dot, (10.0 * s) as i32, if p.paused { rgb(251, 140, 0) } else { accent() }, None);
    let status = if p.paused {
        t("Pausiert – Maus in den Bereich bewegen", "Paused – move the mouse into the area").to_string()
    } else {
        format!("{} {} px", t("Scrollt …", "Scrolling …"), fmt_thousands(p.height))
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
