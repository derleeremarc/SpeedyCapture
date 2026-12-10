//! macOS: Bildschirm abgreifen (ScreenCaptureKit), Fensterliste, Overlay über der Menüleiste,
//! Hintergrundprozess ohne Dock-Symbol, „Programm erneut öffnen“ aus dem Finder.

use super::grab::{Mon, Screens};
use block2::RcBlock;
use egui::{pos2, vec2, Rect};
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{AnyObject, Sel};
use objc2::{define_class, msg_send, sel, AllocAnyThread, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSEvent, NSEventMask, NSScreen, NSWindowCollectionBehavior};
use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFRetained, CFString, CGRect};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo, CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption,
    kCGNullWindowID, kCGWindowBounds, kCGWindowLayer, kCGWindowAlpha,
};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager, NSArray, NSDate, NSDefaultRunLoopMode, NSError, NSObject, NSString};
use objc2_screen_capture_kit::{SCContentFilter, SCDisplay, SCScreenshotManager, SCShareableContent, SCStreamConfiguration, SCWindow};
use std::sync::mpsc;
use std::sync::Mutex;
use std::time::Duration;

pub fn main_screen_scale() -> f32 {
    let Some(mtm) = MainThreadMarker::new() else { return 2.0 };
    NSScreen::mainScreen(mtm).map(|s| s.backingScaleFactor() as f32).unwrap_or(1.0)
}

/// Erste bevorzugte Sprache des Systems ist Deutsch
pub fn prefers_german() -> bool {
    autoreleasepool(|_| objc2_foundation::NSLocale::preferredLanguages().firstObject().map(|l| l.to_string().starts_with("de")).unwrap_or(false))
}

// ---------------------------------------------------------------------------
// Abgreifen

fn shareable_content() -> Result<Retained<SCShareableContent>, String> {
    let (tx, rx) = mpsc::channel::<Result<Retained<SCShareableContent>, String>>();
    let tx = Mutex::new(tx);
    let block = RcBlock::new(move |content: *mut SCShareableContent, err: *mut NSError| {
        let r = match unsafe { Retained::retain(content) } {
            Some(c) => Ok(c),
            None => Err(unsafe { Retained::retain(err) }.map(|e| e.localizedDescription().to_string()).unwrap_or_default()),
        };
        let _ = tx.lock().unwrap().send(r);
    });
    unsafe { SCShareableContent::getShareableContentWithCompletionHandler(&block) };
    rx.recv_timeout(Duration::from_secs(10)).map_err(|_| "ScreenCaptureKit antwortet nicht".to_string())?
}

/// CGImage → RGBA (Pixel)
fn to_rgba(img: &CGImage) -> Option<image::RgbaImage> {
    let (w, h) = (CGImage::width(Some(img)), CGImage::height(Some(img)));
    let mut buf = vec![0u8; w * h * 4];
    let space = CGColorSpace::new_device_rgb()?;
    let ctx: CFRetained<CGContext> = unsafe { CGBitmapContextCreate(buf.as_mut_ptr().cast(), w, h, 8, w * 4, Some(&space), CGImageAlphaInfo::PremultipliedLast.0) }?;
    CGContext::draw_image(Some(&ctx), CGRect::new(objc2_core_foundation::CGPoint::new(0.0, 0.0), objc2_core_foundation::CGSize::new(w as f64, h as f64)), Some(img));
    drop(ctx);
    image::RgbaImage::from_raw(w as u32, h as u32, buf)
}

fn capture_display(d: &SCDisplay) -> Result<(Rect, f32, image::RgbaImage), String> {
    let filter = unsafe { SCContentFilter::initWithDisplay_excludingWindows(SCContentFilter::alloc(), d, &NSArray::<SCWindow>::new()) };
    let frame = unsafe { d.frame() };
    let scale = unsafe { filter.pointPixelScale() }.max(1.0);
    let config = unsafe { SCStreamConfiguration::new() };
    unsafe {
        config.setWidth((frame.size.width * scale as f64).round() as usize);
        config.setHeight((frame.size.height * scale as f64).round() as usize);
        config.setShowsCursor(false);
    }
    let (tx, rx) = mpsc::channel::<Result<image::RgbaImage, String>>();
    let tx = Mutex::new(tx);
    let block = RcBlock::new(move |img: *mut CGImage, err: *mut NSError| {
        let r = if img.is_null() {
            Err(unsafe { Retained::retain(err) }.map(|e| e.localizedDescription().to_string()).unwrap_or_default())
        } else {
            to_rgba(unsafe { &*img }).ok_or_else(|| "Bild".to_string())
        };
        let _ = tx.lock().unwrap().send(r);
    });
    unsafe { SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(&filter, &config, Some(&block)) };
    let img = rx.recv_timeout(Duration::from_secs(10)).map_err(|_| "ScreenCaptureKit antwortet nicht".to_string())??;
    let rect = Rect::from_min_size(pos2(frame.origin.x as f32, frame.origin.y as f32), vec2(frame.size.width as f32, frame.size.height as f32));
    let scale = img.width() as f32 / rect.width().max(1.0);
    Ok((rect, scale, img))
}

/// Sichtbare Fenster (Ebene 0, also normale Programmfenster), vorderstes zuerst.
/// Die Grenzen sind ohne Berechtigung verfügbar; eigene Fenster gibt es zu dem Zeitpunkt noch nicht.
fn windows() -> Vec<Rect> {
    let opts = CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let Some(list) = CGWindowListCopyWindowInfo(opts, kCGNullWindowID) else { return Vec::new() };
    let list: CFRetained<CFArray<CFDictionary<CFString, objc2_core_foundation::CFType>>> = unsafe { CFRetained::cast_unchecked(list) };
    let mut out = Vec::new();
    for i in 0..list.len() {
        let Some(d) = list.get(i) else { continue };
        let num = |k: &CFString| d.get(k).and_then(|v| v.downcast::<CFNumber>().ok()).and_then(|n| n.as_f64());
        if num(unsafe { kCGWindowLayer }).unwrap_or(1.0) != 0.0 || num(unsafe { kCGWindowAlpha }).unwrap_or(1.0) < 0.05 {
            continue;
        }
        let Some(b) = d.get(unsafe { kCGWindowBounds }).and_then(|v| v.downcast::<CFDictionary>().ok()) else { continue };
        let mut r = CGRect::default();
        if unsafe { CGRectMakeWithDictionaryRepresentation(Some(&b), &mut r) } && r.size.width > 4.0 && r.size.height > 4.0 {
            out.push(Rect::from_min_size(pos2(r.origin.x as f32, r.origin.y as f32), vec2(r.size.width as f32, r.size.height as f32)));
        }
    }
    out
}

pub fn grab() -> Result<Screens, String> {
    autoreleasepool(|_| {
        let content = shareable_content()?;
        let displays = unsafe { content.displays() };
        let mut mons = Vec::new();
        for d in displays.iter() {
            let (rect, scale, img) = capture_display(&d)?;
            mons.push(Mon { rect, scale, img });
        }
        // Hauptbildschirm (Menüleiste) zuerst: dort entsteht das erste Fenster
        mons.sort_by_key(|m| (m.rect.min.x != 0.0 || m.rect.min.y != 0.0) as u8);
        let pointer = {
            let p = NSEvent::mouseLocation();
            let primary_h = mons.first().map(|m| m.rect.height() as f64).unwrap_or(0.0);
            Some(pos2(p.x as f32, (primary_h - p.y) as f32))
        };
        Ok(Screens { mons, wins: windows(), pointer, wayland: false })
    })
}

/// Fehlende Berechtigung „Bildschirmaufnahme“: erklären und die Systemeinstellungen öffnen.
pub fn explain_capture_error(e: &str) {
    use crate::i18n::t;
    let go = rfd::MessageDialog::new()
        .set_title("SpeedyCapture")
        .set_level(rfd::MessageLevel::Info)
        .set_description(format!(
            "{}\n\n({e})",
            t(
                "SpeedyCapture braucht die Berechtigung „Bildschirmaufnahme“. Bitte in den Systemeinstellungen unter „Datenschutz & Sicherheit“ → „Bildschirm- & Systemaudioaufnahme“ SpeedyCapture einschalten und danach SpeedyCapture neu starten.",
                "SpeedyCapture needs the “Screen Recording” permission. Please turn on SpeedyCapture in System Settings under “Privacy & Security” → “Screen & System Audio Recording”, then restart SpeedyCapture."
            )
        ))
        .set_buttons(rfd::MessageButtons::OkCancelCustom(t("Einstellungen öffnen", "Open Settings").into(), t("Abbrechen", "Cancel").into()))
        .show();
    if matches!(go, rfd::MessageDialogResult::Custom(ref s) if s != crate::i18n::t("Abbrechen", "Cancel")) || matches!(go, rfd::MessageDialogResult::Ok) {
        let _ = std::process::Command::new("open").arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture").spawn();
    }
}

// ---------------------------------------------------------------------------
// Prozesse

/// Auswahl: kein Dock-Symbol
pub fn overlay_process_setup() {
    if let Some(mtm) = MainThreadMarker::new() {
        NSApplication::sharedApplication(mtm).setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    }
}

/// Editor: normales Programm mit Dock-Symbol (Standard)
pub fn editor_process_setup() {}

/// Overlay-Fenster über Menüleiste und Dock heben, auf allen Spaces zeigen, Tastatur übernehmen.
pub fn raise_overlay_windows() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    for w in app.windows().iter() {
        // NSScreenSaverWindowLevel = 1000
        w.setLevel(1000);
        w.setCollectionBehavior(NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary | NSWindowCollectionBehavior::Stationary);
        w.setHasShadow(false);
    }
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    if let Some(w) = app.windows().firstObject() {
        w.makeKeyAndOrderFront(None);
    }
}

// ---------------------------------------------------------------------------
// Hintergrundprozess

static REOPEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// „Programm öffnen“, während es schon läuft (Finder, Dock, Launchpad): Editor zeigen
pub fn take_reopen() -> Vec<String> {
    std::mem::take(&mut *REOPEN.lock().unwrap())
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SpeedyCaptureReopenHandler"]
    struct ReopenHandler;

    impl ReopenHandler {
        #[unsafe(method(handleReopen:withReply:))]
        fn handle_reopen(&self, _event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
            REOPEN.lock().unwrap().push("show".into());
        }
    }
);

impl ReopenHandler {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

/// Hintergrundprozess: NSApplication ohne Dock-Symbol, „Erneut öffnen“ abfangen.
pub fn daemon_setup() -> MainThreadMarker {
    let mtm = MainThreadMarker::new().expect("Hintergrundprozess muss im Hauptthread laufen");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    app.finishLaunching();
    let handler = ReopenHandler::new(mtm);
    let sel: Sel = sel!(handleReopen:withReply:);
    // kCoreEventClass 'aevt', kAEReopenApplication 'rapp'
    let class = u32::from_be_bytes(*b"aevt");
    let id = u32::from_be_bytes(*b"rapp");
    unsafe {
        NSAppleEventManager::sharedAppleEventManager().setEventHandler_andSelector_forEventClass_andEventID(&handler as &AnyObject, sel, class, id);
    }
    std::mem::forget(handler);
    mtm
}

/// Ereignisse (Menüleiste, Kürzel) verarbeiten, höchstens `secs` warten
pub fn pump_events(mtm: MainThreadMarker, secs: f64) {
    let app = NSApplication::sharedApplication(mtm);
    autoreleasepool(|_| {
        let until = NSDate::dateWithTimeIntervalSinceNow(secs);
        while let Some(ev) = unsafe { app.nextEventMatchingMask_untilDate_inMode_dequeue(NSEventMask::Any, Some(&until), NSDefaultRunLoopMode, true) } {
            app.sendEvent(&ev);
            if NSDate::now().timeIntervalSinceDate(&until) > 0.0 {
                break;
            }
        }
    });
}

#[allow(dead_code)]
fn _unused(_: &NSString, _: &Retained<NSObject>) {}
