//! Editor: zeigt eine Aufnahme mit Anmerkungen, unten die letzten Screenshots.
//!
//! Das Fenster wird beim Schließen nur ausgeblendet; SpeedyCapture läuft im
//! Hintergrund weiter (Tray + Tastenkürzel).

mod ui;

use crate::events::{self, Event};
use crate::i18n::{self, t, Lang};
use crate::items::{self, norm, Item, Kind, P, R};
use crate::settings::{self, Settings};
use crate::{export, history, hook, render, tray, winsys};
use egui::{pos2, vec2, Color32, ColorImage, Key, Pos2, Rect, Sense, Stroke, TextureHandle, TextureOptions, Ui, Vec2};
use image::RgbaImage;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use ui::*;

const MAX_UNDO: usize = 60;
const TILE: u32 = 4096;
const MIN_ZOOM: f32 = 0.05;
const MAX_ZOOM: f32 = 8.0;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Tool {
    Select,
    Marker,
    Pen,
    Text,
    Callout,
    Arrow,
    Rect,
    Ellipse,
    Cover,
    Blur,
}

impl Tool {
    fn hint(self) -> &'static str {
        match self {
            Tool::Select => t("Klicken wählt eine Anmerkung, Ziehen verschiebt sie. Entf löscht. Auf freier Fläche ziehen verschiebt die Ansicht.", "Click selects an annotation, drag moves it. Del deletes. Drag on empty space to pan."),
            Tool::Marker => t("Ziehen markiert farbig. Umschalt: gerade Linie.", "Drag to highlight. Shift: straight line."),
            Tool::Pen => t("Freihand zeichnen. Umschalt: gerade Linie.", "Draw freehand. Shift: straight line."),
            Tool::Text => t("Klicken setzt ein Textfeld. Strg+Enter oder Esc beendet die Eingabe.", "Click to place a text box. Ctrl+Enter or Esc finishes typing."),
            Tool::Callout => t(
                "Hinweis: an der Stelle drücken, auf die der Pfeil zeigen soll, und zur Box ziehen – dann tippen. Die Spitze lässt sich danach am Griff verschieben.",
                "Callout: press where the arrow should point and drag to the box – then type. Move the tip later by its handle.",
            ),
            Tool::Arrow => t("Ziehen zeichnet einen Pfeil. Umschalt: in 15°-Schritten.", "Drag to draw an arrow. Shift: 15° steps."),
            Tool::Rect => t("Ziehen zeichnet eine Box. Umschalt: Quadrat.", "Drag to draw a box. Shift: square."),
            Tool::Ellipse => t("Ziehen zeichnet eine runde Box. Umschalt: Kreis.", "Drag to draw a round box. Shift: circle."),
            Tool::Cover => t("Ziehen überdeckt einen Bereich deckend.", "Drag to cover an area."),
            Tool::Blur => t("Ziehen zeichnet einen Bereich weich (z. B. für vertrauliche Daten).", "Drag to blur an area (e.g. for confidential data)."),
        }
    }
}

struct Tile {
    tex: TextureHandle,
    /// Bereich in Bildpixeln
    rect: Rect,
}

/// Vorschau-Textur eines Elements (Text, Weichzeichnung)
struct ItemTex {
    key: u64,
    tex: TextureHandle,
    /// Bereich in Bildpixeln
    rect: Rect,
}

pub struct Doc {
    /// ID im Verlauf (None: von außen geöffnete Datei)
    id: Option<String>,
    name: String,
    base: Arc<RgbaImage>,
    tiles: Vec<Tile>,
    items: Vec<Item>,
    tex: HashMap<u64, ItemTex>,
    /// Anmerkungen seit dem letzten Sichern geändert
    changed: bool,
    changed_at: f64,
    saved_path: Option<PathBuf>,
}

#[derive(Clone)]
enum Drag {
    None,
    /// Neues Element wird gezeichnet
    Draw(Item),
    /// Element verschieben (letzte Position in Bildpixeln)
    Move { id: u64, last: Pos2, moved: bool },
    /// Griff ziehen: 0–3 Ecken (lo, ro, ru, lu), 10/11 Pfeilenden
    Handle { id: u64, which: u8 },
    Pan,
    /// Bildlaufleiste ziehen
    Scrollbar { vertical: bool },
}

pub struct App {
    s: Settings,
    hwnd: isize,
    visible: bool,
    first_frame: bool,
    start_hidden: bool,
    /// Für eine Aufnahme aus dem Editor heraus ausgeblendet
    hidden_for_capture: bool,
    logo: Option<TextureHandle>,
    history: Vec<String>,
    thumbs: HashMap<String, Option<TextureHandle>>,
    doc: Option<Doc>,
    tool: Tool,
    zoom: f32,
    fit: bool,
    /// Bildlauf in Punkten (linke obere Ecke des sichtbaren Ausschnitts)
    pan: Vec2,
    undo: Vec<Vec<Item>>,
    redo: Vec<Vec<Item>>,
    drag: Drag,
    selected: Option<u64>,
    editing: Option<u64>,
    edit_focus: bool,
    status: String,
    error: Option<String>,
    settings_open: bool,
    about_open: bool,
    recording: Option<u8>,
    autostart: bool,
    snip_key: bool,
    quitting: bool,
    pending_files: Vec<PathBuf>,
    space_down: bool,
    canvas_rect: Rect,
    /// Werkzeugleiste: gemessene Breite der linken Gruppe je (Stufe, Werkzeug)
    tb_need: HashMap<(u8, Tool), f32>,
    /// Größenregler neben dem Zahlenfeld zeigen (je nach Platz)
    tb_sliders: bool,
    /// War noch nie sichtbar (Start im Hintergrund): beim ersten Zeigen Größe prüfen
    never_shown: bool,
    size_check: bool,
    /// Element-ID, für die während der laufenden Zieh-Bewegung (Regler) schon ein Rückgängig-Schritt angelegt ist
    option_undo: Option<u64>,
}

fn color32(c: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

fn to_color_image(img: &RgbaImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw())
}

fn hash_of<T: std::hash::Hash>(v: &T) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_sq();
    if len2 < 1e-6 {
        return (p - a).length();
    }
    let tt = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    (p - (a + ab * tt)).length()
}

fn pp(p: P) -> Pos2 {
    pos2(p[0], p[1])
}

fn rect_of(r: R) -> Rect {
    let r = norm(r);
    Rect::from_min_max(pos2(r[0], r[1]), pos2(r[2], r[3]))
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, start_hidden: bool, files: Vec<PathBuf>) -> Self {
        let ctx = &cc.egui_ctx;
        events::set_context(ctx);
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        setup_fonts(ctx);
        setup_style(ctx);
        let hwnd = {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            match cc.window_handle().map(|h| h.as_raw()) {
                Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
                _ => 0,
            }
        };
        // Sonst erreicht der Tastatur-Hook nichts, solange der Editor den Fokus hat
        winsys::drop_raw_keyboard();
        let s = settings::get();
        let logo = image::load_from_memory(include_bytes!("../assets/speedycapture-256.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("logo", to_color_image(&i), TextureOptions::LINEAR)
        });
        let mut app = App {
            s,
            hwnd,
            visible: !start_hidden,
            first_frame: true,
            start_hidden,
            hidden_for_capture: false,
            logo,
            history: history::list(),
            thumbs: HashMap::new(),
            doc: None,
            tool: Tool::Arrow,
            zoom: 1.0,
            fit: true,
            pan: Vec2::ZERO,
            undo: Vec::new(),
            redo: Vec::new(),
            drag: Drag::None,
            selected: None,
            editing: None,
            edit_focus: false,
            status: String::new(),
            error: None,
            settings_open: false,
            about_open: false,
            recording: None,
            autostart: winsys::autostart_enabled(),
            snip_key: winsys::snipping_uses_print_key(),
            quitting: false,
            pending_files: files,
            space_down: false,
            canvas_rect: Rect::NOTHING,
            tb_need: HashMap::new(),
            tb_sliders: true,
            never_shown: start_hidden,
            size_check: false,
            option_undo: None,
        };
        // Beim normalen Start den letzten Screenshot zeigen
        if !app.pending_files.is_empty() {
            for f in std::mem::take(&mut app.pending_files) {
                app.open_file(ctx, &f);
            }
        } else if let Some(id) = app.history.first().cloned() {
            app.open_history(ctx, &id);
        }
        app
    }

    // -----------------------------------------------------------------------
    // Fenster

    fn hwnd(&self) -> windows::Win32::Foundation::HWND {
        windows::Win32::Foundation::HWND(self.hwnd as *mut _)
    }

    fn show_window(&mut self, ctx: &egui::Context) {
        self.visible = true;
        if std::mem::take(&mut self.never_shown) {
            self.size_check = true;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        if self.hwnd != 0 {
            unsafe {
                let h = self.hwnd();
                let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(h, windows::Win32::UI::WindowsAndMessaging::SW_SHOW);
            }
            winsys::force_foreground(self.hwnd());
        }
        ctx.request_repaint();
    }

    fn hide_window(&mut self, ctx: &egui::Context) {
        self.flush(ctx);
        self.finish_editing();
        self.visible = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
    }

    /// Aufnahme aus dem Editor starten: Fenster vorher ausblenden.
    fn start_capture(&mut self, ctx: &egui::Context, cmd: tray::Cmd) {
        self.finish_editing();
        self.flush(ctx);
        let was_visible = self.visible;
        if was_visible {
            self.hidden_for_capture = true;
            self.hide_window(ctx);
        }
        std::thread::spawn(move || {
            if was_visible {
                std::thread::sleep(std::time::Duration::from_millis(280));
            }
            tray::post(cmd);
        });
    }

    // -----------------------------------------------------------------------
    // Dokumente

    fn make_tiles(ctx: &egui::Context, img: &RgbaImage, name: &str) -> Vec<Tile> {
        let (w, h) = img.dimensions();
        let mut tiles = Vec::new();
        let mut y = 0;
        while y < h {
            let th = TILE.min(h - y);
            let mut x = 0;
            while x < w {
                let tw = TILE.min(w - x);
                let sub = image::imageops::crop_imm(img, x, y, tw, th).to_image();
                let tex = ctx.load_texture(format!("{name}-{x}-{y}"), to_color_image(&sub), TextureOptions::LINEAR);
                tiles.push(Tile { tex, rect: Rect::from_min_size(pos2(x as f32, y as f32), vec2(tw as f32, th as f32)) });
                x += tw;
            }
            y += th;
        }
        tiles
    }

    fn set_doc(&mut self, ctx: &egui::Context, id: Option<String>, name: String, base: Arc<RgbaImage>, items: Vec<Item>) {
        self.flush(ctx);
        self.finish_editing();
        let tiles = Self::make_tiles(ctx, &base, &name);
        self.doc = Some(Doc {
            id,
            name,
            base,
            tiles,
            items,
            tex: HashMap::new(),
            changed: false,
            changed_at: 0.0,
            saved_path: None,
        });
        self.undo.clear();
        self.redo.clear();
        self.selected = None;
        self.drag = Drag::None;
        self.fit = true;
        self.pan = Vec2::ZERO;
    }

    fn open_history(&mut self, ctx: &egui::Context, id: &str) {
        if self.doc.as_ref().and_then(|d| d.id.as_deref()) == Some(id) {
            return;
        }
        match history::load(id) {
            Some(img) => {
                let items = history::load_items(id);
                self.set_doc(ctx, Some(id.to_string()), history::label(id), Arc::new(img), items);
            }
            None => self.status = t("Der Screenshot konnte nicht geladen werden.", "The screenshot could not be loaded.").into(),
        }
    }

    fn open_file(&mut self, ctx: &egui::Context, p: &std::path::Path) {
        match image::open(p) {
            Ok(img) => {
                let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                self.set_doc(ctx, None, name, Arc::new(img.to_rgba8()), Vec::new());
                if let Some(d) = &mut self.doc {
                    d.saved_path = Some(p.to_path_buf());
                }
            }
            Err(e) => self.error = Some(format!("{}\n{}\n\n{e}", t("Das Bild konnte nicht geöffnet werden:", "The image could not be opened:"), p.display())),
        }
    }

    fn dialog_open(&mut self, ctx: &egui::Context) {
        let mut dlg = rfd::FileDialog::new()
            .set_title(t("Bild öffnen", "Open image"))
            .add_filter(t("Bilder", "Images"), &["png", "jpg", "jpeg", "bmp", "gif", "webp"]);
        if let Some(d) = &self.s.last_dir {
            dlg = dlg.set_directory(d);
        }
        if let Some(p) = dlg.pick_file() {
            self.s.last_dir = p.parent().map(|d| d.to_path_buf());
            self.open_file(ctx, &p);
        }
    }

    /// Bild aus der Zwischenablage als neuen Screenshot übernehmen.
    fn paste_image(&mut self, ctx: &egui::Context) {
        let Ok(mut cb) = arboard::Clipboard::new() else { return };
        let Ok(img) = cb.get_image() else { return };
        let Some(rgba) = RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes.into_owned()) else { return };
        let id = history::new_id();
        let max = self.s.history_max;
        let img = Arc::new(rgba);
        let _ = history::store(&id, &img, max);
        self.add_to_history(ctx, &id, &img);
        self.set_doc(ctx, Some(id.clone()), history::label(&id), img, Vec::new());
    }

    fn add_to_history(&mut self, ctx: &egui::Context, id: &str, img: &RgbaImage) {
        if !self.history.iter().any(|h| h == id) {
            self.history.insert(0, id.to_string());
        }
        let thumb = history::thumbnail(img);
        self.thumbs.insert(id.to_string(), Some(ctx.load_texture(format!("thumb-{id}"), to_color_image(&thumb), TextureOptions::LINEAR)));
        let max = self.s.history_max.max(1);
        if self.history.len() > max {
            for old in self.history.split_off(max) {
                self.thumbs.remove(&old);
            }
        }
    }

    fn delete_history(&mut self, ctx: &egui::Context, id: &str) {
        history::delete(id);
        self.history.retain(|h| h != id);
        self.thumbs.remove(id);
        if self.doc.as_ref().and_then(|d| d.id.as_deref()) == Some(id) {
            if let Some(d) = &mut self.doc {
                d.changed = false;
            }
            self.doc = None;
            if let Some(next) = self.history.first().cloned() {
                self.open_history(ctx, &next);
            }
        }
    }

    /// Geänderte Anmerkungen in den Verlauf schreiben und Vorschaubild erneuern.
    fn flush(&mut self, ctx: &egui::Context) {
        let Some(d) = &mut self.doc else { return };
        if !d.changed {
            return;
        }
        d.changed = false;
        let Some(id) = d.id.clone() else { return };
        history::save_items(&id, &d.items);
        let base = history::thumbnail(&d.base);
        let scale = base.width() as f32 / d.base.width() as f32;
        let thumb = render::flatten(&base, &d.items, scale);
        history::save_thumb(&id, &thumb);
        self.thumbs.insert(id.clone(), Some(ctx.load_texture(format!("thumb-{id}"), to_color_image(&thumb), TextureOptions::LINEAR)));
    }

    fn thumb(&mut self, ctx: &egui::Context, id: &str, budget: &mut usize) -> Option<egui::TextureId> {
        if let Some(t) = self.thumbs.get(id) {
            return t.as_ref().map(|t| t.id());
        }
        if *budget == 0 {
            ctx.request_repaint();
            return None;
        }
        *budget -= 1;
        let tex = history::load_thumb(id)
            .or_else(|| history::load(id).map(|i| history::thumbnail(&i)))
            .map(|img| ctx.load_texture(format!("thumb-{id}"), to_color_image(&img), TextureOptions::LINEAR));
        let r = tex.as_ref().map(|t| t.id());
        self.thumbs.insert(id.to_string(), tex);
        r
    }

    /// Bild mit eingebrannten Anmerkungen
    fn flattened(&self) -> Option<RgbaImage> {
        let d = self.doc.as_ref()?;
        Some(render::flatten(&d.base, &d.items, 1.0))
    }

    fn copy(&mut self) {
        self.finish_editing();
        let Some(img) = self.flattened() else { return };
        std::thread::spawn(move || match export::copy_image(&img) {
            Ok(()) => events::push(Event::Status(t("In die Zwischenablage kopiert.", "Copied to the clipboard.").into())),
            Err(e) => events::push(Event::Message(e)),
        });
        self.status = t("Wird kopiert …", "Copying …").into();
    }

    fn save_as(&mut self) {
        self.finish_editing();
        let Some(img) = self.flattened() else { return };
        let d = self.doc.as_ref().unwrap();
        let stem = match (&d.id, &d.saved_path) {
            (_, Some(p)) => p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
            (Some(id), None) => history::file_stem(id),
            _ => "Screenshot".into(),
        };
        let dir = d.saved_path.as_ref().and_then(|p| p.parent().map(|p| p.to_path_buf())).or(self.s.last_dir.clone());
        if let Some(p) = export::save_dialog(&stem, dir.as_deref()) {
            match export::save_image(&img, &p) {
                Ok(()) => {
                    self.status = format!("{} {}", t("Gespeichert:", "Saved:"), p.display());
                    self.s.last_dir = p.parent().map(|d| d.to_path_buf());
                    if let Some(d) = &mut self.doc {
                        d.saved_path = Some(p);
                    }
                }
                Err(e) => self.error = Some(e),
            }
        }
    }

    // -----------------------------------------------------------------------
    // Anmerkungen

    fn items(&self) -> &[Item] {
        self.doc.as_ref().map(|d| d.items.as_slice()).unwrap_or(&[])
    }

    fn item(&self, id: u64) -> Option<&Item> {
        self.items().iter().find(|i| i.id == id)
    }

    fn item_mut(&mut self, id: u64) -> Option<&mut Item> {
        self.doc.as_mut()?.items.iter_mut().find(|i| i.id == id)
    }

    fn push_undo(&mut self) {
        let Some(d) = &self.doc else { return };
        self.undo.push(d.items.clone());
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn mark_changed(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if let Some(d) = &mut self.doc {
            d.changed = true;
            d.changed_at = now;
        }
    }

    fn undo_redo(&mut self, ctx: &egui::Context, undo: bool) {
        self.finish_editing();
        let Some(d) = &mut self.doc else { return };
        let (from, to) = if undo { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        if let Some(prev) = from.pop() {
            to.push(std::mem::replace(&mut d.items, prev));
            self.selected = None;
            self.mark_changed(ctx);
        }
    }

    fn delete_item(&mut self, ctx: &egui::Context, id: u64) {
        self.push_undo();
        if let Some(d) = &mut self.doc {
            d.items.retain(|i| i.id != id);
            d.tex.remove(&id);
        }
        if self.selected == Some(id) {
            self.selected = None;
        }
        if self.editing == Some(id) {
            self.editing = None;
        }
        self.mark_changed(ctx);
    }

    fn finish_editing(&mut self) {
        if let Some(id) = self.editing.take() {
            let empty = self.item(id).is_some_and(|i| matches!(&i.kind, Kind::Text { text, .. } | Kind::Callout { text, .. } if text.trim().is_empty()));
            if empty {
                if let Some(d) = &mut self.doc {
                    d.items.retain(|i| i.id != id);
                    // Undo-Schritt des leeren Felds verwerfen
                    if self.undo.last().is_some_and(|u| u.len() == d.items.len() && *u == d.items) {
                        self.undo.pop();
                    }
                }
                if self.selected == Some(id) {
                    self.selected = None;
                }
            }
            if let Some(d) = &mut self.doc {
                d.changed = true;
            }
        }
    }

    fn color_for(&self, tool: Tool) -> [u8; 4] {
        match tool {
            Tool::Marker => items::MARKER_COLORS[self.s.hl_color.min(items::MARKER_COLORS.len() - 1)].2,
            Tool::Cover => items::COVER_COLORS[self.s.cover_color.min(items::COVER_COLORS.len() - 1)].2,
            _ => items::COLORS[self.s.color.min(items::COLORS.len() - 1)].2,
        }
    }

    fn width_for(&self, tool: Tool) -> f32 {
        match tool {
            Tool::Marker => self.s.hl_width,
            _ => self.s.width,
        }
    }

    /// Werkzeug, das zum Element passt (für die Optionsleiste)
    fn tool_of(it: &Item) -> Tool {
        match &it.kind {
            Kind::Pen { marker: true, .. } => Tool::Marker,
            Kind::Pen { .. } => Tool::Pen,
            Kind::Arrow { .. } => Tool::Arrow,
            Kind::Rect { .. } => Tool::Rect,
            Kind::Ellipse { .. } => Tool::Ellipse,
            Kind::Cover { .. } => Tool::Cover,
            Kind::Blur { .. } => Tool::Blur,
            Kind::Text { .. } => Tool::Text,
            Kind::Callout { .. } => Tool::Callout,
        }
    }

    /// Text-Box (Bildpixel) eines Text- oder Hinweis-Elements
    fn text_rect(it: &Item) -> Option<Rect> {
        match &it.kind {
            Kind::Text { pos, text, size, boxed } => {
                let [w, h] = render::text_box_size(text, *size, *boxed);
                Some(Rect::from_min_size(pp(*pos), vec2(w, h)))
            }
            Kind::Callout { pos, text, size, .. } => Some(rect_of(render::callout_box(*pos, text, *size))),
            _ => None,
        }
    }

    fn bounds(it: &Item) -> Rect {
        match &it.kind {
            Kind::Pen { points, .. } => {
                let mut r = Rect::NOTHING;
                for p in points {
                    r.extend_with(pp(*p));
                }
                r.expand(it.width / 2.0)
            }
            Kind::Arrow { a, b } => Rect::from_two_pos(pp(*a), pp(*b)).expand(it.width),
            Kind::Text { .. } => Self::text_rect(it).unwrap_or(Rect::NOTHING),
            Kind::Callout { tip, size, .. } => {
                let mut r = Self::text_rect(it).unwrap_or(Rect::NOTHING);
                r.extend_with(pp(*tip));
                r.expand(size * 0.3)
            }
            _ => it.rect().map(rect_of).unwrap_or(Rect::NOTHING),
        }
    }

    fn hit(it: &Item, p: Pos2, tol: f32) -> bool {
        match &it.kind {
            Kind::Pen { points, .. } => {
                let r = it.width / 2.0 + tol;
                if points.len() == 1 {
                    return (pp(points[0]) - p).length() <= r;
                }
                points.windows(2).any(|w| dist_to_segment(p, pp(w[0]), pp(w[1])) <= r)
            }
            Kind::Arrow { a, b } => dist_to_segment(p, pp(*a), pp(*b)) <= it.width / 2.0 + tol * 1.5,
            Kind::Rect { .. } | Kind::Ellipse { .. } => {
                let r = rect_of(it.rect().unwrap());
                r.expand(it.width / 2.0 + tol).contains(p)
            }
            Kind::Callout { tip, size, .. } => {
                let b = Self::text_rect(it).unwrap_or(Rect::NOTHING);
                b.expand(tol * 0.5).contains(p) || dist_to_segment(p, b.center(), pp(*tip)) <= size * 0.45 + tol
            }
            _ => Self::bounds(it).expand(tol * 0.5).contains(p),
        }
    }

    fn item_at(&self, p: Pos2, tol: f32) -> Option<u64> {
        self.items().iter().rev().find(|it| Self::hit(it, p, tol)).map(|i| i.id)
    }

    /// Griffe des Elements (Bildpixel)
    fn handles(it: &Item) -> Vec<(u8, Pos2)> {
        match &it.kind {
            Kind::Arrow { a, b } => vec![(10, pp(*a)), (11, pp(*b))],
            Kind::Callout { tip, .. } => vec![(12, pp(*tip))],
            _ => match it.rect() {
                Some(r) => {
                    let r = rect_of(r);
                    vec![(0, r.left_top()), (1, r.right_top()), (2, r.right_bottom()), (3, r.left_bottom())]
                }
                None => vec![],
            },
        }
    }

    // -----------------------------------------------------------------------
    // Ansicht

    fn img_size(&self) -> Vec2 {
        self.doc.as_ref().map(|d| vec2(d.base.width() as f32, d.base.height() as f32)).unwrap_or(Vec2::ZERO)
    }

    fn fit_zoom(&self, avail: Vec2, ppp: f32) -> f32 {
        let s = self.img_size();
        if s.x <= 0.0 {
            return 1.0;
        }
        let m = 48.0;
        let zx = (avail.x - m) * ppp / s.x;
        let zy = (avail.y - m) * ppp / s.y;
        // sehr hohe Bilder (Scrolling-Screenshots): an die Breite anpassen
        let z = if s.y > s.x * 2.5 { zx } else { zx.min(zy) };
        z.clamp(MIN_ZOOM, 1.0)
    }

    pub fn set_zoom(&mut self, z: f32, anchor: Option<Pos2>) {
        let z = z.clamp(MIN_ZOOM, MAX_ZOOM);
        let anchor = anchor.unwrap_or(self.canvas_rect.center());
        // Bildpunkt unter dem Anker festhalten
        let old_origin = self.origin();
        let img_p = (anchor - old_origin) / self.pts_per_px();
        self.zoom = z;
        self.fit = false;
        let new_origin_wanted = anchor - img_p * self.pts_per_px();
        let centered = self.origin_for_pan(Vec2::ZERO);
        // pan so wählen, dass origin = gewünschter Ursprung
        self.pan = vec2(
            if self.content_size().x > self.canvas_rect.width() { centered.x - new_origin_wanted.x } else { 0.0 },
            if self.content_size().y > self.canvas_rect.height() { centered.y - new_origin_wanted.y } else { 0.0 },
        );
        self.clamp_pan();
    }

    fn ppp(&self) -> f32 {
        egui_ppp()
    }

    /// Punkte je Bildpixel
    fn pts_per_px(&self) -> f32 {
        self.zoom / self.ppp()
    }

    fn content_size(&self) -> Vec2 {
        self.img_size() * self.pts_per_px()
    }

    fn origin_for_pan(&self, pan: Vec2) -> Pos2 {
        let c = self.content_size();
        let r = self.canvas_rect;
        let x = if c.x <= r.width() { r.center().x - c.x / 2.0 } else { r.min.x - pan.x };
        let y = if c.y <= r.height() { r.center().y - c.y / 2.0 } else { r.min.y - pan.y };
        pos2(x.round(), y.round())
    }

    fn origin(&self) -> Pos2 {
        self.origin_for_pan(self.pan)
    }

    fn clamp_pan(&mut self) {
        let c = self.content_size();
        let r = self.canvas_rect;
        self.pan.x = self.pan.x.clamp(0.0, (c.x - r.width()).max(0.0));
        self.pan.y = self.pan.y.clamp(0.0, (c.y - r.height()).max(0.0));
    }

    fn to_screen(&self, p: Pos2) -> Pos2 {
        self.origin() + p.to_vec2() * self.pts_per_px()
    }

    fn to_img(&self, p: Pos2) -> Pos2 {
        ((p - self.origin()) / self.pts_per_px()).to_pos2()
    }

    // -----------------------------------------------------------------------
    // Ereignisse aus dem Hintergrund

    fn handle_events(&mut self, ctx: &egui::Context) {
        for ev in events::poll() {
            match ev {
                Event::Captured { id, image, open } => {
                    self.add_to_history(ctx, &id, &image);
                    if open {
                        self.set_doc(ctx, Some(id.clone()), history::label(&id), image, Vec::new());
                        self.hidden_for_capture = false;
                        self.show_window(ctx);
                    }
                }
                Event::CaptureFinished => {
                    if self.hidden_for_capture {
                        self.hidden_for_capture = false;
                        self.show_window(ctx);
                    }
                }
                Event::ShowEditor => {
                    if self.doc.is_none() {
                        if let Some(id) = self.history.first().cloned() {
                            self.open_history(ctx, &id);
                        }
                    }
                    self.show_window(ctx);
                }
                Event::OpenSettings => {
                    self.open_settings();
                    self.show_window(ctx);
                }
                Event::Status(s) => self.status = s,
                Event::VideoSaved(p) => {
                    self.status = format!("{} {}", t("Video gespeichert und in die Zwischenablage kopiert:", "Video saved and copied to the clipboard:"), p.display());
                    if self.hidden_for_capture {
                        self.hidden_for_capture = false;
                        self.show_window(ctx);
                    }
                }
                Event::Message(m) => {
                    self.error = Some(m);
                    self.show_window(ctx);
                }
                Event::HotkeyRecorded(h) => {
                    if let (Some(which), Some(h)) = (self.recording, h) {
                        let keys = [self.s.hotkey_capture, self.s.hotkey_scroll, self.s.hotkey_video];
                        if keys.iter().enumerate().any(|(i, k)| i != which as usize && *k == h) {
                            self.status = t("Dieses Tastenkürzel ist schon vergeben.", "This shortcut is already in use.").into();
                        } else {
                            match which {
                                0 => self.s.hotkey_capture = h,
                                1 => self.s.hotkey_scroll = h,
                                _ => self.s.hotkey_video = h,
                            }
                        }
                    }
                    self.recording = None;
                }
                Event::Quit => self.quit(ctx),
            }
        }
    }

    fn open_settings(&mut self) {
        self.autostart = winsys::autostart_enabled();
        self.snip_key = winsys::snipping_uses_print_key();
        self.settings_open = true;
    }

    fn quit(&mut self, ctx: &egui::Context) {
        self.flush(ctx);
        settings::set(self.s.clone());
        tray::shutdown();
        self.quitting = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        // unsichtbare Fenster verarbeiten Befehle nur verzögert – sicherheitshalber
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(800));
            std::process::exit(0);
        });
    }

    fn sync_settings(&mut self) {
        let cur = settings::get();
        if cur != self.s {
            if cur.hotkey_capture != self.s.hotkey_capture || cur.hotkey_scroll != self.s.hotkey_scroll || cur.hotkey_video != self.s.hotkey_video {
                hook::set_hotkeys(self.s.hotkey_capture, self.s.hotkey_scroll, self.s.hotkey_video);
            }
            if cur.history_max != self.s.history_max {
                history::prune(self.s.history_max);
                self.history = history::list();
            }
            settings::set(self.s.clone());
        }
    }

    // -----------------------------------------------------------------------
    // Tastatur

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.editing.is_some() || ctx.egui_wants_keyboard_input() || self.settings_open || self.recording.is_some() {
            return;
        }
        let (mods, keys, pasted) = ctx.input(|i| {
            let keys: Vec<Key> = i.events.iter().filter_map(|e| match e { egui::Event::Key { key, pressed: true, .. } => Some(*key), _ => None }).collect();
            let pasted = i.events.iter().any(|e| matches!(e, egui::Event::Paste(_) | egui::Event::PasteImage(_)));
            (i.modifiers, keys, pasted)
        });
        self.space_down = ctx.input(|i| i.key_down(Key::Space));
        let copied = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
        if copied {
            self.copy();
        }
        if pasted {
            self.paste_image(ctx);
        }
        for key in keys {
            if mods.command {
                match key {
                    Key::Z if mods.shift => self.undo_redo(ctx, false),
                    Key::Z => self.undo_redo(ctx, true),
                    Key::Y => self.undo_redo(ctx, false),
                    Key::C => self.copy(),
                    Key::S => self.save_as(),
                    Key::O => self.dialog_open(ctx),
                    Key::N => self.start_capture(ctx, tray::Cmd::Capture),
                    Key::Num0 => self.fit = true,
                    Key::Num1 => self.set_zoom(1.0, None),
                    Key::Plus | Key::Equals => self.set_zoom(self.zoom * 1.25, None),
                    Key::Minus => self.set_zoom(self.zoom / 1.25, None),
                    _ => {}
                }
                continue;
            }
            let tool = match key {
                Key::V => Some(Tool::Select),
                Key::M => Some(Tool::Marker),
                Key::P => Some(Tool::Pen),
                Key::T => Some(Tool::Text),
                Key::H => Some(Tool::Callout),
                Key::A => Some(Tool::Arrow),
                Key::R => Some(Tool::Rect),
                Key::E => Some(Tool::Ellipse),
                Key::D => Some(Tool::Cover),
                Key::B => Some(Tool::Blur),
                _ => None,
            };
            if let Some(tl) = tool {
                self.tool = tl;
                continue;
            }
            match key {
                Key::Delete | Key::Backspace => {
                    if let Some(id) = self.selected {
                        self.delete_item(ctx, id);
                    }
                }
                Key::Escape => {
                    if !matches!(self.drag, Drag::None) {
                        self.drag = Drag::None;
                    } else {
                        self.selected = None;
                    }
                }
                Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown if self.selected.is_some() => {
                    let step = if mods.shift { 10.0 } else { 1.0 };
                    let (dx, dy) = match key {
                        Key::ArrowLeft => (-step, 0.0),
                        Key::ArrowRight => (step, 0.0),
                        Key::ArrowUp => (0.0, -step),
                        _ => (0.0, step),
                    };
                    let id = self.selected.unwrap();
                    self.push_undo();
                    if let Some(it) = self.item_mut(id) {
                        it.translate(dx, dy);
                    }
                    self.mark_changed(ctx);
                }
                _ => {}
            }
        }
    }

    // -----------------------------------------------------------------------
    // Zeichenfläche

    fn canvas(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let avail = ui.available_rect_before_wrap();
        self.canvas_rect = avail;
        let resp = ui.allocate_rect(avail, Sense::click_and_drag());
        if self.fit {
            self.zoom = self.fit_zoom(avail.size(), self.ppp());
            self.pan = Vec2::ZERO;
        }
        self.clamp_pan();

        // Mausrad: Bildlauf, Strg+Rad: Zoom
        if resp.hovered() || resp.contains_pointer() {
            let (scroll, zoom, hover) = ctx.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.pointer.hover_pos()));
            if zoom != 1.0 {
                self.set_zoom(self.zoom * zoom, hover);
            } else if scroll != Vec2::ZERO {
                self.pan -= scroll;
                self.clamp_pan();
            }
        }

        self.update_item_textures(&ctx);
        let painter = ui.painter_at(avail);
        let ppx = self.pts_per_px();
        let origin = self.origin();
        let Some(d) = &self.doc else { return };
        let img_rect = Rect::from_min_size(origin, self.content_size());
        painter.rect_filled(img_rect.translate(vec2(2.0, 3.0)).expand(1.0), 2.0, Color32::from_black_alpha(60));
        let filter = if (ppx * self.ppp() - 1.0).abs() < 0.01 { TextureOptions::NEAREST } else { TextureOptions::LINEAR };
        let _ = filter;
        for tile in &d.tiles {
            let r = Rect::from_min_size(origin + tile.rect.min.to_vec2() * ppx, tile.rect.size() * ppx);
            if r.intersects(avail) {
                painter.image(tile.tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
        }

        // Elemente: erst Weichzeichnungen, dann der Rest (wie beim Export)
        let drawing = if let Drag::Draw(it) = &self.drag { Some(it.clone()) } else { None };
        let order: Vec<&Item> = d.items.iter().filter(|i| i.is_blur()).chain(d.items.iter().filter(|i| !i.is_blur())).collect();
        for it in order {
            self.paint_item(&painter, it);
        }
        if let Some(it) = &drawing {
            self.paint_item(&painter, it);
        }

        // Auswahl
        if let Some(it) = self.selected.and_then(|id| self.item(id)) {
            if self.editing != Some(it.id) {
                let b = Self::bounds(it);
                let sr = Rect::from_min_max(self.to_screen(b.min), self.to_screen(b.max)).expand(4.0);
                painter.rect_stroke(sr, 3.0, Stroke::new(1.0, ACCENT), egui::StrokeKind::Outside);
                for (_, h) in Self::handles(it) {
                    let c = self.to_screen(h);
                    painter.circle_filled(c, 5.5, Color32::WHITE);
                    painter.circle_stroke(c, 5.5, Stroke::new(1.5, ACCENT));
                }
            }
        }

        self.paint_scrollbars(&painter);
        self.interact(ui, &resp);
        self.text_editor(ui);
    }

    fn paint_scrollbars(&self, painter: &egui::Painter) {
        let c = self.content_size();
        let r = self.canvas_rect;
        let col = Color32::from_white_alpha(90);
        if c.y > r.height() + 0.5 {
            let track = Rect::from_min_max(pos2(r.max.x - 9.0, r.min.y + 4.0), pos2(r.max.x - 4.0, r.max.y - 4.0));
            let frac = r.height() / c.y;
            let h = (track.height() * frac).max(30.0);
            let y = track.min.y + (track.height() - h) * (self.pan.y / (c.y - r.height()).max(1.0));
            painter.rect_filled(Rect::from_min_size(pos2(track.min.x, y), vec2(track.width(), h)), 3.0, col);
        }
        if c.x > r.width() + 0.5 {
            let track = Rect::from_min_max(pos2(r.min.x + 4.0, r.max.y - 9.0), pos2(r.max.x - 14.0, r.max.y - 4.0));
            let frac = r.width() / c.x;
            let w = (track.width() * frac).max(30.0);
            let x = track.min.x + (track.width() - w) * (self.pan.x / (c.x - r.width()).max(1.0));
            painter.rect_filled(Rect::from_min_size(pos2(x, track.min.y), vec2(w, track.height())), 3.0, col);
        }
    }

    fn update_item_textures(&mut self, ctx: &egui::Context) {
        let editing = self.editing;
        let Some(d) = &mut self.doc else { return };
        let ids: HashSet<u64> = d.items.iter().map(|i| i.id).collect();
        d.tex.retain(|k, _| ids.contains(k));
        let mut budget = 3;
        for it in &d.items {
            let key = match &it.kind {
                Kind::Text { text, size, boxed, .. } => hash_of(&(text, size.to_bits(), boxed, it.color)),
                Kind::Callout { text, size, .. } => hash_of(&("callout", text, size.to_bits(), it.color)),
                Kind::Blur { rect, strength } => hash_of(&(rect.map(|v| v.round() as i32), strength.to_bits())),
                _ => continue,
            };
            if Some(it.id) == editing {
                continue;
            }
            if d.tex.get(&it.id).is_some_and(|t| t.key == key) {
                continue;
            }
            if budget == 0 {
                ctx.request_repaint();
                break;
            }
            budget -= 1;
            match &it.kind {
                Kind::Text { pos, text, size, boxed } => {
                    let img = render::text_image(text, *size, it.color, *boxed, 1.0);
                    let tex = ctx.load_texture(format!("item-{}", it.id), to_color_image(&img), TextureOptions::LINEAR);
                    d.tex.insert(it.id, ItemTex { key, tex, rect: Rect::from_min_size(pp(*pos), vec2(img.width() as f32, img.height() as f32)) });
                }
                Kind::Callout { pos, text, size, .. } => {
                    let img = render::text_image_bg(text, *size, render::callout_text_color(it.color), render::TextBg::Filled(it.color), 1.0);
                    let tex = ctx.load_texture(format!("item-{}", it.id), to_color_image(&img), TextureOptions::LINEAR);
                    d.tex.insert(it.id, ItemTex { key, tex, rect: Rect::from_min_size(pp(*pos), vec2(img.width() as f32, img.height() as f32)) });
                }
                Kind::Blur { rect, strength } => {
                    if let Some((patch, at)) = render::blur_patch(&d.base, *rect, *strength) {
                        let tex = ctx.load_texture(format!("item-{}", it.id), to_color_image(&patch), TextureOptions::LINEAR);
                        d.tex.insert(it.id, ItemTex { key, tex, rect: Rect::from_min_size(pp(at), vec2(patch.width() as f32, patch.height() as f32)) });
                    }
                }
                _ => {}
            }
        }
    }

    fn paint_item(&self, painter: &egui::Painter, it: &Item) {
        let ppx = self.pts_per_px();
        let col = color32(it.color);
        let w = (it.width * ppx).max(1.0);
        let stroke = Stroke::new(w, col);
        let s = |p: P| self.to_screen(pp(p));
        let d = self.doc.as_ref().unwrap();
        match &it.kind {
            Kind::Pen { points, marker } => {
                let col = if *marker { Color32::from_rgba_unmultiplied(it.color[0], it.color[1], it.color[2], 120) } else { col };
                let pts: Vec<Pos2> = points.iter().map(|p| s(*p)).collect();
                if pts.len() == 1 {
                    painter.circle_filled(pts[0], w / 2.0, col);
                } else {
                    painter.add(egui::Shape::line(pts, Stroke::new(w, col)));
                }
            }
            Kind::Arrow { a, b } => {
                let (end, head) = render::arrow_geom(*a, *b, it.width);
                painter.line_segment([s(*a), s(end)], stroke);
                painter.add(egui::Shape::convex_polygon(head.iter().map(|p| s(*p)).collect(), col, Stroke::new((w * 0.5).max(1.0), col)));
            }
            Kind::Rect { rect, rounded } => {
                let r = Rect::from_min_max(s([rect[0], rect[1]]), s([rect[2], rect[3]]));
                let rad = if *rounded { render::corner_radius(*rect, it.width) * ppx } else { 0.0 };
                painter.rect_stroke(r, rad, stroke, egui::StrokeKind::Middle);
            }
            Kind::Ellipse { rect } => {
                let r = Rect::from_min_max(s([rect[0], rect[1]]), s([rect[2], rect[3]]));
                painter.add(egui::Shape::ellipse_stroke(r.center(), r.size() / 2.0, stroke));
            }
            Kind::Cover { rect } => {
                let r = Rect::from_min_max(s([rect[0], rect[1]]), s([rect[2], rect[3]]));
                painter.rect_filled(r, 0.0, col);
            }
            Kind::Blur { rect, .. } => {
                let r = Rect::from_min_max(s([rect[0], rect[1]]), s([rect[2], rect[3]]));
                match d.tex.get(&it.id) {
                    Some(t) if !matches!(&self.drag, Drag::Draw(x) if x.id == it.id) => {
                        let tr = Rect::from_min_max(self.to_screen(t.rect.min), self.to_screen(t.rect.max));
                        painter.image(t.tex.id(), tr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    _ => {
                        painter.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(200, 204, 210, 200));
                    }
                }
            }
            Kind::Text { pos, text, size, boxed } => {
                if self.editing == Some(it.id) {
                    // Hintergrund des Felds, der Text kommt vom Eingabefeld
                    let [bw, bh] = render::text_box_size(text, *size, *boxed);
                    let r = Rect::from_min_size(s(*pos), vec2(bw, bh) * ppx);
                    if *boxed {
                        let (_, _, border) = render::text_metrics(*size, true);
                        painter.rect_filled(r, size * 0.35 * ppx, Color32::WHITE);
                        painter.rect_stroke(r, size * 0.35 * ppx, Stroke::new(border * ppx, col), egui::StrokeKind::Inside);
                    } else {
                        painter.rect_stroke(r.expand(2.0), 2.0, Stroke::new(1.0, ACCENT), egui::StrokeKind::Outside);
                    }
                } else if let Some(t) = d.tex.get(&it.id) {
                    let tr = Rect::from_min_size(s(*pos), t.rect.size() * ppx);
                    painter.image(t.tex.id(), tr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
            }
            Kind::Callout { pos, tip, text, size } => {
                let b = render::callout_box(*pos, text, *size);
                if let Some((shaft, head)) = render::callout_arrow(b, *tip, *size) {
                    painter.add(egui::Shape::convex_polygon(shaft.iter().map(|p| s(*p)).collect(), col, Stroke::NONE));
                    painter.add(egui::Shape::convex_polygon(head.iter().map(|p| s(*p)).collect(), col, Stroke::NONE));
                }
                let r = Rect::from_min_max(s([b[0], b[1]]), s([b[2], b[3]]));
                match d.tex.get(&it.id) {
                    Some(t) if self.editing != Some(it.id) => {
                        let tr = Rect::from_min_size(s(*pos), t.rect.size() * ppx);
                        painter.image(t.tex.id(), tr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    // beim Tippen (oder bevor die Vorschau fertig ist): nur die gefüllte Box
                    _ => {
                        painter.rect_filled(r, size * 0.35 * ppx, col);
                    }
                }
            }
        }
    }

    /// Element beim Zeichnen mit Umschalt einschränken
    fn constrain(p0: Pos2, p1: Pos2, square: bool, angle: bool) -> Pos2 {
        let d = p1 - p0;
        if square {
            let m = d.x.abs().max(d.y.abs());
            return p0 + vec2(m * d.x.signum(), m * d.y.signum());
        }
        if angle {
            let len = d.length();
            let a = d.y.atan2(d.x);
            let step = std::f32::consts::PI / 12.0;
            let a = (a / step).round() * step;
            return p0 + vec2(a.cos(), a.sin()) * len;
        }
        p1
    }

    fn interact(&mut self, ui: &mut Ui, resp: &egui::Response) {
        let ctx = ui.ctx().clone();
        if self.doc.is_none() {
            return;
        }
        let ppx = self.pts_per_px();
        let tol = 5.0 / ppx;
        let (shift, press_origin, pointer, middle) = ctx.input(|i| {
            (i.modifiers.shift, i.pointer.press_origin(), i.pointer.interact_pos(), i.pointer.button_down(egui::PointerButton::Middle))
        });
        let hover_img = pointer.map(|p| self.to_img(p));

        // Mauszeiger
        if resp.hovered() {
            let icon = match (&self.drag, self.tool) {
                (Drag::Pan, _) => egui::CursorIcon::Grabbing,
                (Drag::Move { .. }, _) => egui::CursorIcon::Move,
                (_, _) if self.space_down => egui::CursorIcon::Grab,
                (_, Tool::Select) => {
                    let on_handle = hover_img.is_some_and(|p| self.handle_at(p, tol * 1.6).is_some());
                    if on_handle {
                        egui::CursorIcon::Crosshair
                    } else if hover_img.and_then(|p| self.item_at(p, tol)).is_some() {
                        egui::CursorIcon::Move
                    } else {
                        egui::CursorIcon::Default
                    }
                }
                (_, Tool::Text) => egui::CursorIcon::Text,
                _ => egui::CursorIcon::Crosshair,
            };
            ctx.set_cursor_icon(icon);
        }

        // Ziehen beginnt
        if resp.drag_started() {
            let start_screen = press_origin.unwrap_or(pointer.unwrap_or_default());
            let p = self.to_img(start_screen);
            self.finish_editing();
            // Bildlaufleisten
            let c = self.content_size();
            let r = self.canvas_rect;
            if c.y > r.height() && start_screen.x > r.max.x - 14.0 {
                self.drag = Drag::Scrollbar { vertical: true };
            } else if c.x > r.width() && start_screen.y > r.max.y - 14.0 {
                self.drag = Drag::Scrollbar { vertical: false };
            } else if middle || self.space_down || resp.dragged_by(egui::PointerButton::Middle) {
                self.drag = Drag::Pan;
            } else if let Some((id, which)) = self.handle_at(p, tol * 1.6).or_else(|| self.callout_tip_at(p, tol * 1.6)) {
                // Griff des ausgewählten Elements – oder die Pfeilspitze eines beliebigen Hinweises
                self.selected = Some(id);
                self.push_undo();
                self.drag = Drag::Handle { id, which };
            } else if self.tool == Tool::Select {
                match self.item_at(p, tol) {
                    Some(id) => {
                        self.selected = Some(id);
                        self.push_undo();
                        self.drag = Drag::Move { id, last: p, moved: false };
                    }
                    None => {
                        self.selected = None;
                        self.drag = Drag::Pan;
                    }
                }
            } else if self.tool == Tool::Callout {
                let hit = self.item_at(p, tol).filter(|id| self.item(*id).is_some_and(|i| matches!(i.kind, Kind::Callout { .. })));
                if let Some(id) = hit {
                    // vorhandenen Hinweis samt Pfeil verschieben
                    self.selected = Some(id);
                    self.push_undo();
                    self.drag = Drag::Move { id, last: p, moved: false };
                } else {
                    // Druckpunkt = Pfeilspitze, die Box folgt der Maus
                    let size = self.s.text_size;
                    let kind = Kind::Callout { pos: Self::callout_pos_at(p, size), tip: [p.x, p.y], text: String::new(), size };
                    self.drag = Drag::Draw(Item::new(kind, self.color_for(Tool::Callout), 0.0));
                }
            } else if self.tool != Tool::Text {
                let color = self.color_for(self.tool);
                let width = self.width_for(self.tool);
                let pt = [p.x, p.y];
                let r = [p.x, p.y, p.x, p.y];
                let kind = match self.tool {
                    Tool::Marker => Kind::Pen { points: vec![pt], marker: true },
                    Tool::Pen => Kind::Pen { points: vec![pt], marker: false },
                    Tool::Arrow => Kind::Arrow { a: pt, b: pt },
                    Tool::Rect => Kind::Rect { rect: r, rounded: self.s.rounded },
                    Tool::Ellipse => Kind::Ellipse { rect: r },
                    Tool::Cover => Kind::Cover { rect: r },
                    _ => Kind::Blur { rect: r, strength: self.s.blur },
                };
                self.drag = Drag::Draw(Item::new(kind, color, width));
            }
        }

        // Ziehen läuft
        if resp.dragged() {
            if let Some(cur) = pointer {
                let p = self.to_img(cur);
                let delta = resp.drag_delta();
                let (csize, crect) = (self.content_size(), self.canvas_rect);
                match &mut self.drag {
                    Drag::Pan => {
                        self.pan -= delta;
                        self.clamp_pan();
                    }
                    Drag::Scrollbar { vertical } => {
                        let (c, r) = (csize, crect);
                        if *vertical {
                            self.pan.y += delta.y * c.y / r.height();
                        } else {
                            self.pan.x += delta.x * c.x / r.width();
                        }
                        self.clamp_pan();
                    }
                    Drag::Move { id, last, moved } => {
                        let (dx, dy) = (p.x - last.x, p.y - last.y);
                        *last = p;
                        *moved = true;
                        let id = *id;
                        if let Some(it) = self.item_mut(id) {
                            it.translate(dx, dy);
                        }
                    }
                    Drag::Handle { id, which } => {
                        let (id, which) = (*id, *which);
                        if let Some(it) = self.item_mut(id) {
                            match (&mut it.kind, which) {
                                (Kind::Arrow { a, .. }, 10) => *a = [p.x, p.y],
                                (Kind::Arrow { b, .. }, 11) => *b = [p.x, p.y],
                                (Kind::Callout { tip, .. }, 12) => *tip = [p.x, p.y],
                                _ => {
                                    if let Some(r) = it.rect() {
                                        let r = norm(r);
                                        // gegenüberliegende Ecke bleibt
                                        let opp = match which {
                                            0 => [r[2], r[3]],
                                            1 => [r[0], r[3]],
                                            2 => [r[0], r[1]],
                                            _ => [r[2], r[1]],
                                        };
                                        it.set_rect([opp[0], opp[1], p.x, p.y]);
                                        // Griffnummer an die neue Lage anpassen
                                        let nr = norm([opp[0], opp[1], p.x, p.y]);
                                        let left = (p.x - nr[0]).abs() < (p.x - nr[2]).abs();
                                        let top = (p.y - nr[1]).abs() < (p.y - nr[3]).abs();
                                        let nw = match (left, top) {
                                            (true, true) => 0,
                                            (false, true) => 1,
                                            (false, false) => 2,
                                            (true, false) => 3,
                                        };
                                        if let Drag::Handle { which, .. } = &mut self.drag {
                                            *which = nw;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Drag::Draw(it) => match &mut it.kind {
                        Kind::Pen { points, .. } => {
                            if shift {
                                let first = points[0];
                                points.truncate(1);
                                points.push([p.x, p.y]);
                                let _ = first;
                            } else {
                                let last = *points.last().unwrap();
                                let min_d = 1.0 / ppx.max(0.01) * 1.5;
                                if (last[0] - p.x).hypot(last[1] - p.y) >= min_d {
                                    points.push([p.x, p.y]);
                                }
                            }
                        }
                        Kind::Arrow { a, b } => {
                            let q = Self::constrain(pp(*a), p, false, shift);
                            *b = [q.x, q.y];
                        }
                        Kind::Rect { rect, .. } | Kind::Ellipse { rect } | Kind::Cover { rect } | Kind::Blur { rect, .. } => {
                            let q = Self::constrain(pos2(rect[0], rect[1]), p, shift, false);
                            rect[2] = q.x;
                            rect[3] = q.y;
                        }
                        Kind::Callout { pos, size, .. } => *pos = Self::callout_pos_at(p, *size),
                        _ => {}
                    },
                    Drag::None => {}
                }
            }
        }

        // Ziehen endet
        if resp.drag_stopped() {
            match std::mem::replace(&mut self.drag, Drag::None) {
                Drag::Draw(mut it) => {
                    let keep = match &mut it.kind {
                        Kind::Pen { points, .. } => {
                            if points.len() > 2 {
                                *points = simplify(points, 0.6 / ppx.max(0.05));
                            }
                            true
                        }
                        Kind::Arrow { a, b } => (a[0] - b[0]).hypot(a[1] - b[1]) > 4.0,
                        Kind::Callout { .. } => true,
                        _ => {
                            let r = norm(it.rect().unwrap());
                            it.set_rect(r);
                            r[2] - r[0] > 2.0 && r[3] - r[1] > 2.0
                        }
                    };
                    if keep {
                        self.push_undo();
                        let id = it.id;
                        let is_callout = matches!(it.kind, Kind::Callout { .. });
                        if let Some(d) = &mut self.doc {
                            d.items.push(it);
                        }
                        self.selected = Some(id);
                        if is_callout {
                            // gleich lostippen
                            self.editing = Some(id);
                            self.edit_focus = true;
                        }
                        self.mark_changed(&ctx);
                    }
                }
                Drag::Move { moved, .. } => {
                    if moved {
                        self.mark_changed(&ctx);
                    } else {
                        self.undo.pop();
                    }
                }
                Drag::Handle { id, .. } => {
                    if let Some(it) = self.item_mut(id) {
                        if let Some(r) = it.rect() {
                            it.set_rect(norm(r));
                        }
                    }
                    self.mark_changed(&ctx);
                }
                _ => {}
            }
        }

        // Klicks
        if resp.clicked() {
            if let Some(p) = hover_img {
                let hit = self.item_at(p, tol);
                match self.tool {
                    Tool::Text => {
                        self.finish_editing();
                        match hit.filter(|id| self.item(*id).is_some_and(|i| matches!(i.kind, Kind::Text { .. }))) {
                            Some(id) => {
                                self.selected = Some(id);
                                self.push_undo();
                                self.editing = Some(id);
                                self.edit_focus = true;
                            }
                            None => self.add_text(&ctx, p),
                        }
                    }
                    Tool::Callout => {
                        self.finish_editing();
                        match hit.filter(|id| self.item(*id).is_some_and(|i| matches!(i.kind, Kind::Callout { .. }))) {
                            Some(id) => {
                                self.selected = Some(id);
                                self.push_undo();
                                self.editing = Some(id);
                                self.edit_focus = true;
                            }
                            None => self.add_callout(&ctx, p),
                        }
                    }
                    _ => {
                        if self.editing.is_some() {
                            self.finish_editing();
                        } else {
                            self.selected = hit;
                        }
                    }
                }
            }
        }
        if resp.double_clicked() {
            if let Some(p) = hover_img {
                if let Some(id) = self.item_at(p, tol) {
                    if self.item(id).is_some_and(|i| matches!(i.kind, Kind::Text { .. } | Kind::Callout { .. })) {
                        self.push_undo();
                        self.selected = Some(id);
                        self.editing = Some(id);
                        self.edit_focus = true;
                    }
                }
            }
        }
    }

    /// Pfeilspitze eines Hinweises (oberster zuerst) – auch ohne Auswahl ziehbar
    fn callout_tip_at(&self, p: Pos2, tol: f32) -> Option<(u64, u8)> {
        if !matches!(self.tool, Tool::Select | Tool::Callout) {
            return None;
        }
        self.items().iter().rev().find_map(|it| match &it.kind {
            Kind::Callout { tip, .. } if (pp(*tip) - p).length() <= tol => Some((it.id, 12)),
            _ => None,
        })
    }

    fn handle_at(&self, p: Pos2, tol: f32) -> Option<(u64, u8)> {
        let it = self.item(self.selected?)?;
        Self::handles(it).into_iter().find(|(_, h)| (*h - p).length() <= tol).map(|(w, _)| (it.id, w))
    }

    fn add_text(&mut self, ctx: &egui::Context, p: Pos2) {
        self.push_undo();
        let size = self.s.text_size;
        let boxed = self.s.text_boxed;
        let (padx, pady, _) = render::text_metrics(size, boxed);
        let pos = [p.x - padx, p.y - pady - size * 0.6];
        let it = Item::new(Kind::Text { pos, text: String::new(), size, boxed }, self.color_for(Tool::Text), 0.0);
        let id = it.id;
        if let Some(d) = &mut self.doc {
            d.items.push(it);
        }
        self.selected = Some(id);
        self.editing = Some(id);
        self.edit_focus = true;
        self.mark_changed(ctx);
    }

    /// Linke obere Ecke einer (leeren) Hinweis-Box, deren Mitte bei `p` liegt
    fn callout_pos_at(p: Pos2, size: f32) -> P {
        let [w, h] = render::text_box_size("", size, true);
        [p.x - w / 2.0, p.y - h / 2.0]
    }

    /// Hinweis per Klick: Box an der Klickstelle, Pfeil schräg nach links oben
    fn add_callout(&mut self, ctx: &egui::Context, p: Pos2) {
        self.push_undo();
        let size = self.s.text_size;
        let tip = [p.x - size * 3.0, p.y - size * 2.4];
        let it = Item::new(Kind::Callout { pos: Self::callout_pos_at(p, size), tip, text: String::new(), size }, self.color_for(Tool::Callout), 0.0);
        let id = it.id;
        if let Some(d) = &mut self.doc {
            d.items.push(it);
        }
        self.selected = Some(id);
        self.editing = Some(id);
        self.edit_focus = true;
        self.mark_changed(ctx);
    }

    /// Eingabefeld über dem gerade bearbeiteten Text.
    fn text_editor(&mut self, ui: &mut Ui) {
        let Some(id) = self.editing else { return };
        let Some(it) = self.item(id).cloned() else {
            self.editing = None;
            return;
        };
        let (pos, mut text, size, boxed, text_color) = match it.kind.clone() {
            Kind::Text { pos, text, size, boxed } => (pos, text, size, boxed, it.color),
            Kind::Callout { pos, text, size, .. } => (pos, text, size, true, render::callout_text_color(it.color)),
            _ => return,
        };
        let ppx = self.pts_per_px();
        let (padx, pady, _) = render::text_metrics(size, boxed);
        let at = self.to_screen(pos2(pos[0] + padx, pos[1] + pady));
        // egui misst die Schriftgröße als Geviert (em), ab_glyph beim Einbrennen als
        // Zeilenhöhe – umrechnen, damit der Text beim Tippen genauso groß ist wie danach
        let font = egui::FontId::new(size * render::em_scale() * ppx, egui::FontFamily::Name("annot".into()));
        let [bw, _] = render::text_box_size(&text, size, boxed);
        let width = ((bw - padx * 2.0) * ppx + size * ppx).max(40.0);
        let mut finish = false;
        let area = egui::Area::new(egui::Id::unique(("text-edit", id))).fixed_pos(at).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
            let te = egui::TextEdit::multiline(&mut text)
                .font(font)
                .text_color(color32(text_color))
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .desired_width(width)
                .desired_rows(1)
                .min_size(vec2(width, 0.0));
            let r = ui.add(te);
            if self.edit_focus {
                r.request_focus();
                self.edit_focus = false;
            }
            let (esc, ctrl_enter) = ui.input(|i| (i.key_pressed(Key::Escape), i.modifiers.command && i.key_pressed(Key::Enter)));
            if esc || ctrl_enter || (r.lost_focus() && !r.has_focus()) {
                finish = true;
            }
            r
        });
        let _ = area;
        if let Some(Item { kind: Kind::Text { text: t0, .. } | Kind::Callout { text: t0, .. }, .. }) = self.item_mut(id) {
            if *t0 != text {
                *t0 = text;
            }
        }
        if finish {
            self.finish_editing();
            if self.selected == Some(id) {
                // ausgewählt lassen
            }
        }
    }

    /// Optionen (Farbe, Stärke) auf das ausgewählte Element anwenden.
    fn apply_to_selected(&mut self, ctx: &egui::Context, f: impl FnOnce(&mut Item)) {
        let Some(id) = self.selected else { return };
        let Some(before) = self.item(id).cloned() else { return };
        let mut after = before.clone();
        f(&mut after);
        if after != before {
            // Regler/Zahlenfeld ziehen: ein Rückgängig-Schritt pro Bewegung, nicht pro Bild
            let dragging = ctx.input(|i| i.pointer.any_down());
            if !(dragging && self.option_undo == Some(id)) {
                self.push_undo();
            }
            self.option_undo = dragging.then_some(id);
            if let Some(it) = self.item_mut(id) {
                *it = after;
            }
            self.mark_changed(ctx);
        }
    }
}

thread_local! {
    static PPP: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
}

fn egui_ppp() -> f32 {
    PPP.with(|p| p.get())
}

/// Douglas-Peucker: Freihandlinien glätten/verkleinern
fn simplify(points: &[P], eps: f32) -> Vec<P> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let (a, b) = (pp(points[0]), pp(*points.last().unwrap()));
    let mut maxd = 0.0;
    let mut idx = 0;
    for (i, p) in points.iter().enumerate().skip(1).take(points.len() - 2) {
        let d = dist_to_segment(pp(*p), a, b);
        if d > maxd {
            maxd = d;
            idx = i;
        }
    }
    if maxd > eps {
        let mut left = simplify(&points[..=idx], eps);
        let right = simplify(&points[idx..], eps);
        left.pop();
        left.extend(right);
        left
    } else {
        vec![points[0], *points.last().unwrap()]
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        PPP.with(|p| p.set(ctx.pixels_per_point()));
        if self.first_frame {
            self.first_frame = false;
            if self.start_hidden {
                self.visible = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            }
        }
        self.handle_events(ctx);

        // Schließen blendet nur aus
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide_window(ctx);
        }

        // Anmerkungen verzögert sichern
        let now = ctx.input(|i| i.time);
        if let Some(d) = &self.doc {
            if d.changed && self.editing.is_none() && matches!(self.drag, Drag::None) {
                if now - d.changed_at > 1.0 {
                    self.flush(ctx);
                } else {
                    ctx.request_repaint_after(std::time::Duration::from_millis(1100));
                }
            }
        }
        self.sync_settings();
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if std::mem::take(&mut self.size_check) {
            // Ein unsichtbar erzeugtes Fenster kennt die Bildschirmskalierung noch nicht
            let (inner, mon) = ctx.input(|i| (i.viewport().inner_rect, i.viewport().monitor_size));
            if let (Some(r), Some(m)) = (inner, mon) {
                if r.width() < 900.0 || r.height() < 560.0 {
                    let size = vec2(1180.0f32.min(m.x * 0.9), 760.0f32.min(m.y * 0.85));
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(((m - size) / 2.0).to_pos2()));
                }
            }
        }
        self.handle_dropped_files(&ctx);
        self.toolbar(ui);
        self.status_bar(ui);
        if !self.s.hide_recent {
            self.recent_bar(ui);
        }
        let fill = if self.doc.is_some() { DESK } else { RAIL };
        egui::CentralPanel::default().frame(egui::Frame::new().fill(fill)).show(ui, |ui| {
            if self.doc.is_some() {
                self.canvas(ui);
            } else {
                self.welcome(ui);
            }
        });
        self.dialogs(&ctx);
        self.shortcuts(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        settings::set(self.s.clone());
    }
}

impl App {
    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let files: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if let Some(p) = files.last() {
            self.open_file(ctx, p);
        }
    }

    fn lang_switch(&mut self, lang: Lang) {
        self.s.lang = Some(lang);
        i18n::set(lang);
        self.tb_need.clear();
    }
}
