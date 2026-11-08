//! Videoaufnahme eines Bildschirmbereichs als MP4 (H.264) über Windows Media
//! Foundation – ohne zusätzliche Software.
//!
//! Ablauf: Countdown (im Bereich groß angezeigt), dann nimmt ein eigener Thread den
//! Bereich ~30-mal pro Sekunde samt Mauszeiger auf und kodiert ihn. Ein kleines
//! Bedienfeld zeigt die Zeit und hat „Stopp“ und „Abbrechen“; erneutes Drücken des
//! Video-Kürzels stoppt ebenfalls. Rahmen und Bedienfeld sind von der Aufnahme
//! ausgenommen. Enter/Esc werden bewusst nicht abgefangen: Während der Aufnahme
//! soll man im aufgenommenen Programm normal arbeiten können.

use crate::capture;
use crate::i18n::t;
use crate::overlay::{self, accent, draw_text, fill, font, rgb, round_rect, Canvas};
use crate::scroll::pump;
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

const FPS: u32 = 30;

/// Läuft gerade eine Videoaufnahme (inkl. Countdown)?
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Aufnahme beenden (true) – gesetzt vom Kürzel oder vom Bedienfeld
static STOP: AtomicBool = AtomicBool::new(false);

pub fn is_active() -> bool {
    ACTIVE.load(Ordering::SeqCst)
}

/// Laufende Aufnahme beenden und speichern.
pub fn request_stop() {
    STOP.store(true, Ordering::SeqCst);
}

// ---------------------------------------------------------------------------
// Bedienfeld und Rahmen

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Countdown(u32),
    Recording,
    Saving,
}

struct Ui {
    panel: HWND,
    frame: HWND,
    phase: Phase,
    /// Bisherige Aufnahmedauer in ms
    elapsed: u64,
    cancel: bool,
    btns: [RECT; 2],
    hover: Option<usize>,
    scale: f32,
}

thread_local! {
    static UI: Cell<*mut Ui> = const { Cell::new(std::ptr::null_mut()) };
}

fn with<R>(f: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    let p = UI.with(|c| c.get());
    if p.is_null() {
        None
    } else {
        Some(f(unsafe { &mut *p }))
    }
}

fn redraw() {
    with(|u| unsafe {
        let _ = InvalidateRect(Some(u.panel), None, false);
        let _ = InvalidateRect(Some(u.frame), None, false);
    });
}

fn fmt_time(ms: u64) -> String {
    let s = ms / 1000;
    format!("{:02}:{:02}", s / 60, s % 60)
}

unsafe extern "system" fn frame_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let (th, phase, s) = with(|u| ((3.0 * u.scale).round() as i32, u.phase, u.scale)).unwrap_or((3, Phase::Recording, 1.0));
            let col = if phase == Phase::Recording { rgb(229, 57, 53) } else { accent() };
            fill(dc, rc, col);
            let inner = RECT { left: th, top: th, right: rc.right - th, bottom: rc.bottom - th };
            fill(dc, inner, rgb(255, 0, 255));
            // Countdown groß in der Mitte (nur Rahmenfenster – nicht in der Aufnahme)
            if let Phase::Countdown(n) = phase {
                let d = ((120.0 * s) as i32).min((rc.right.min(rc.bottom)) - 4 * th).max(24);
                let cx = rc.right / 2;
                let cy = rc.bottom / 2;
                let r = RECT { left: cx - d / 2, top: cy - d / 2, right: cx + d / 2, bottom: cy + d / 2 };
                round_rect(dc, r, d, rgb(24, 26, 30), None);
                let f = font((d as f32 * 0.55) as i32, 700, w!("Segoe UI"));
                draw_text(dc, f, &n.to_string(), r, rgb(255, 255, 255), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                let _ = DeleteObject(f.into());
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        },
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

fn paint_panel(u: &mut Ui, dc: HDC, rc: RECT) {
    let s = u.scale;
    let back = Canvas::new(rc.right, rc.bottom, None);
    let b = back.dc;
    fill(b, rc, rgb(255, 255, 255));
    round_rect(b, rc, (16.0 * s) as i32, rgb(255, 255, 255), Some(rgb(205, 208, 214)));
    let ft = font((14.0 * s) as i32, 600, w!("Segoe UI"));
    let fb = font((14.0 * s) as i32, 600, w!("Segoe UI"));
    let fi = font((16.0 * s) as i32, 400, overlay::icon_face());
    let pad = (14.0 * s) as i32;
    let dot = RECT { left: pad, top: rc.bottom / 2 - (6.0 * s) as i32, right: pad + (12.0 * s) as i32, bottom: rc.bottom / 2 + (6.0 * s) as i32 };
    let (dot_col, status) = match u.phase {
        Phase::Countdown(n) => (accent(), format!("{} {n} …", t("Aufnahme startet in", "Recording starts in"))),
        Phase::Recording => (rgb(229, 57, 53), format!("{}  {}", t("Aufnahme", "Recording"), fmt_time(u.elapsed))),
        Phase::Saving => (accent(), t("Video wird gespeichert …", "Saving video …").to_string()),
    };
    round_rect(b, dot, (12.0 * s) as i32, dot_col, None);
    let bw = (96.0 * s) as i32;
    let bh = (34.0 * s) as i32;
    let gap = (6.0 * s) as i32;
    let cancel = RECT { left: rc.right - pad + (6.0 * s) as i32 - bh, top: (rc.bottom - bh) / 2, right: rc.right - pad + (6.0 * s) as i32, bottom: (rc.bottom + bh) / 2 };
    let stop = RECT { left: cancel.left - gap - bw, top: cancel.top, right: cancel.left - gap, bottom: cancel.bottom };
    u.btns = [stop, cancel];
    let tr = RECT { left: dot.right + (10.0 * s) as i32, top: 0, right: stop.left - gap, bottom: rc.bottom };
    draw_text(b, ft, &status, tr, rgb(35, 38, 43), DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    if u.phase != Phase::Saving {
        let hs = u.hover == Some(0);
        round_rect(b, stop, (10.0 * s) as i32, if hs { rgb(183, 28, 28) } else { rgb(229, 57, 53) }, None);
        let ir = RECT { left: stop.left + (12.0 * s) as i32, top: stop.top, right: stop.left + (30.0 * s) as i32, bottom: stop.bottom };
        draw_text(b, fi, "\u{E71A}", ir, rgb(255, 255, 255), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        let lr = RECT { left: ir.right + (4.0 * s) as i32, top: stop.top, right: stop.right, bottom: stop.bottom };
        draw_text(b, fb, t("Stopp", "Stop"), lr, rgb(255, 255, 255), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        let hc = u.hover == Some(1);
        round_rect(b, cancel, (10.0 * s) as i32, if hc { rgb(251, 233, 233) } else { rgb(255, 255, 255) }, None);
        draw_text(b, fi, "\u{E711}", cancel, if hc { rgb(198, 40, 40) } else { rgb(35, 38, 43) }, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    }
    unsafe {
        let _ = BitBlt(dc, 0, 0, rc.right, rc.bottom, Some(b), 0, 0, SRCCOPY);
        for f in [ft, fb, fi] {
            let _ = DeleteObject(f.into());
        }
    }
}

unsafe extern "system" fn panel_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let pt = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
    let r = with(|u| match msg {
        WM_PAINT => unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            paint_panel(u, dc, rc);
            let _ = EndPaint(hwnd, &ps);
            Some(LRESULT(0))
        },
        WM_ERASEBKGND => Some(LRESULT(1)),
        WM_MOUSEACTIVATE => Some(LRESULT(MA_NOACTIVATE as isize)),
        WM_MOUSEMOVE => {
            let h = u.btns.iter().position(|b| capture::contains(b, pt));
            if h != u.hover {
                u.hover = h;
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                    use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
                    let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut tme);
                }
            }
            Some(LRESULT(0))
        }
        0x02A3 /* WM_MOUSELEAVE */ => {
            u.hover = None;
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            Some(LRESULT(0))
        }
        WM_LBUTTONUP => {
            match u.btns.iter().position(|b| capture::contains(b, pt)) {
                Some(0) => STOP.store(true, Ordering::SeqCst),
                Some(1) => {
                    u.cancel = true;
                    STOP.store(true, Ordering::SeqCst);
                }
                _ => {}
            }
            Some(LRESULT(0))
        }
        _ => None,
    })
    .flatten();
    r.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wp, lp) })
}

// ---------------------------------------------------------------------------
// Aufnahme und Kodierung

/// Ausgabegröße: gerade Maße (H.264), höchstens 4096 × 2304
fn out_size(w: i32, h: i32) -> (i32, i32) {
    let s = (4096.0 / w as f32).min(2304.0 / h as f32).min(1.0);
    let ow = ((w as f32 * s) as i32 & !1).max(64);
    let oh = ((h as f32 * s) as i32 & !1).max(64);
    (ow, oh)
}

struct Encoder {
    writer: IMFSinkWriter,
    stream: u32,
    w: i32,
    h: i32,
}

impl Encoder {
    fn new(path: &Path, w: i32, h: i32) -> windows::core::Result<Encoder> {
        unsafe {
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 2)?;
            let attrs = attrs.unwrap();
            attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            attrs.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path.as_os_str()), None, &attrs)?;

            let size = ((w as u64) << 32) | h as u64;
            let rate = ((FPS as u64) << 32) | 1;
            let aspect = (1u64 << 32) | 1;
            let bitrate = ((w as f64 * h as f64 * FPS as f64 * 0.12) as u32).clamp(2_000_000, 40_000_000);

            let out = MFCreateMediaType()?;
            out.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            out.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
            out.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
            out.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            out.SetUINT64(&MF_MT_FRAME_SIZE, size)?;
            out.SetUINT64(&MF_MT_FRAME_RATE, rate)?;
            out.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, aspect)?;
            let stream = writer.AddStream(&out)?;

            let inp = MFCreateMediaType()?;
            inp.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            inp.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            inp.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            inp.SetUINT64(&MF_MT_FRAME_SIZE, size)?;
            inp.SetUINT64(&MF_MT_FRAME_RATE, rate)?;
            inp.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, aspect)?;
            // positive Zeilenlänge: Zeilen von oben nach unten (wie unser DIB)
            inp.SetUINT32(&MF_MT_DEFAULT_STRIDE, (w * 4) as u32)?;
            writer.SetInputMediaType(stream, &inp, None)?;
            writer.BeginWriting()?;
            Ok(Encoder { writer, stream, w, h })
        }
    }

    /// Bild schreiben; `t` und `dur` in 100-ns-Einheiten
    fn write(&self, bgra: &[u8], t: i64, dur: i64) -> windows::core::Result<()> {
        unsafe {
            let len = (self.w * self.h * 4) as u32;
            let buf = MFCreateMemoryBuffer(len)?;
            let mut p: *mut u8 = std::ptr::null_mut();
            buf.Lock(&mut p, None, None)?;
            std::ptr::copy_nonoverlapping(bgra.as_ptr(), p, len as usize);
            buf.Unlock()?;
            buf.SetCurrentLength(len)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buf)?;
            sample.SetSampleTime(t)?;
            sample.SetSampleDuration(dur)?;
            self.writer.WriteSample(self.stream, &sample)
        }
    }

    fn finish(self) -> windows::core::Result<()> {
        unsafe { self.writer.Finalize() }
    }
}

/// Bildschirmbereich samt Mauszeiger in ein festes DIB lesen.
struct Grabber {
    src: RECT,
    canvas: Canvas,
    bits: *mut u8,
    w: i32,
    h: i32,
}

impl Grabber {
    fn new(src: RECT, w: i32, h: i32) -> Grabber {
        let canvas = Canvas::new(w, h, None);
        // Zeiger auf die Pixel des DIB
        let bits = unsafe {
            let bmp = GetCurrentObject(canvas.dc, OBJ_BITMAP);
            let mut ds = DIBSECTION::default();
            GetObjectW(bmp, std::mem::size_of::<DIBSECTION>() as i32, Some(&mut ds as *mut _ as *mut _));
            ds.dsBm.bmBits as *mut u8
        };
        Grabber { src, canvas, bits, w, h }
    }

    fn grab(&self) -> &[u8] {
        let (sw, sh) = (self.src.right - self.src.left, self.src.bottom - self.src.top);
        unsafe {
            let screen = GetDC(None);
            if sw == self.w && sh == self.h {
                let _ = BitBlt(self.canvas.dc, 0, 0, self.w, self.h, Some(screen), self.src.left, self.src.top, SRCCOPY | CAPTUREBLT);
            } else {
                SetStretchBltMode(self.canvas.dc, HALFTONE);
                let _ = StretchBlt(self.canvas.dc, 0, 0, self.w, self.h, Some(screen), self.src.left, self.src.top, sw, sh, SRCCOPY | CAPTUREBLT);
            }
            ReleaseDC(None, screen);
            // Mauszeiger einzeichnen
            let mut ci = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
            if GetCursorInfo(&mut ci).is_ok() && ci.flags.0 & CURSOR_SHOWING.0 != 0 && !ci.hCursor.is_invalid() {
                let mut ii = ICONINFO::default();
                if GetIconInfo(HICON(ci.hCursor.0), &mut ii).is_ok() {
                    let fx = self.w as f32 / sw as f32;
                    let fy = self.h as f32 / sh as f32;
                    let x = ((ci.ptScreenPos.x - self.src.left) as f32 * fx) as i32 - ii.xHotspot as i32;
                    let y = ((ci.ptScreenPos.y - self.src.top) as f32 * fy) as i32 - ii.yHotspot as i32;
                    let _ = DrawIconEx(self.canvas.dc, x, y, HICON(ci.hCursor.0), 0, 0, 0, None, DI_NORMAL);
                    if !ii.hbmMask.is_invalid() {
                        let _ = DeleteObject(ii.hbmMask.into());
                    }
                    if !ii.hbmColor.is_invalid() {
                        let _ = DeleteObject(ii.hbmColor.into());
                    }
                }
            }
            let _ = GdiFlush();
            std::slice::from_raw_parts(self.bits, (self.w * self.h * 4) as usize)
        }
    }
}

/// Aufnahme-Thread: bis STOP gesetzt ist, Bilder aufnehmen und kodieren.
fn record(src: RECT, path: PathBuf, elapsed: Arc<AtomicU64>) -> Result<(), String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|e| e.to_string())?;
    }
    let (w, h) = out_size(src.right - src.left, src.bottom - src.top);
    let res = (|| {
        let enc = Encoder::new(&path, w, h).map_err(|e| e.message())?;
        let grab = Grabber::new(src, w, h);
        let frame = Duration::from_secs_f64(1.0 / FPS as f64);
        let start = Instant::now();
        let mut next = start;
        let mut last_t: i64 = -1;
        while !STOP.load(Ordering::SeqCst) {
            let now = Instant::now();
            if now < next {
                std::thread::sleep(next - now);
            }
            let t = (start.elapsed().as_nanos() / 100) as i64;
            // Zeitstempel streng steigend halten
            let t = t.max(last_t + 1);
            let px = grab.grab();
            enc.write(px, t, 10_000_000 / FPS as i64).map_err(|e| e.message())?;
            last_t = t;
            elapsed.store(start.elapsed().as_millis() as u64, Ordering::SeqCst);
            next += frame;
            // hinterher? Nicht nachholen, sondern weiter im Takt
            if Instant::now() > next + frame {
                next = Instant::now();
            }
        }
        enc.finish().map_err(|e| e.message())
    })();
    unsafe {
        let _ = MFShutdown();
        CoUninitialize();
    }
    res
}

/// Video des Bereichs `r` aufnehmen. Gibt den Pfad der MP4 zurück (None bei Abbruch).
pub fn run(r: RECT, countdown: u32, dir: &Path) -> Result<Option<PathBuf>, String> {
    // H.264: gerade Größe; den Bereich entsprechend verkleinern
    let r = RECT { left: r.left, top: r.top, right: r.left + ((r.right - r.left) & !1).max(64), bottom: r.top + ((r.bottom - r.top) & !1).max(64) };
    ACTIVE.store(true, Ordering::SeqCst);
    STOP.store(false, Ordering::SeqCst);
    let result = run_inner(r, countdown, dir);
    ACTIVE.store(false, Ordering::SeqCst);
    STOP.store(false, Ordering::SeqCst);
    result
}

fn run_inner(r: RECT, countdown: u32, dir: &Path) -> Result<Option<PathBuf>, String> {
    let s = capture::scale_at(POINT { x: (r.left + r.right) / 2, y: r.bottom });
    let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
    let mut ui = Box::new(Ui {
        panel: HWND::default(),
        frame: HWND::default(),
        phase: if countdown > 0 { Phase::Countdown(countdown) } else { Phase::Recording },
        elapsed: 0,
        cancel: false,
        btns: [RECT::default(); 2],
        hover: None,
        scale: s,
    });
    UI.with(|c| c.set(&mut *ui as *mut Ui));

    unsafe {
        let fc = w!("SpeedyCapture.VideoFrame");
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
        ui.frame = frame;

        let pc = w!("SpeedyCapture.VideoPanel");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(panel_proc),
            hInstance: hinst.into(),
            lpszClassName: pc,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        });
        let (pw, ph) = ((380.0 * s) as i32, (52.0 * s) as i32);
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
        let panel = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, pc, w!("SpeedyCapture"), WS_POPUP, px, py, pw, ph, None, None, Some(hinst.into()), None)
            .unwrap_or_default();
        let rgn = CreateRoundRectRgn(0, 0, pw + 1, ph + 1, (16.0 * s) as i32, (16.0 * s) as i32);
        SetWindowRgn(panel, Some(rgn), false);
        let _ = SetWindowDisplayAffinity(panel, WDA_EXCLUDEFROMCAPTURE);
        ui.panel = panel;
        let _ = ShowWindow(frame, SW_SHOWNOACTIVATE);
        let _ = ShowWindow(panel, SW_SHOWNOACTIVATE);
    }

    let cleanup = |ui: &Ui| unsafe {
        let _ = DestroyWindow(ui.panel);
        let _ = DestroyWindow(ui.frame);
        UI.with(|c| c.set(std::ptr::null_mut()));
    };

    // Countdown (abbrechbar)
    let mut n = countdown;
    while n > 0 {
        ui.phase = Phase::Countdown(n);
        redraw();
        let end = Instant::now() + Duration::from_secs(1);
        while Instant::now() < end && !STOP.load(Ordering::SeqCst) {
            pump(50);
        }
        if STOP.load(Ordering::SeqCst) {
            // Stopp/Abbrechen/Kürzel während des Countdowns: nichts aufnehmen
            cleanup(&ui);
            return Ok(None);
        }
        n -= 1;
    }
    ui.phase = Phase::Recording;
    redraw();
    pump(60); // Countdown-Ziffer verschwinden lassen

    let _ = std::fs::create_dir_all(dir);
    let (y, mo, d, h, mi, sec, _) = crate::winsys::local_time();
    let stem = format!("Video {y:04}-{mo:02}-{d:02} {h:02}{mi:02}{sec:02}");
    let path = crate::export::unique_path(dir, &stem, "mp4");
    let elapsed = Arc::new(AtomicU64::new(0));
    let worker = {
        let (path, elapsed) = (path.clone(), elapsed.clone());
        std::thread::Builder::new().name("SpeedyCapture-Video".into()).spawn(move || record(r, path, elapsed)).map_err(|e| e.to_string())?
    };
    let mut last_sec = u64::MAX;
    while !worker.is_finished() {
        pump(100);
        let ms = elapsed.load(Ordering::SeqCst);
        if ms / 1000 != last_sec {
            last_sec = ms / 1000;
            ui.elapsed = ms;
            redraw();
        }
        if STOP.load(Ordering::SeqCst) && ui.phase == Phase::Recording {
            ui.phase = Phase::Saving;
            redraw();
        }
    }
    let res = worker.join().unwrap_or_else(|_| Err("Aufnahme-Thread abgebrochen".into()));
    let cancelled = ui.cancel;
    cleanup(&ui);
    match res {
        Ok(()) if cancelled => {
            let _ = std::fs::remove_file(&path);
            Ok(None)
        }
        Ok(()) => Ok(Some(path)),
        Err(e) => {
            let _ = std::fs::remove_file(&path);
            Err(format!("{}\n\n{e}", t("Das Video konnte nicht aufgenommen werden.", "The video could not be recorded.")))
        }
    }
}

/// Videoordner: Videos\SpeedyCapture
pub fn default_dir() -> PathBuf {
    use windows::Win32::UI::Shell::{FOLDERID_Videos, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    unsafe {
        if let Ok(p) = SHGetKnownFolderPath(&FOLDERID_Videos, KF_FLAG_DEFAULT, None) {
            let s = p.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
            if !s.is_empty() {
                return PathBuf::from(s).join("SpeedyCapture");
            }
        }
    }
    std::env::var_os("USERPROFILE").map(|u| PathBuf::from(u).join("Videos").join("SpeedyCapture")).unwrap_or_else(std::env::temp_dir)
}

/// Datei in die Zwischenablage legen (wie „Kopieren“ im Explorer), damit man das
/// Video direkt in Chats oder Mails einfügen kann.
pub fn copy_file_to_clipboard(path: &Path) -> bool {
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT};
    use windows::Win32::UI::Shell::DROPFILES;
    const CF_HDROP: u32 = 15;
    let wide: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().chain([0, 0]).collect();
    let header = std::mem::size_of::<DROPFILES>();
    let size = header + wide.len() * 2;
    unsafe {
        let Ok(h) = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, size) else { return false };
        let p = GlobalLock(h) as *mut u8;
        if p.is_null() {
            return false;
        }
        let df = p as *mut DROPFILES;
        (*df).pFiles = header as u32;
        (*df).fWide = true.into();
        std::ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, p.add(header), wide.len() * 2);
        let _ = GlobalUnlock(h);
        if OpenClipboard(None).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let ok = SetClipboardData(CF_HDROP, Some(HANDLE(h.0))).is_ok();
        let _ = CloseClipboard();
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Kodiert 2 s synthetische Bilder (wanderndes Quadrat) als MP4 – ohne Bildschirm.
    #[test]
    fn encodes_mp4() {
        let dir = std::env::temp_dir().join("speedycapture-test");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("test.mp4");
        let _ = std::fs::remove_file(&path);
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap();
        }
        let (w, h) = out_size(641, 361); // ungerade -> 640 × 360
        assert_eq!((w, h), (640, 360));
        let enc = Encoder::new(&path, w, h).expect("Encoder");
        let mut px = vec![0u8; (w * h * 4) as usize];
        for i in 0..(2 * FPS as i64) {
            for (k, p) in px.chunks_exact_mut(4).enumerate() {
                let (x, y) = ((k as i32) % w, (k as i32) / w);
                let inside = (x - (i as i32 * 8) % w).abs() < 40 && (y - h / 2).abs() < 40;
                p.copy_from_slice(if inside { &[40, 60, 230, 255] } else { &[245, 240, 235, 255] });
            }
            enc.write(&px, i * 10_000_000 / FPS as i64, 10_000_000 / FPS as i64).expect("Bild schreiben");
        }
        enc.finish().expect("Finalize");
        unsafe {
            let _ = MFShutdown();
        }
        let len = std::fs::metadata(&path).unwrap().len();
        assert!(len > 5_000, "MP4 zu klein: {len} Bytes");
    }
}
