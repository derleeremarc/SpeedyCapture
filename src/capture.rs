//! Bildschirm abgreifen (GDI), Fenster- und Monitorliste.
//! Alle Koordinaten sind physische Bildschirmpixel (Per-Monitor-DPI V2).

use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Ein Bildschirmausschnitt, BGRA, Zeilen von oben nach unten.
#[derive(Clone)]
pub struct Shot {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub bgra: Vec<u8>,
}

impl Shot {
    /// Ausschnitt (Bildschirmkoordinaten) als RGBA-Bild.
    pub fn crop_rgba(&self, r: RECT) -> image::RgbaImage {
        let x0 = (r.left - self.x).clamp(0, self.w);
        let y0 = (r.top - self.y).clamp(0, self.h);
        let x1 = (r.right - self.x).clamp(x0, self.w);
        let y1 = (r.bottom - self.y).clamp(y0, self.h);
        let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in y0..y1 {
            let row = &self.bgra[((y * self.w + x0) * 4) as usize..((y * self.w + x1) * 4) as usize];
            for px in row.chunks_exact(4) {
                out.extend_from_slice(&[px[2], px[1], px[0], 255]);
            }
        }
        image::RgbaImage::from_raw(w.max(1), h.max(1), if out.is_empty() { vec![0; 4] } else { out }).unwrap()
    }
}

pub fn virtual_screen() -> RECT {
    unsafe {
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        RECT { left: x, top: y, right: x + w, bottom: y + h }
    }
}

/// Bildschirminhalt eines Rechtecks lesen.
pub fn grab(r: RECT) -> Shot {
    let (w, h) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp.into());
        let _ = BitBlt(mem, 0, 0, w, h, Some(screen), r.left, r.top, SRCCOPY | CAPTUREBLT);
        SelectObject(mem, old);
        let mut bi = BITMAPINFO {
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
        GetDIBits(mem, bmp, 0, h as u32, Some(bgra.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
    }
    Shot { x: r.left, y: r.top, w, h, bgra }
}

pub fn monitors() -> Vec<RECT> {
    unsafe extern "system" fn cb(_: HMONITOR, _: HDC, r: *mut RECT, lp: LPARAM) -> BOOL {
        unsafe { (*(lp.0 as *mut Vec<RECT>)).push(*r) };
        BOOL(1)
    }
    let mut v: Vec<RECT> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

/// DPI-Faktor (1.0 = 96 dpi) des Monitors an einem Punkt.
pub fn scale_at(p: POINT) -> f32 {
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    unsafe {
        let m = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let (mut x, mut y) = (96u32, 96u32);
        if GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y).is_ok() {
            return x as f32 / 96.0;
        }
    }
    1.0
}

fn is_cloaked(h: HWND) -> bool {
    let mut c = 0u32;
    unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut c as *mut u32 as *mut _, 4).is_ok() && c != 0 }
}

/// Sichtbare Fenstergrenzen ohne unsichtbaren Schattenrand.
pub fn frame_bounds(h: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe {
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as *mut _, std::mem::size_of::<RECT>() as u32).is_err() {
            GetWindowRect(h, &mut r).ok()?;
        }
    }
    (r.right > r.left && r.bottom > r.top).then_some(r)
}

/// Ein Fenster, auf das die Auswahl einrasten kann.
#[derive(Clone, Copy)]
pub struct Win {
    pub hwnd: HWND,
    pub rect: RECT,
}

/// Sichtbare Hauptfenster in Z-Reihenfolge (oberstes zuerst).
pub fn windows(exclude: &[HWND]) -> Vec<Win> {
    struct Ctx<'a> {
        out: Vec<Win>,
        exclude: &'a [HWND],
    }
    unsafe extern "system" fn cb(h: HWND, lp: LPARAM) -> BOOL {
        let ctx = unsafe { &mut *(lp.0 as *mut Ctx) };
        unsafe {
            if ctx.exclude.contains(&h) || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || is_cloaked(h) {
                return BOOL(1);
            }
            let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            if ex & WS_EX_TRANSPARENT.0 != 0 {
                return BOOL(1);
            }
            let mut cls = [0u16; 64];
            let n = GetClassNameW(h, &mut cls);
            let class = String::from_utf16_lossy(&cls[..n.max(0) as usize]);
            if class == "Progman" || class == "WorkerW" {
                return BOOL(1);
            }
            if let Some(r) = frame_bounds(h) {
                if r.right - r.left > 8 && r.bottom - r.top > 8 {
                    ctx.out.push(Win { hwnd: h, rect: r });
                }
            }
        }
        BOOL(1)
    }
    let mut ctx = Ctx { out: Vec::new(), exclude };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut _ as isize));
    }
    ctx.out
}

/// Tiefstes sichtbares Unterfenster an einem Punkt (z. B. der Inhaltsbereich eines
/// Browsers) – nur, wenn es groß genug ist, um sinnvoll zu sein. Das Ergebnis wird
/// auf das Hauptfenster begrenzt (WinUI-Programme haben interne Eingabefenster,
/// die über das eigentliche Fenster hinausragen).
pub fn child_at(top: HWND, top_rect: RECT, p: POINT) -> Option<RECT> {
    unsafe {
        let mut cur = top;
        let mut best: Option<RECT> = None;
        for _ in 0..12 {
            let mut cp = p;
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(cur, &mut cp);
            let child = ChildWindowFromPointEx(cur, cp, CWP_SKIPINVISIBLE | CWP_SKIPTRANSPARENT | CWP_SKIPDISABLED);
            if child.is_invalid() || child == cur {
                break;
            }
            let mut r = RECT::default();
            if GetWindowRect(child, &mut r).is_ok() {
                let r = intersect(r, top_rect);
                let same = r == top_rect;
                if !same && r.right - r.left >= 80 && r.bottom - r.top >= 60 && contains(&r, p) {
                    best = Some(r);
                }
            }
            cur = child;
        }
        best
    }
}

pub fn contains(r: &RECT, p: POINT) -> bool {
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}

pub fn intersect(a: RECT, b: RECT) -> RECT {
    RECT { left: a.left.max(b.left), top: a.top.max(b.top), right: a.right.min(b.right), bottom: a.bottom.min(b.bottom) }
}
