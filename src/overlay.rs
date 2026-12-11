//! Auswahl-Overlay: Zeigt den eingefrorenen Bildschirm abgedunkelt über allen
//! Monitoren. Fenster rasten beim Überfahren ein (Klick übernimmt das ganze
//! Fenster), ein aufgezogener Bereich rastet an Fensterkanten ein und lässt sich
//! danach an acht Griffen anpassen oder verschieben.
//!
//! Reines Win32/GDI im Hintergrund-Thread – unabhängig vom Editor-Fenster.

use crate::capture::{self, Shot, Win};
use crate::hook::{self, Route};
use crate::i18n::t;
use std::cell::Cell;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_MENU};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_APP_KEY: u32 = WM_APP + 10;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Normal,
    Scroll,
    Video,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Edit,
    Copy,
    Save,
    Scroll,
    Video,
    Cancel,
}

pub struct Selection {
    pub rect: RECT,
    pub action: Action,
    pub shot: Shot,
}

pub const ACCENT: (u8, u8, u8) = (0, 150, 155);

pub fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16)
}

pub fn accent() -> COLORREF {
    rgb(ACCENT.0, ACCENT.1, ACCENT.2)
}

// ---------------------------------------------------------------------------
// GDI-Hilfen

pub struct Canvas {
    pub dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
}

impl Canvas {
    /// 32-Bit-DIB (oben nach unten), optional mit Pixeln gefüllt.
    pub fn new(w: i32, h: i32, pixels: Option<&[u8]>) -> Canvas {
        unsafe {
            let screen = GetDC(None);
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(screen), &bi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap_or_default();
            if let Some(px) = pixels {
                if !bits.is_null() {
                    std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u8, px.len().min((w * h * 4) as usize));
                }
            }
            let dc = CreateCompatibleDC(Some(screen));
            let old = SelectObject(dc, bmp.into());
            ReleaseDC(None, screen);
            Canvas { dc, bmp, old }
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

pub fn fill(dc: HDC, r: RECT, c: COLORREF) {
    unsafe {
        let b = CreateSolidBrush(c);
        FillRect(dc, &r, b);
        let _ = DeleteObject(b.into());
    }
}

pub fn round_rect(dc: HDC, r: RECT, radius: i32, fill_c: COLORREF, border: Option<COLORREF>) {
    unsafe {
        let b = CreateSolidBrush(fill_c);
        let p = match border {
            Some(c) => CreatePen(PS_SOLID, 1, c),
            None => CreatePen(PS_NULL, 0, COLORREF(0)),
        };
        let ob = SelectObject(dc, b.into());
        let op = SelectObject(dc, p.into());
        let _ = RoundRect(dc, r.left, r.top, r.right, r.bottom, radius, radius);
        SelectObject(dc, ob);
        SelectObject(dc, op);
        let _ = DeleteObject(b.into());
        let _ = DeleteObject(p.into());
    }
}

pub fn icon_face() -> PCWSTR {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    if std::path::Path::new(&windir).join("Fonts").join("SegoeIcons.ttf").exists() {
        w!("Segoe Fluent Icons")
    } else {
        w!("Segoe MDL2 Assets")
    }
}

pub fn font(px: i32, weight: i32, face: PCWSTR) -> HFONT {
    unsafe {
        CreateFontW(
            -px,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            face,
        )
    }
}

pub fn text_size(dc: HDC, f: HFONT, s: &str) -> SIZE {
    let w: Vec<u16> = s.encode_utf16().collect();
    let mut sz = SIZE::default();
    unsafe {
        let o = SelectObject(dc, f.into());
        let _ = GetTextExtentPoint32W(dc, &w, &mut sz);
        SelectObject(dc, o);
    }
    sz
}

pub fn draw_text(dc: HDC, f: HFONT, s: &str, mut r: RECT, color: COLORREF, flags: DRAW_TEXT_FORMAT) {
    let mut w: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        let o = SelectObject(dc, f.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, color);
        DrawTextW(dc, &mut w, &mut r, flags | DT_NOPREFIX);
        SelectObject(dc, o);
    }
}

fn norm(r: RECT) -> RECT {
    RECT { left: r.left.min(r.right), top: r.top.min(r.bottom), right: r.left.max(r.right), bottom: r.top.max(r.bottom) }
}

fn key_down(vk: u16) -> bool {
    unsafe { GetAsyncKeyState(vk as i32) as u16 & 0x8000 != 0 }
}

// ---------------------------------------------------------------------------

struct Btn {
    rect: RECT,
    action: Action,
    icon: &'static str,
    label: &'static str,
    primary: bool,
}

#[derive(Clone, Copy)]
enum Drag {
    None,
    Create { start: POINT, moved: bool },
    Move { start: POINT, orig: RECT },
    Resize { handle: u8, orig: RECT },
    Button(Action),
}

struct Ov {
    hwnd: HWND,
    vs: RECT,
    shot: Shot,
    bright: Canvas,
    dark: Canvas,
    back: Canvas,
    wins: Vec<Win>,
    monitors: Vec<RECT>,
    xs: Vec<i32>,
    ys: Vec<i32>,
    mode: Mode,
    default_action: Action,
    snap: bool,
    sel: Option<RECT>,
    hover: Option<RECT>,
    drag: Drag,
    mouse: POINT,
    btns: Vec<Btn>,
    hover_btn: Option<usize>,
    result: Option<Action>,
}

thread_local! {
    static OV: Cell<*mut Ov> = const { Cell::new(std::ptr::null_mut()) };
}

fn with<R>(f: impl FnOnce(&mut Ov) -> R) -> Option<R> {
    let p = OV.with(|c| c.get());
    if p.is_null() {
        None
    } else {
        Some(f(unsafe { &mut *p }))
    }
}

/// Auswahl durchführen. Blockiert (eigene Nachrichtenschleife) bis zur Entscheidung.
pub fn run(mode: Mode, default_action: Action, snap: bool) -> Option<Selection> {
    let vs = capture::virtual_screen();
    let shot = capture::grab(vs);
    let wins = capture::windows(&[]);
    let monitors = capture::monitors();

    let (w, h) = (shot.w, shot.h);
    let bright = Canvas::new(w, h, Some(&shot.bgra));
    let mut dark_px = shot.bgra.clone();
    for px in dark_px.chunks_exact_mut(4) {
        px[0] = (px[0] as u16 * 115 / 255) as u8;
        px[1] = (px[1] as u16 * 115 / 255) as u8;
        px[2] = (px[2] as u16 * 115 / 255) as u8;
    }
    let dark = Canvas::new(w, h, Some(&dark_px));
    drop(dark_px);
    let back = Canvas::new(w, h, None);

    let mut xs: Vec<i32> = Vec::new();
    let mut ys: Vec<i32> = Vec::new();
    for r in wins.iter().map(|w| w.rect).chain(monitors.iter().copied()) {
        xs.extend([r.left, r.right]);
        ys.extend([r.top, r.bottom]);
    }

    let mut ov = Box::new(Ov {
        hwnd: HWND::default(),
        vs,
        shot,
        bright,
        dark,
        back,
        wins,
        monitors,
        xs,
        ys,
        mode,
        default_action,
        snap,
        sel: None,
        hover: None,
        drag: Drag::None,
        mouse: POINT::default(),
        btns: Vec::new(),
        hover_btn: None,
        result: None,
    });

    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let class = w!("SpeedyCapture.Overlay");
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&wc);
        OV.with(|c| c.set(&mut *ov as *mut Ov));
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class,
            w!("SpeedyCapture"),
            WS_POPUP,
            vs.left,
            vs.top,
            vs.right - vs.left,
            vs.bottom - vs.top,
            None,
            None,
            Some(hinst.into()),
            None,
        );
        let Ok(hwnd) = hwnd else {
            OV.with(|c| c.set(std::ptr::null_mut()));
            return None;
        };
        ov.hwnd = hwnd;
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        ov.mouse = p;
        update_hover(&mut ov);
        hook::set_route(Route::Forward { hwnd, all_keys: true });
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        // Strg schaltet zwischen Fenster und Fensterteil um – ohne Mausbewegung
        SetTimer(Some(hwnd), 1, 80, None);
        crate::winsys::force_foreground(hwnd);

        let mut msg = MSG::default();
        while ov.result.is_none() {
            if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                // WM_QUIT weiterreichen
                PostQuitMessage(msg.wParam.0 as i32);
                ov.result = Some(Action::Cancel);
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        hook::set_route(Route::Hotkeys);
        let _ = DestroyWindow(hwnd);
        OV.with(|c| c.set(std::ptr::null_mut()));
    }
    let action = ov.result.unwrap_or(Action::Cancel);
    let sel = ov.sel;
    match (action, sel) {
        (Action::Cancel, _) | (_, None) => None,
        (action, Some(rect)) => {
            let ov = *ov;
            Some(Selection { rect, action, shot: ov.shot })
        }
    }
}

// ---------------------------------------------------------------------------

fn scale(ov: &Ov) -> f32 {
    let p = match ov.sel {
        Some(r) => POINT { x: (r.left + r.right) / 2, y: r.bottom },
        None => ov.mouse,
    };
    capture::scale_at(p)
}

fn monitor_of(ov: &Ov, p: POINT) -> RECT {
    ov.monitors.iter().copied().find(|m| capture::contains(m, p)).unwrap_or(ov.vs)
}

fn update_hover(ov: &mut Ov) {
    let p = ov.mouse;
    let ctrl = key_down(VK_CONTROL.0);
    // Normal: ganzes Fenster (Strg: Unterfenster); Scrolling umgekehrt
    let want_child = (ov.mode == Mode::Scroll) != ctrl;
    let r = match ov.wins.iter().find(|w| capture::contains(&w.rect, p)) {
        Some(w) => {
            let child = if want_child { capture::child_at(w.hwnd, w.rect, p) } else { None };
            capture::intersect(child.unwrap_or(w.rect), ov.vs)
        }
        None => monitor_of(ov, p),
    };
    ov.hover = Some(r);
}

fn snap_val(v: i32, edges: &[i32], tol: i32) -> i32 {
    let mut best = v;
    let mut bd = tol + 1;
    for &e in edges {
        let d = (e - v).abs();
        if d < bd {
            bd = d;
            best = e;
        }
    }
    best
}

fn snap_point(ov: &Ov, p: POINT) -> POINT {
    if !ov.snap || key_down(VK_MENU.0) {
        return p;
    }
    let tol = (10.0 * capture::scale_at(p)) as i32;
    POINT { x: snap_val(p.x, &ov.xs, tol), y: snap_val(p.y, &ov.ys, tol) }
}

fn handles(r: RECT, s: f32) -> [RECT; 8] {
    let hs = (5.0 * s).round() as i32;
    let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    let pts = [
        (r.left, r.top),
        (cx, r.top),
        (r.right, r.top),
        (r.right, cy),
        (r.right, r.bottom),
        (cx, r.bottom),
        (r.left, r.bottom),
        (r.left, cy),
    ];
    pts.map(|(x, y)| RECT { left: x - hs, top: y - hs, right: x + hs + 1, bottom: y + hs + 1 })
}

fn handle_at(ov: &Ov, p: POINT) -> Option<u8> {
    let r = ov.sel?;
    let s = scale(ov);
    let grow = (4.0 * s) as i32;
    handles(r, s).iter().position(|h| {
        capture::contains(&RECT { left: h.left - grow, top: h.top - grow, right: h.right + grow, bottom: h.bottom + grow }, p)
    })
    .map(|i| i as u8)
}

fn button_at(ov: &Ov, p: POINT) -> Option<usize> {
    if !matches!(ov.drag, Drag::None | Drag::Button(_)) {
        return None;
    }
    ov.btns.iter().position(|b| capture::contains(&b.rect, p))
}

fn layout_buttons(ov: &mut Ov) {
    ov.btns.clear();
    let Some(sel) = ov.sel else { return };
    if !matches!(ov.drag, Drag::None | Drag::Button(_)) {
        return;
    }
    let s = scale(ov);
    let defs: Vec<(Action, &'static str, &'static str, bool)> = match ov.mode {
        Mode::Normal => vec![
            (Action::Edit, "\u{E70F}", t("Bearbeiten", "Edit"), ov.default_action == Action::Edit),
            (Action::Copy, "\u{E8C8}", t("Kopieren", "Copy"), ov.default_action == Action::Copy),
            (Action::Save, "\u{E74E}", t("Speichern", "Save"), false),
            (Action::Cancel, "\u{E711}", "", false),
        ],
        Mode::Scroll => vec![
            (Action::Scroll, "\u{E74B}", t("Scrollen starten", "Start scrolling"), true),
            (Action::Cancel, "\u{E711}", "", false),
        ],
        Mode::Video => vec![
            (Action::Video, "\u{E714}", t("Aufnahme starten", "Start recording"), true),
            (Action::Cancel, "\u{E711}", "", false),
        ],
    };
    let ft = font((14.0 * s) as i32, 400, w!("Segoe UI"));
    // Hauptknopf wird fett gezeichnet – auch so messen
    let fb = font((14.0 * s) as i32, 600, w!("Segoe UI"));
    let bh = (34.0 * s) as i32;
    let pad = (12.0 * s) as i32;
    let icon_w = (16.0 * s) as i32;
    let gap = (4.0 * s) as i32;
    let mut widths = Vec::new();
    for (_, _, label, primary) in &defs {
        let tw = if label.is_empty() { 0 } else { text_size(ov.back.dc, if *primary { fb } else { ft }, label).cx + (7.0 * s) as i32 };
        widths.push(pad * 2 + icon_w + tw - if label.is_empty() { (2.0 * s) as i32 } else { 0 });
    }
    unsafe {
        let _ = DeleteObject(ft.into());
        let _ = DeleteObject(fb.into());
    }
    let inner = (5.0 * s) as i32;
    let total_w: i32 = widths.iter().sum::<i32>() + gap * (defs.len() as i32 - 1) + inner * 2;
    let total_h = bh + inner * 2;
    let mon = monitor_of(ov, POINT { x: (sel.left + sel.right) / 2, y: (sel.top + sel.bottom) / 2 });
    let margin = (10.0 * s) as i32;
    let mut x = (sel.left + sel.right) / 2 - total_w / 2;
    x = x.clamp(mon.left + margin, (mon.right - margin - total_w).max(mon.left + margin));
    let below = sel.bottom + margin;
    let above = sel.top - margin - total_h;
    let y = if below + total_h <= mon.bottom - margin {
        below
    } else if above >= mon.top + margin {
        above
    } else {
        sel.bottom - margin - total_h
    };
    let mut bx = x + inner;
    for ((action, icon, label, primary), w) in defs.into_iter().zip(widths) {
        ov.btns.push(Btn { rect: RECT { left: bx, top: y + inner, right: bx + w, bottom: y + inner + bh }, action, icon, label, primary });
        bx += w + gap;
    }
}

/// Aktion für Enter/Doppelklick
fn primary_action(ov: &Ov) -> Action {
    match ov.mode {
        Mode::Scroll => Action::Scroll,
        Mode::Video => Action::Video,
        Mode::Normal => ov.default_action,
    }
}

fn finish(ov: &mut Ov, a: Action) {
    if a != Action::Cancel && ov.sel.is_none() {
        return;
    }
    ov.result = Some(a);
}

fn invalidate(ov: &Ov) {
    unsafe {
        let _ = InvalidateRect(Some(ov.hwnd), None, false);
    }
}

fn to_client(ov: &Ov, r: RECT) -> RECT {
    RECT { left: r.left - ov.vs.left, top: r.top - ov.vs.top, right: r.right - ov.vs.left, bottom: r.bottom - ov.vs.top }
}

fn current_rect(ov: &Ov) -> Option<RECT> {
    match ov.drag {
        Drag::Create { start, moved: true } => {
            let p = snap_point(ov, ov.mouse);
            Some(norm(RECT { left: start.x, top: start.y, right: p.x, bottom: p.y }))
        }
        Drag::Create { .. } => ov.hover,
        _ => ov.sel.or(ov.hover),
    }
}

fn paint(ov: &mut Ov) {
    let dc = ov.back.dc;
    let (w, h) = (ov.shot.w, ov.shot.h);
    let s = scale(ov);
    let ac = accent();
    unsafe {
        let _ = BitBlt(dc, 0, 0, w, h, Some(ov.dark.dc), 0, 0, SRCCOPY);
        let selected = ov.sel.is_some() && matches!(ov.drag, Drag::None | Drag::Button(_) | Drag::Move { .. } | Drag::Resize { .. });
        if let Some(r) = current_rect(ov) {
            let c = to_client(ov, r);
            let _ = BitBlt(dc, c.left, c.top, c.right - c.left, c.bottom - c.top, Some(ov.bright.dc), c.left, c.top, SRCCOPY);
            // Rahmen außen um den Bereich (die Auswahl selbst bleibt unverdeckt)
            let th = if selected || matches!(ov.drag, Drag::Create { moved: true, .. }) { (2.0 * s).round().max(1.0) as i32 } else { (3.0 * s).round() as i32 };
            for e in [
                RECT { left: c.left - th, top: c.top - th, right: c.right + th, bottom: c.top },
                RECT { left: c.left - th, top: c.bottom, right: c.right + th, bottom: c.bottom + th },
                RECT { left: c.left - th, top: c.top, right: c.left, bottom: c.bottom },
                RECT { left: c.right, top: c.top, right: c.right + th, bottom: c.bottom },
            ] {
                fill(dc, e, ac);
            }
            if selected {
                for hr in handles(r, s) {
                    let hc = to_client(ov, hr);
                    fill(dc, hc, ac);
                    let b = (1.5 * s).round().max(1.0) as i32;
                    fill(dc, RECT { left: hc.left + b, top: hc.top + b, right: hc.right - b, bottom: hc.bottom - b }, rgb(255, 255, 255));
                }
            }
            // Größe
            let label = format!("{} × {}", r.right - r.left, r.bottom - r.top);
            let f = font((13.0 * s) as i32, 600, w!("Segoe UI"));
            let ts = text_size(dc, f, &label);
            let (px, py) = ((8.0 * s) as i32, (4.0 * s) as i32);
            let bw = ts.cx + px * 2;
            let bh = ts.cy + py * 2;
            let mut lx = c.left;
            let mut ly = c.top - bh - (6.0 * s) as i32;
            if ly < 0 {
                ly = c.top + (6.0 * s) as i32;
                lx = c.left + (6.0 * s) as i32;
            }
            let lr = RECT { left: lx, top: ly, right: lx + bw, bottom: ly + bh };
            round_rect(dc, lr, (8.0 * s) as i32, rgb(24, 26, 30), None);
            draw_text(dc, f, &label, lr, rgb(255, 255, 255), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            let _ = DeleteObject(f.into());
        }

        // Hinweis oben, solange nichts gewählt ist
        if ov.sel.is_none() && !matches!(ov.drag, Drag::Create { moved: true, .. }) {
            let mon = to_client(ov, monitor_of(ov, ov.mouse));
            let text = match ov.mode {
                Mode::Normal => t(
                    "Bereich aufziehen oder Fenster anklicken  ·  Strg: Fensterteil  ·  Alt: ohne Einrasten  ·  Esc: Abbrechen",
                    "Drag an area or click a window  ·  Ctrl: window part  ·  Alt: no snapping  ·  Esc: cancel",
                ),
                Mode::Scroll => t(
                    "Scrolling-Screenshot: scrollbaren Bereich anklicken oder aufziehen  ·  Strg: ganzes Fenster  ·  Esc: Abbrechen",
                    "Scrolling screenshot: click or drag the scrollable area  ·  Ctrl: whole window  ·  Esc: cancel",
                ),
                Mode::Video => t(
                    "Video: Bereich aufziehen oder Fenster anklicken  ·  Strg: Fensterteil  ·  Esc: Abbrechen",
                    "Video: drag an area or click a window  ·  Ctrl: window part  ·  Esc: cancel",
                ),
            };
            let f = font((14.0 * s) as i32, 400, w!("Segoe UI"));
            let ts = text_size(dc, f, text);
            let bw = ts.cx + (32.0 * s) as i32;
            let bh = ts.cy + (16.0 * s) as i32;
            let x = (mon.left + mon.right) / 2 - bw / 2;
            let y = mon.top + (24.0 * s) as i32;
            let r = RECT { left: x, top: y, right: x + bw, bottom: y + bh };
            round_rect(dc, r, (12.0 * s) as i32, rgb(24, 26, 30), Some(rgb(70, 74, 80)));
            draw_text(dc, f, text, r, rgb(240, 242, 245), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            let _ = DeleteObject(f.into());
        }

        // Knopfleiste
        if !ov.btns.is_empty() {
            let inner = (5.0 * s) as i32;
            let first = ov.btns.first().unwrap().rect;
            let last = ov.btns.last().unwrap().rect;
            let bar = to_client(ov, RECT { left: first.left - inner, top: first.top - inner, right: last.right + inner, bottom: last.bottom + inner });
            round_rect(dc, RECT { left: bar.left + 1, top: bar.top + 2, right: bar.right + 1, bottom: bar.bottom + 3 }, (14.0 * s) as i32, rgb(10, 10, 12), None);
            round_rect(dc, bar, (14.0 * s) as i32, rgb(255, 255, 255), Some(rgb(222, 224, 229)));
            let fi = font((16.0 * s) as i32, 400, icon_face());
            let ft = font((14.0 * s) as i32, 400, w!("Segoe UI"));
            let fb = font((14.0 * s) as i32, 600, w!("Segoe UI"));
            for (i, b) in ov.btns.iter().enumerate() {
                let r = to_client(ov, b.rect);
                let hover = ov.hover_btn == Some(i);
                let (bg, fg) = if b.primary {
                    (if hover { rgb(0, 128, 133) } else { ac }, rgb(255, 255, 255))
                } else if b.action == Action::Cancel && hover {
                    (rgb(251, 233, 233), rgb(198, 40, 40))
                } else {
                    (if hover { rgb(232, 234, 238) } else { rgb(255, 255, 255) }, rgb(35, 38, 43))
                };
                round_rect(dc, r, (10.0 * s) as i32, bg, None);
                let pad = (12.0 * s) as i32;
                let icon_w = (16.0 * s) as i32;
                let ir = RECT { left: r.left + pad, top: r.top, right: r.left + pad + icon_w, bottom: r.bottom };
                draw_text(dc, fi, b.icon, ir, fg, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                if !b.label.is_empty() {
                    let tr = RECT { left: ir.right + (7.0 * s) as i32, top: r.top, right: r.right, bottom: r.bottom };
                    draw_text(dc, if b.primary { fb } else { ft }, b.label, tr, fg, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                }
            }
            for f in [fi, ft, fb] {
                let _ = DeleteObject(f.into());
            }
        }
    }
}

fn on_mouse_move(ov: &mut Ov, p: POINT) {
    ov.mouse = p;
    match ov.drag {
        Drag::Create { start, moved } => {
            if !moved && ((p.x - start.x).abs() > 3 || (p.y - start.y).abs() > 3) {
                ov.drag = Drag::Create { start, moved: true };
            }
        }
        Drag::Move { start, orig } => {
            let (dx, dy) = (p.x - start.x, p.y - start.y);
            let (w, h) = (orig.right - orig.left, orig.bottom - orig.top);
            let l = (orig.left + dx).clamp(ov.vs.left, ov.vs.right - w);
            let tp = (orig.top + dy).clamp(ov.vs.top, ov.vs.bottom - h);
            ov.sel = Some(RECT { left: l, top: tp, right: l + w, bottom: tp + h });
        }
        Drag::Resize { handle, orig } => {
            let q = snap_point(ov, p);
            let mut r = orig;
            match handle {
                0 => (r.left, r.top) = (q.x, q.y),
                1 => r.top = q.y,
                2 => (r.right, r.top) = (q.x, q.y),
                3 => r.right = q.x,
                4 => (r.right, r.bottom) = (q.x, q.y),
                5 => r.bottom = q.y,
                6 => (r.left, r.bottom) = (q.x, q.y),
                _ => r.left = q.x,
            }
            ov.sel = Some(norm(r));
        }
        Drag::None => {
            if ov.sel.is_none() {
                update_hover(ov);
            }
            ov.hover_btn = button_at(ov, p);
        }
        Drag::Button(_) => ov.hover_btn = button_at(ov, p),
    }
    invalidate(ov);
}

fn on_down(ov: &mut Ov, p: POINT) {
    ov.mouse = p;
    if let Some(i) = button_at(ov, p) {
        ov.drag = Drag::Button(ov.btns[i].action);
        return;
    }
    if let Some(sel) = ov.sel {
        if let Some(hd) = handle_at(ov, p) {
            ov.drag = Drag::Resize { handle: hd, orig: sel };
            ov.btns.clear();
            return;
        }
        if capture::contains(&sel, p) {
            ov.drag = Drag::Move { start: p, orig: sel };
            ov.btns.clear();
            return;
        }
        // außerhalb: neu beginnen
        ov.sel = None;
        ov.btns.clear();
        update_hover(ov);
    }
    ov.drag = Drag::Create { start: snap_point(ov, p), moved: false };
    invalidate(ov);
}

fn on_up(ov: &mut Ov, p: POINT) {
    ov.mouse = p;
    let drag = std::mem::replace(&mut ov.drag, Drag::None);
    match drag {
        Drag::Button(a) => {
            if button_at(ov, p).map(|i| ov.btns[i].action) == Some(a) {
                finish(ov, a);
                return;
            }
        }
        Drag::Create { start, moved } => {
            let r = if moved {
                let q = snap_point(ov, p);
                norm(RECT { left: start.x, top: start.y, right: q.x, bottom: q.y })
            } else {
                ov.hover.unwrap_or(ov.vs)
            };
            if r.right - r.left >= 4 && r.bottom - r.top >= 4 {
                ov.sel = Some(r);
            }
        }
        Drag::Resize { .. } => {
            if let Some(r) = ov.sel {
                if r.right - r.left < 4 || r.bottom - r.top < 4 {
                    ov.sel = None;
                    update_hover(ov);
                }
            }
        }
        _ => {}
    }
    layout_buttons(ov);
    ov.hover_btn = button_at(ov, p);
    invalidate(ov);
}

fn on_key(ov: &mut Ov, vk: u32, mods: u32) {
    let (ctrl, shift) = (mods & 1 != 0, mods & 2 != 0);
    const VK_ESC: u32 = 0x1B;
    const VK_RET: u32 = 0x0D;
    match vk {
        VK_ESC => {
            if !matches!(ov.drag, Drag::None) {
                ov.drag = Drag::None;
                unsafe {
                    let _ = ReleaseCapture();
                }
                layout_buttons(ov);
            } else {
                finish(ov, Action::Cancel);
            }
        }
        VK_RET => {
            if ov.sel.is_some() {
                let a = primary_action(ov);
                finish(ov, a);
            } else if ov.hover.is_some() {
                ov.sel = ov.hover;
                layout_buttons(ov);
            }
        }
        0x43 if ctrl && ov.mode == Mode::Normal => {
            if ov.sel.is_none() {
                ov.sel = ov.hover;
            }
            finish(ov, Action::Copy)
        }
        0x53 if ctrl && ov.mode == Mode::Normal => {
            if ov.sel.is_none() {
                ov.sel = ov.hover;
            }
            finish(ov, Action::Save)
        }
        0x41 if ctrl => {
            ov.sel = Some(ov.vs);
            layout_buttons(ov);
        }
        0x25..=0x28 => {
            if let Some(mut r) = ov.sel {
                let step = if ctrl { 10 } else { 1 };
                let (dx, dy) = match vk {
                    0x25 => (-step, 0),
                    0x26 => (0, -step),
                    0x27 => (step, 0),
                    _ => (0, step),
                };
                if shift {
                    r.right = (r.right + dx).max(r.left + 4);
                    r.bottom = (r.bottom + dy).max(r.top + 4);
                } else {
                    r = RECT { left: r.left + dx, top: r.top + dy, right: r.right + dx, bottom: r.bottom + dy };
                }
                ov.sel = Some(r);
                layout_buttons(ov);
            }
        }
        _ => {}
    }
    invalidate(ov);
}

fn set_cursor(ov: &Ov) {
    let p = ov.mouse;
    let id = if button_at(ov, p).is_some() {
        IDC_HAND
    } else {
        match ov.drag {
            Drag::Move { .. } => IDC_SIZEALL,
            Drag::Resize { handle, .. } => resize_cursor(handle),
            Drag::None => match (ov.sel, handle_at(ov, p)) {
                (Some(_), Some(h)) => resize_cursor(h),
                (Some(s), None) if capture::contains(&s, p) => IDC_SIZEALL,
                _ => IDC_CROSS,
            },
            _ => IDC_CROSS,
        }
    };
    unsafe {
        SetCursor(LoadCursorW(None, id).ok());
    }
}

fn resize_cursor(h: u8) -> PCWSTR {
    match h {
        0 | 4 => IDC_SIZENWSE,
        2 | 6 => IDC_SIZENESW,
        1 | 5 => IDC_SIZENS,
        _ => IDC_SIZEWE,
    }
}

fn lparam_point(ov: &Ov, lp: LPARAM) -> POINT {
    let x = (lp.0 & 0xFFFF) as i16 as i32;
    let y = ((lp.0 >> 16) & 0xFFFF) as i16 as i32;
    POINT { x: x + ov.vs.left, y: y + ov.vs.top }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let handled = with(|ov| {
        if ov.hwnd != hwnd && !ov.hwnd.is_invalid() {
            return None;
        }
        match msg {
            WM_PAINT => {
                unsafe {
                    let mut ps = PAINTSTRUCT::default();
                    let dc = BeginPaint(hwnd, &mut ps);
                    paint(ov);
                    let _ = BitBlt(dc, 0, 0, ov.shot.w, ov.shot.h, Some(ov.back.dc), 0, 0, SRCCOPY);
                    let _ = EndPaint(hwnd, &ps);
                }
                Some(LRESULT(0))
            }
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_MOUSEMOVE => {
                let p = lparam_point(ov, lp);
                on_mouse_move(ov, p);
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN => {
                unsafe {
                    SetCapture(hwnd);
                }
                let p = lparam_point(ov, lp);
                on_down(ov, p);
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                unsafe {
                    let _ = ReleaseCapture();
                }
                let p = lparam_point(ov, lp);
                on_up(ov, p);
                Some(LRESULT(0))
            }
            WM_LBUTTONDBLCLK => {
                let p = lparam_point(ov, lp);
                if ov.sel.is_some_and(|s| capture::contains(&s, p)) && button_at(ov, p).is_none() {
                    let a = primary_action(ov);
                    finish(ov, a);
                } else {
                    on_down(ov, p);
                }
                Some(LRESULT(0))
            }
            WM_RBUTTONUP => {
                finish(ov, Action::Cancel);
                Some(LRESULT(0))
            }
            WM_SETCURSOR => {
                set_cursor(ov);
                Some(LRESULT(1))
            }
            WM_KEYDOWN => {
                // Tasten kommen normalerweise über den Tastatur-Hook (WM_APP_KEY);
                // falls nicht, hier die wichtigsten
                if wp.0 as u32 == 0x1B {
                    on_key(ov, 0x1B, 0);
                }
                Some(LRESULT(0))
            }
            WM_APP_KEY => {
                on_key(ov, wp.0 as u32, lp.0 as u32);
                Some(LRESULT(0))
            }
            WM_DPICHANGED => Some(LRESULT(0)),
            WM_TIMER => {
                if ov.sel.is_none() && matches!(ov.drag, Drag::None) {
                    let before = ov.hover;
                    update_hover(ov);
                    if ov.hover != before {
                        invalidate(ov);
                    }
                }
                Some(LRESULT(0))
            }
            WM_ACTIVATE => {
                // Strg-Status kann sich geändert haben
                Some(LRESULT(0))
            }
            _ => None,
        }
    })
    .flatten();
    match handled {
        Some(r) => r,
        None => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

/// Fehlermeldung ohne Editor (z. B. wenn die Aufnahme scheitert)
#[allow(dead_code)]
pub fn message(text: &str) {
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), &HSTRING::from("SpeedyCapture"), MB_OK | MB_ICONINFORMATION | MB_TOPMOST);
    }
}
