//! Auswahl-Overlay für macOS und Linux (egui): eingefrorener, abgedunkelter Bildschirm, je
//! Bildschirm ein Fenster. Wie unter Windows rasten Fenster beim Überfahren ein (Klick übernimmt
//! das ganze Fenster), aufgezogene Bereiche rasten an Kanten ein und lassen sich an acht Griffen
//! anpassen oder verschieben. Danach: Bearbeiten, Kopieren, Speichern.
//!
//! Läuft als eigener Prozess (`--capture`) und gibt das Ergebnis an Editor bzw. Hintergrundprozess weiter.

use super::grab::{self, Screens};
use crate::app::ui::{il_c, setup_fonts, setup_style, ACCENT, INK, IC_CLOSE, IC_COPY, IC_EDIT, IC_SAVE, IC_SCROLL, IC_VIDEO};
use crate::i18n::t;
use crate::{export, history, settings};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Key, Pos2, Rect, Stroke, StrokeKind, TextureHandle, Ui, ViewportBuilder, ViewportCommand, ViewportId};
use std::sync::{Arc, Mutex};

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

#[derive(Clone, Copy)]
enum Drag {
    None,
    Create { mon: usize, start: Pos2, moved: bool },
    Move { start: Pos2, orig: Rect },
    Resize { handle: u8, orig: Rect },
}

type Outcome = Option<(Action, Option<(usize, Rect)>)>;

struct Ov {
    scr: Arc<Screens>,
    tex: Vec<Option<TextureHandle>>,
    xs: Vec<f32>,
    ys: Vec<f32>,
    mode: Mode,
    default_action: Action,
    snap: bool,
    /// Gewählter Bereich (Bildschirm, Rechteck in Einheiten)
    sel: Option<(usize, Rect)>,
    hover: Option<(usize, Rect)>,
    drag: Drag,
    mouse: Option<Pos2>,
    alt: bool,
    result: Option<Action>,
    out: Arc<Mutex<Outcome>>,
    frame: u32,
    /// Wayland mit mehreren Bildschirmen: auf das Auswahlwerkzeug des Desktops ausweichen
    fallback: Arc<Mutex<bool>>,
}

const DIM: Color32 = Color32::from_black_alpha(140);
const DARK: Color32 = Color32::from_rgb(24, 26, 30);

fn norm(a: Pos2, b: Pos2) -> Rect {
    Rect::from_two_pos(a, b)
}

fn handles(r: Rect) -> [Pos2; 8] {
    let c = r.center();
    [
        r.left_top(),
        pos2(c.x, r.top()),
        r.right_top(),
        pos2(r.right(), c.y),
        r.right_bottom(),
        pos2(c.x, r.bottom()),
        r.left_bottom(),
        pos2(r.left(), c.y),
    ]
}

fn snap_val(v: f32, edges: &[f32], tol: f32) -> f32 {
    edges.iter().copied().filter(|e| (e - v).abs() <= tol).min_by(|a, b| (a - v).abs().total_cmp(&(b - v).abs())).unwrap_or(v)
}

impl Ov {
    fn new(scr: Arc<Screens>, mode: Mode, out: Arc<Mutex<Outcome>>, fallback: Arc<Mutex<bool>>) -> Ov {
        let s = settings::get();
        let mut xs = Vec::new();
        let mut ys = Vec::new();
        for r in scr.wins.iter().copied().chain(scr.mons.iter().map(|m| m.rect)) {
            xs.extend([r.left(), r.right()]);
            ys.extend([r.top(), r.bottom()]);
        }
        let mut ov = Ov {
            tex: (0..scr.mons.len()).map(|_| None).collect(),
            xs,
            ys,
            mode,
            default_action: if s.open_editor_after_capture { Action::Edit } else { Action::Copy },
            snap: s.window_snap && !scr.wins.is_empty(),
            sel: None,
            hover: None,
            drag: Drag::None,
            mouse: scr.pointer,
            alt: false,
            result: None,
            out,
            frame: 0,
            fallback,
            scr,
        };
        if let Some(p) = ov.mouse {
            ov.update_hover(p);
        }
        ov
    }

    // -----------------------------------------------------------------------
    // Auswahl-Logik (Einheiten des Bildschirms, wie grab.rs)

    fn mon_of(&self, p: Pos2) -> usize {
        self.scr.mon_at(p).unwrap_or_else(|| {
            // ausserhalb (z. B. beim Ziehen über den Rand): nächster Bildschirm
            (0..self.scr.mons.len()).min_by(|a, b| self.scr.mons[*a].rect.distance_to_pos(p).total_cmp(&self.scr.mons[*b].rect.distance_to_pos(p))).unwrap_or(0)
        })
    }

    fn update_hover(&mut self, p: Pos2) {
        let mon = self.mon_of(p);
        let mrect = self.scr.mons[mon].rect;
        let r = if self.snap { self.scr.wins.iter().find(|w| w.contains(p)).map(|w| w.intersect(mrect)) } else { None };
        self.hover = Some((mon, r.unwrap_or(mrect)));
    }

    fn snap_point(&self, p: Pos2) -> Pos2 {
        if !self.snap || self.alt {
            return p;
        }
        pos2(snap_val(p.x, &self.xs, 10.0), snap_val(p.y, &self.ys, 10.0))
    }

    fn clamp_to(&self, mon: usize, p: Pos2) -> Pos2 {
        self.scr.mons[mon].rect.clamp(p)
    }

    fn handle_at(&self, p: Pos2, k: f32) -> Option<u8> {
        let (_, r) = self.sel?;
        let tol = 9.0 * k;
        handles(r).iter().position(|h| (h.x - p.x).abs() <= tol && (h.y - p.y).abs() <= tol).map(|i| i as u8)
    }

    fn current(&self) -> Option<(usize, Rect)> {
        match self.drag {
            Drag::Create { mon, start, moved: true } => {
                let p = self.clamp_to(mon, self.snap_point(self.mouse.unwrap_or(start)));
                Some((mon, norm(start, p)))
            }
            Drag::Create { .. } => self.hover,
            _ => self.sel.or(self.hover),
        }
    }

    fn primary(&self) -> Action {
        match self.mode {
            Mode::Normal => self.default_action,
            Mode::Scroll => Action::Scroll,
            Mode::Video => Action::Video,
        }
    }

    fn finish(&mut self, a: Action) {
        if a != Action::Cancel && self.sel.is_none() {
            self.sel = self.hover;
        }
        if a == Action::Cancel || self.sel.is_some() {
            self.result = Some(a);
        }
    }

    fn on_down(&mut self, p: Pos2, k: f32) {
        if let Some((_, sel)) = self.sel {
            if let Some(h) = self.handle_at(p, k) {
                self.drag = Drag::Resize { handle: h, orig: sel };
                return;
            }
            if sel.contains(p) {
                self.drag = Drag::Move { start: p, orig: sel };
                return;
            }
            self.sel = None;
            self.update_hover(p);
        }
        let mon = self.mon_of(p);
        self.drag = Drag::Create { mon, start: self.snap_point(p), moved: false };
    }

    fn on_move(&mut self, p: Pos2) {
        match self.drag {
            Drag::Create { mon, start, moved: false } => {
                if (p - start).length() > 3.0 {
                    self.drag = Drag::Create { mon, start, moved: true };
                }
            }
            Drag::Move { start, orig } => {
                let Some((mon, _)) = self.sel else { return };
                let m = self.scr.mons[mon].rect;
                let mut r = orig.translate(p - start);
                r = r.translate(vec2((m.left() - r.left()).max(0.0) + (m.right() - r.right()).min(0.0), (m.top() - r.top()).max(0.0) + (m.bottom() - r.bottom()).min(0.0)));
                self.sel = Some((mon, r));
            }
            Drag::Resize { handle, orig } => {
                let Some((mon, _)) = self.sel else { return };
                let q = self.clamp_to(mon, self.snap_point(p));
                let (mut a, mut b) = (orig.min, orig.max);
                match handle {
                    0 => a = q,
                    1 => a.y = q.y,
                    2 => (b.x, a.y) = (q.x, q.y),
                    3 => b.x = q.x,
                    4 => b = q,
                    5 => b.y = q.y,
                    6 => (a.x, b.y) = (q.x, q.y),
                    _ => a.x = q.x,
                }
                self.sel = Some((mon, norm(a, b)));
            }
            Drag::Create { .. } => {}
            Drag::None => {
                if self.sel.is_none() {
                    self.update_hover(p);
                }
            }
        }
    }

    fn on_up(&mut self, p: Pos2) {
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Create { mon, start, moved } => {
                let r = if moved { norm(start, self.clamp_to(mon, self.snap_point(p))) } else { self.hover.map(|h| h.1).unwrap_or(self.scr.mons[mon].rect) };
                if r.width() >= 4.0 && r.height() >= 4.0 {
                    self.sel = Some((mon, r));
                }
            }
            Drag::Resize { .. } => {
                if self.sel.is_some_and(|(_, r)| r.width() < 4.0 || r.height() < 4.0) {
                    self.sel = None;
                    self.update_hover(p);
                }
            }
            _ => {}
        }
    }

    fn on_key(&mut self, key: Key, m: egui::Modifiers) {
        match key {
            Key::Escape => {
                if !matches!(self.drag, Drag::None) {
                    self.drag = Drag::None;
                } else {
                    self.finish(Action::Cancel);
                }
            }
            Key::Enter => {
                if self.sel.is_some() {
                    let a = self.primary();
                    self.finish(a);
                } else {
                    self.sel = self.hover;
                }
            }
            Key::C if m.command && self.mode == Mode::Normal => self.finish(Action::Copy),
            Key::S if m.command && self.mode == Mode::Normal => self.finish(Action::Save),
            Key::A if m.command => {
                let mon = self.mouse.map(|p| self.mon_of(p)).unwrap_or(0);
                self.sel = Some((mon, self.scr.mons[mon].rect));
            }
            Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown => {
                let Some((mon, mut r)) = self.sel else { return };
                let step = if m.command { 10.0 } else { 1.0 } / self.scr.mons[mon].scale;
                let d = match key {
                    Key::ArrowLeft => vec2(-step, 0.0),
                    Key::ArrowRight => vec2(step, 0.0),
                    Key::ArrowUp => vec2(0.0, -step),
                    _ => vec2(0.0, step),
                };
                if m.shift {
                    r.max = (r.max + d).max(r.min + vec2(4.0, 4.0));
                } else {
                    r = r.translate(d);
                }
                self.sel = Some((mon, r));
            }
            _ => {}
        }
    }

    // -----------------------------------------------------------------------
    // Ein Bildschirm-Fenster

    fn builder(&self, i: usize) -> ViewportBuilder {
        let m = &self.scr.mons[i];
        let b = ViewportBuilder::default()
            .with_title(format!("SpeedyCapture-Auswahl {i}"))
            .with_app_id("ch.sabineundmarc.speedycapture")
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_window_level(egui::WindowLevel::AlwaysOnTop);
        if cfg!(target_os = "macos") {
            // genau über dem Bildschirm (Fensterebene über der Menüleiste: mac.rs)
            b.with_position(m.rect.min).with_inner_size(m.rect.size())
        } else if self.scr.wayland {
            // Wayland: Position bestimmt der Compositor; Vollbild auf dem Bildschirm, auf dem das Fenster zuerst liegt
            b.with_position(m.rect.center() - vec2(60.0, 40.0)).with_inner_size(vec2(120.0, 80.0)).with_fullscreen(true)
        } else {
            // X11: genau über den Bildschirm legen (Pixel → Punkte), zusätzlich Vollbild für den Fenstermanager
            let k = crate::winsys::system_scale().max(0.5);
            b.with_position(m.rect.min / k).with_inner_size(m.rect.size() / k).with_fullscreen(true)
        }
    }

    fn monitor_ui(&mut self, ui: &mut Ui, i: usize) {
        let ctx = ui.ctx().clone();
        let vp = ctx.content_rect();
        let mrect = self.scr.mons[i].rect;
        let k = mrect.width() / vp.width().max(1.0);
        let to_g = |p: Pos2| mrect.min + (p - vp.min) * k;
        let to_l = |p: Pos2| vp.min + (p - mrect.min) / k;
        let to_l_rect = |r: Rect| Rect::from_min_max(to_l(r.min), to_l(r.max));

        // Wayland: Passt das Bild zum Bildschirm dieses Fensters? Sonst (mehrere Bildschirme) Desktop-Werkzeug
        if self.scr.wayland && self.frame == 3 {
            let (size, ppp) = ctx.input(|i| (i.viewport().monitor_size, i.viewport().native_pixels_per_point));
            if let (Some(sz), Some(ppp)) = (size, ppp) {
                let px = sz * ppp;
                if (px.x - mrect.width()).abs() > 2.0 || (px.y - mrect.height()).abs() > 2.0 {
                    *self.fallback.lock().unwrap() = true;
                    self.result = Some(Action::Cancel);
                }
            }
        }

        // --- Eingabe
        let over_bar = ctx.is_pointer_over_egui();
        let (pos, pressed, released, dbl, secondary, mods, keys) = ctx.input(|inp| {
            let keys: Vec<(Key, egui::Modifiers)> = inp.events.iter().filter_map(|e| match e {
                egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                _ => None,
            }).collect();
            (
                inp.pointer.latest_pos(),
                inp.pointer.primary_pressed(),
                inp.pointer.primary_released(),
                inp.pointer.button_double_clicked(egui::PointerButton::Primary),
                inp.pointer.secondary_clicked(),
                inp.modifiers,
                keys,
            )
        });
        self.alt = mods.alt;
        let dragging = !matches!(self.drag, Drag::None);
        if let Some(lp) = pos {
            // Nur das Fenster unter der Maus (oder das, in dem gezogen wird) bestimmt die Position
            if vp.contains(lp) || dragging {
                let g = to_g(lp);
                if self.mouse != Some(g) {
                    self.mouse = Some(g);
                    self.on_move(g);
                }
                if !over_bar || dragging {
                    if dbl && self.sel.is_some_and(|(_, r)| r.contains(g)) {
                        let a = self.primary();
                        self.finish(a);
                    } else if pressed && !over_bar {
                        // Ort des Drückens (bei schnellen Bewegungen liegt die aktuelle Position schon weiter)
                        let at = ctx.input(|i| i.pointer.press_origin()).filter(|p| vp.contains(*p)).map(to_g).unwrap_or(g);
                        self.on_down(at, k);
                        if at != g {
                            self.on_move(g);
                        }
                    }
                }
                // auch wenn Drücken und Loslassen im selben Bild ankommen (schneller Klick, Touchpad)
                if released && !matches!(self.drag, Drag::None) {
                    self.on_up(g);
                }
            }
        }
        if secondary {
            self.finish(Action::Cancel);
        }
        for (key, m) in keys {
            self.on_key(key, m);
        }

        // Mauszeiger
        if let Some(g) = self.mouse.filter(|_| pos.is_some_and(|p| vp.contains(p))) {
            let icon = match (self.drag, self.handle_at(g, k)) {
                (Drag::Move { .. }, _) => CursorIcon::Grabbing,
                (Drag::Resize { handle, .. }, _) | (Drag::None, Some(handle)) => match handle {
                    0 | 4 => CursorIcon::ResizeNwSe,
                    2 | 6 => CursorIcon::ResizeNeSw,
                    1 | 5 => CursorIcon::ResizeVertical,
                    _ => CursorIcon::ResizeHorizontal,
                },
                (Drag::None, None) if self.sel.is_some_and(|(_, r)| r.contains(g)) => CursorIcon::Move,
                _ => CursorIcon::Crosshair,
            };
            if !over_bar {
                ctx.set_cursor_icon(icon);
            }
        }

        // --- Zeichnen
        let painter = ui.painter().clone();
        if self.tex[i].is_none() {
            let img = &self.scr.mons[i].img;
            let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
            self.tex[i] = Some(ctx.load_texture(format!("mon{i}"), ci, egui::TextureOptions::LINEAR));
        }
        if let Some(tex) = &self.tex[i] {
            painter.image(tex.id(), vp, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        let selected = self.sel.is_some() && !matches!(self.drag, Drag::Create { .. });
        let cur = self.current().filter(|(m, _)| *m == i).map(|(_, r)| r);
        match cur {
            Some(r) => {
                let lr = to_l_rect(r).intersect(vp);
                // abdunkeln ausser dem Bereich
                for d in [
                    Rect::from_min_max(vp.min, pos2(vp.max.x, lr.min.y)),
                    Rect::from_min_max(pos2(vp.min.x, lr.max.y), vp.max),
                    Rect::from_min_max(pos2(vp.min.x, lr.min.y), pos2(lr.min.x, lr.max.y)),
                    Rect::from_min_max(pos2(lr.max.x, lr.min.y), pos2(vp.max.x, lr.max.y)),
                ] {
                    if d.is_positive() {
                        painter.rect_filled(d, 0.0, DIM);
                    }
                }
                let th = if selected || matches!(self.drag, Drag::Create { moved: true, .. }) { 2.0 } else { 3.0 };
                painter.rect_stroke(lr, 0.0, Stroke::new(th, ACCENT), StrokeKind::Outside);
                if selected {
                    for h in handles(lr) {
                        let hr = Rect::from_center_size(h, vec2(10.0, 10.0));
                        painter.rect_filled(hr, 1.0, ACCENT);
                        painter.rect_filled(hr.shrink(1.5), 1.0, Color32::WHITE);
                    }
                }
                // Grösse in Pixeln
                let sc = self.scr.mons[i].scale;
                let label = format!("{} × {}", (r.width() * sc).round(), (r.height() * sc).round());
                let galley = painter.layout_no_wrap(label, FontId::proportional(13.0), Color32::WHITE);
                let mut at = pos2(lr.min.x, lr.min.y - galley.size().y - 14.0);
                if at.y < vp.min.y + 2.0 {
                    at = lr.min + vec2(6.0, 6.0);
                }
                let bg = Rect::from_min_size(at, galley.size() + vec2(16.0, 8.0));
                painter.rect_filled(bg, 8.0, DARK);
                painter.galley(bg.min + vec2(8.0, 4.0), galley, Color32::WHITE);
            }
            None => {
                painter.rect_filled(vp, 0.0, DIM);
            }
        }

        // Hinweis oben auf dem Bildschirm mit der Maus, solange nichts gewählt ist
        let mouse_here = self.mouse.map(|g| self.mon_of(g) == i).unwrap_or(i == 0);
        if self.sel.is_none() && !matches!(self.drag, Drag::Create { moved: true, .. }) && mouse_here {
            let mac = cfg!(target_os = "macos");
            let text = match (self.mode, self.snap) {
                (Mode::Normal, true) if mac => t("Bereich aufziehen oder Fenster anklicken  ·  ⌥: ohne Einrasten  ·  Esc: Abbrechen", "Drag an area or click a window  ·  ⌥: no snapping  ·  Esc: cancel"),
                (Mode::Normal, true) => t("Bereich aufziehen oder Fenster anklicken  ·  Alt: ohne Einrasten  ·  Esc: Abbrechen", "Drag an area or click a window  ·  Alt: no snapping  ·  Esc: cancel"),
                (Mode::Normal, false) => t("Bereich aufziehen oder klicken für den ganzen Bildschirm  ·  Esc: Abbrechen", "Drag an area or click for the whole screen  ·  Esc: cancel"),
                (Mode::Scroll, _) => t("Scrolling-Screenshot: scrollbaren Bereich aufziehen  ·  Esc: Abbrechen", "Scrolling screenshot: drag the scrollable area  ·  Esc: cancel"),
                (Mode::Video, _) => t("Video: Bereich aufziehen oder Fenster anklicken  ·  Esc: Abbrechen", "Video: drag an area or click a window  ·  Esc: cancel"),
            };
            let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(14.0), Color32::from_rgb(240, 242, 245));
            let size = galley.size() + vec2(32.0, 16.0);
            let r = Rect::from_min_size(pos2(vp.center().x - size.x / 2.0, vp.min.y + 24.0), size);
            painter.rect(r, 12.0, DARK, Stroke::new(1.0, Color32::from_rgb(70, 74, 80)), StrokeKind::Inside);
            painter.galley(r.min + vec2(16.0, 8.0), galley, Color32::WHITE);
        }

        // Knopfleiste
        if let Some((m, r)) = self.sel.filter(|_| matches!(self.drag, Drag::None)) {
            if m == i {
                self.button_bar(&ctx, i, to_l_rect(r), vp);
            }
        }
        if !matches!(self.drag, Drag::None) || self.mouse.is_some() {
            ctx.request_repaint();
        }
    }

    fn button_bar(&mut self, ctx: &egui::Context, i: usize, sel: Rect, vp: Rect) {
        let defs: Vec<(Action, &str, &str)> = match self.mode {
            Mode::Normal => vec![(Action::Edit, IC_EDIT, t("Bearbeiten", "Edit")), (Action::Copy, IC_COPY, t("Kopieren", "Copy")), (Action::Save, IC_SAVE, t("Speichern", "Save")), (Action::Cancel, IC_CLOSE, "")],
            Mode::Scroll => vec![(Action::Scroll, IC_SCROLL, t("Scrollen starten", "Start scrolling")), (Action::Cancel, IC_CLOSE, "")],
            Mode::Video => vec![(Action::Video, IC_VIDEO, t("Aufnahme starten", "Start recording")), (Action::Cancel, IC_CLOSE, "")],
        };
        let primary = self.primary();
        let h = 54.0;
        let (pivot, at) = if sel.max.y + 10.0 + h <= vp.max.y {
            (Align2::CENTER_TOP, pos2(sel.center().x, sel.max.y + 10.0))
        } else if sel.min.y - 10.0 - h >= vp.min.y {
            (Align2::CENTER_BOTTOM, pos2(sel.center().x, sel.min.y - 10.0))
        } else {
            (Align2::CENTER_BOTTOM, pos2(sel.center().x, sel.max.y - 10.0))
        };
        let mut chosen = None;
        egui::Area::new(Id::unique(("bar", i))).order(egui::Order::Foreground).pivot(pivot).fixed_pos(at).constrain(true).show(ctx, |ui| {
            egui::Frame::new()
                .fill(Color32::WHITE)
                .stroke(Stroke::new(1.0, Color32::from_rgb(222, 224, 229)))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::same(5))
                .shadow(egui::Shadow { offset: [0, 3], blur: 12, spread: 0, color: Color32::from_black_alpha(90) })
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for (a, icon, label) in defs {
                            let is_primary = a == primary;
                            let fg = if is_primary { Color32::WHITE } else { INK };
                            let mut b = egui::Button::new(il_c(icon, label, fg)).min_size(vec2(if label.is_empty() { 34.0 } else { 0.0 }, 34.0)).corner_radius(10);
                            b = if is_primary { b.fill(ACCENT) } else { b.fill(Color32::WHITE).stroke(Stroke::NONE) };
                            if ui.add(b).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                chosen = Some(a);
                            }
                        }
                    });
                });
        });
        if let Some(a) = chosen {
            self.finish(a);
        }
    }
}

impl eframe::App for Ov {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.frame += 1;
        #[cfg(target_os = "macos")]
        if self.frame <= 3 {
            // Fenster über Menüleiste und Dock heben, Tastatur übernehmen
            super::mac::raise_overlay_windows();
        }
        self.monitor_ui(ui, 0);
        for i in 1..self.scr.mons.len() {
            let b = self.builder(i);
            ctx.show_viewport_immediate(ViewportId::from_hash_of(("speedycapture-mon", i)), b, |ui, _| self.monitor_ui(ui, i));
        }
        if let Some(a) = self.result {
            *self.out.lock().unwrap() = Some((a, self.sel));
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 1.0]
    }
}

/// Auswahl-Prozess: abgreifen, wählen, weitergeben.
pub fn run(mode: Mode, from_editor: bool) -> eframe::Result {
    // Nur eine Auswahl gleichzeitig (Taste mehrfach gedrückt)
    let Some(_lock) = super::claim(super::OVERLAY) else {
        return Ok(());
    };
    if mode != Mode::Normal {
        // Scrolling-Screenshot und Video folgen in einer späteren Version
        notify_editor_restore(from_editor);
        message(t(
            "Scrolling-Screenshots und Videos gibt es auf diesem System noch nicht – sie folgen in einer späteren Version.",
            "Scrolling screenshots and videos are not available on this system yet – they will follow in a later version.",
        ));
        super::release(super::OVERLAY);
        return Ok(());
    }
    let scr = match grab::grab() {
        Ok(s) if !s.mons.is_empty() => Arc::new(s),
        Ok(_) => {
            notify_editor_restore(from_editor);
            super::release(super::OVERLAY);
            return Ok(());
        }
        Err(e) => {
            notify_editor_restore(from_editor);
            #[cfg(target_os = "macos")]
            super::mac::explain_capture_error(&e);
            #[cfg(not(target_os = "macos"))]
            message(&e);
            super::release(super::OVERLAY);
            return Ok(());
        }
    };

    let out: Arc<Mutex<Outcome>> = Arc::new(Mutex::new(None));
    let fallback = Arc::new(Mutex::new(false));
    #[cfg(target_os = "macos")]
    super::mac::overlay_process_setup();
    let res = {
        let ov = Ov::new(scr.clone(), mode, out.clone(), fallback.clone());
        let viewport = ov.builder(0).with_active(true);
        let options = eframe::NativeOptions { viewport, persist_window: false, centered: false, run_and_return: true, ..Default::default() };
        eframe::run_native(
            "SpeedyCapture-Auswahl",
            options,
            Box::new(move |cc| {
                setup_fonts(&cc.egui_ctx);
                setup_style(&cc.egui_ctx);
                cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
                Ok(Box::new(ov))
            }),
        )
    };
    super::release(super::OVERLAY);

    #[cfg(target_os = "linux")]
    let default = if settings::get().open_editor_after_capture { Action::Edit } else { Action::Copy };
    if *fallback.lock().unwrap() {
        // Wayland mit mehreren Bildschirmen: Auswahl mit dem Werkzeug des Desktops
        #[cfg(target_os = "linux")]
        match grab::portal::interactive() {
            Ok(Some(img)) => deliver(img, default, from_editor),
            Ok(None) => notify_editor_restore(from_editor),
            Err(e) => {
                notify_editor_restore(from_editor);
                message(&e);
            }
        }
        return res;
    }
    let outcome = out.lock().unwrap().take();
    match outcome {
        Some((action, Some((mon, r)))) if action != Action::Cancel => {
            let img = scr.crop(mon, r);
            drop(scr);
            deliver(img, action, from_editor);
        }
        _ => notify_editor_restore(from_editor),
    }
    res
}

fn notify_editor_restore(from_editor: bool) {
    if from_editor {
        super::send(super::EDITOR, "restore");
    }
}

/// Meldung ohne Editor-Fenster
pub fn message(text: &str) {
    rfd::MessageDialog::new().set_title("SpeedyCapture").set_description(text).set_level(rfd::MessageLevel::Info).show();
}

/// Aufnahme weitergeben: Verlauf, Zwischenablage, automatisch speichern, Editor bzw. Speichern-Dialog.
fn deliver(img: image::RgbaImage, action: Action, from_editor: bool) {
    let s = settings::get();
    let id = history::new_id();
    let stored = history::store(&id, &img, s.history_max).is_ok();
    let copy = action == Action::Copy || (action == Action::Edit && s.copy_after_capture);
    if s.autosave {
        let dir = s.autosave_dir.clone().unwrap_or_else(|| crate::winsys::pictures_dir().join("Screenshots"));
        let _ = std::fs::create_dir_all(&dir);
        let p = export::unique_path(&dir, &history::file_stem(&id), s.autosave_format.ext());
        if let Err(e) = export::save_image(&img, &p) {
            message(&e);
        }
    }
    match action {
        Action::Edit if stored => super::show_editor(&format!("open {id}")),
        Action::Save => {
            if let Some(p) = export::save_dialog(&history::file_stem(&id), s.last_dir.as_deref()) {
                if let Err(e) = export::save_image(&img, &p) {
                    message(&e);
                }
            }
            super::send(super::EDITOR, &format!("added {id}"));
            notify_editor_restore(from_editor);
        }
        _ => {
            super::send(super::EDITOR, &format!("added {id}"));
            notify_editor_restore(from_editor);
        }
    }
    if copy {
        match export::copy_image(&img) {
            Ok(()) => {
                super::send(super::EDITOR, &format!("status {}", t("In die Zwischenablage kopiert.", "Copied to the clipboard.")));
            }
            Err(e) => message(&e),
        }
    }
}
