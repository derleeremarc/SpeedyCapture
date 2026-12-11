//! Leisten, Verlaufsleiste, Dialoge und Stil – angelehnt an SpeedyPDF.
//!
//! Gestaltung: kühle, ruhige Arbeitsflächen; der Screenshot liegt auf einem
//! dunklen „Leuchttisch“. Türkis kennzeichnet nur den aktiven Zustand.

use super::*;
use egui::text::LayoutJob;
use egui::{Align, Align2, Button, CornerRadius, FontFamily, FontId, Frame, Id, Layout, Margin, RichText, TextFormat, TextStyle, WidgetText};

// ---------------------------------------------------------------------------
// Farben

pub const ACCENT: Color32 = Color32::from_rgb(0, 150, 155);
pub const ACCENT_DARK: Color32 = Color32::from_rgb(0, 122, 127);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(224, 244, 245);
pub const INK: Color32 = Color32::from_rgb(35, 38, 43);
pub const MUTED: Color32 = Color32::from_rgb(107, 112, 121);
pub const LINE: Color32 = Color32::from_rgb(222, 224, 229);
pub const CHROME: Color32 = Color32::from_rgb(247, 248, 250);
pub const RAIL: Color32 = Color32::from_rgb(237, 238, 242);
pub const SEGMENT: Color32 = Color32::from_rgb(232, 234, 238);
pub const HOVER: Color32 = Color32::from_rgb(232, 234, 238);
pub const DESK: Color32 = Color32::from_rgb(59, 63, 70);
pub const RED: Color32 = Color32::from_rgb(198, 40, 40);

// ---------------------------------------------------------------------------
// Symbole (Segoe Fluent Icons / MDL2)

/// Symbole: Segoe Fluent Icons / MDL2 (Windows), Material Icons (macOS, Linux; mitgeliefert)
macro_rules! icon {
    ($name:ident, $win:literal, $other:literal) => {
        #[cfg(windows)]
        #[allow(dead_code)]
        pub const $name: &str = $win;
        #[cfg(not(windows))]
        #[allow(dead_code)]
        pub const $name: &str = $other;
    };
}
/// Scrolling-Screenshot und Video (unter macOS/Linux noch nicht verfügbar)
pub const EXTRA_MODES: bool = cfg!(windows);

icon!(IC_CAMERA, "\u{E722}", "\u{E412}");
icon!(IC_MORE, "\u{E712}", "\u{E5D3}");
icon!(IC_SCROLL, "\u{E8CB}", "\u{E8D5}");
icon!(IC_VIDEO, "\u{E714}", "\u{E04B}");
icon!(IC_OPEN, "\u{E8E5}", "\u{E2C8}");
icon!(IC_COPY, "\u{E8C8}", "\u{E14D}");
icon!(IC_SAVE, "\u{E74E}", "\u{E161}");
icon!(IC_SELECT, "\u{E8B0}", "\u{E913}");
icon!(IC_MARKER, "\u{E7E6}", "\u{E25F}");
icon!(IC_PEN, "\u{E76D}", "\u{E3C9}");
icon!(IC_TEXT, "\u{E8D2}", "\u{E262}");
icon!(IC_CALLOUT, "\u{E90A}", "\u{E0CB}");
icon!(IC_CROP, "\u{E7A8}", "\u{E3BE}");
icon!(IC_BAKE, "\u{E72E}", "\u{E897}");
icon!(IC_CHECK, "\u{E73E}", "\u{E5CA}");
icon!(IC_ARROW, "\u{E72A}", "\u{E0B2}");
icon!(IC_RECT, "\u{E739}", "\u{E3C1}");
icon!(IC_ELLIPSE, "\u{EA3A}", "\u{E836}");
icon!(IC_COVER, "\u{E73B}", "\u{E047}");
icon!(IC_BLUR, "\u{EB42}", "\u{E3A5}");
icon!(IC_UNDO, "\u{E7A7}", "\u{E166}");
icon!(IC_REDO, "\u{E7A6}", "\u{E15A}");
icon!(IC_DELETE, "\u{E74D}", "\u{E872}");
icon!(IC_SETTINGS, "\u{E713}", "\u{E8B8}");
icon!(IC_FOLDER, "\u{E838}", "\u{E2C7}");
icon!(IC_INFO, "\u{E946}", "\u{E88E}");
icon!(IC_LANG, "\u{F2B7}", "\u{E8E2}");
icon!(IC_FIT, "\u{E9A6}", "\u{EA10}");
icon!(IC_ZOOM_IN, "\u{E8A3}", "\u{E8FF}");
icon!(IC_ZOOM_OUT, "\u{E71F}", "\u{E900}");
icon!(IC_HIDE, "\u{E70D}", "\u{E313}");
icon!(IC_SHOW, "\u{E70E}", "\u{E316}");
icon!(IC_POWER, "\u{E7E8}", "\u{E8AC}");
icon!(IC_KEYBOARD, "\u{E765}", "\u{E312}");
icon!(IC_PASTE, "\u{E77F}", "\u{E14F}");
icon!(IC_CLOSE, "\u{E711}", "\u{E5CD}");
icon!(IC_EDIT, "\u{E70F}", "\u{E3C9}");

fn icon_family() -> FontFamily {
    FontFamily::Name("icons".into())
}

/// Symbol + Text in einer Zeile.
pub fn il(icon: &str, text: &str) -> WidgetText {
    il_c(icon, text, INK)
}

pub fn il_c(icon: &str, text: &str, color: Color32) -> WidgetText {
    let mut job = LayoutJob::default();
    job.append(icon, 0.0, TextFormat { font_id: FontId::new(15.0, icon_family()), color, valign: Align::Center, ..Default::default() });
    if !text.is_empty() {
        job.append(text, 7.0, TextFormat { font_id: FontId::proportional(14.0), color, valign: Align::Center, ..Default::default() });
    }
    job.into()
}

/// Symbol „Überdecken“ wie in SpeedyPDF: Textzeilen, deren rechte Hälfte von einem
/// Block verdeckt ist. Selbst gezeichnet (Maske, wird eingefärbt), weil die
/// Symbolschriften nichts Passendes haben.
fn cover_icon(ctx: &egui::Context) -> TextureHandle {
    let id = Id::unique("cover_icon_tex");
    if let Some(t) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return t;
    }
    const N: usize = 96; // Raster 24×24 mit 4-fachem Supersampling
    const SS: usize = 4;
    let inside = |x: f32, y: f32| -> bool {
        // Block über der rechten Hälfte der mittleren Zeilen (mit kleinem Abstand rundherum)
        let block = (11.5..=21.5).contains(&x) && (7.0..=17.0).contains(&y);
        if block {
            return true;
        }
        if (10.0..=23.0).contains(&x) && (5.5..=18.5).contains(&y) {
            return false; // Lücke um den Block
        }
        // Textzeilen: oberste und unterste laufen durch, die mittleren verschwinden unter dem Block
        let lines: [(f32, f32); 5] = [(3.5, 21.5), (8.5, 21.5), (12.0, 21.5), (15.5, 21.5), (20.5, 14.0)];
        lines.iter().any(|&(ly, end)| x >= 2.5 && x <= end && (y - ly).abs() <= 0.9)
    };
    let mut px = Vec::with_capacity(N * N);
    for py in 0..N {
        for pxx in 0..N {
            let mut hits = 0;
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = (pxx as f32 + (sx as f32 + 0.5) / SS as f32) * 24.0 / N as f32;
                    let y = (py as f32 + (sy as f32 + 0.5) / SS as f32) * 24.0 / N as f32;
                    if inside(x, y) {
                        hits += 1;
                    }
                }
            }
            let a = (hits * 255 / (SS * SS)) as u8;
            px.push(Color32::from_rgba_premultiplied(a, a, a, a));
        }
    }
    let t = ctx.load_texture("cover_icon", ColorImage::new([N, N], px), TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

/// Knopfinhalt mit dem Überdecken-Symbol (Größe `s`) und optionalem Text.
fn cover_button<'a>(ctx: &egui::Context, s: f32, text: &str, color: Color32) -> Button<'a> {
    let img = egui::Image::new(&cover_icon(ctx)).fit_to_exact_size(vec2(s, s)).tint(color);
    if text.is_empty() {
        Button::image(img)
    } else {
        Button::image_and_text(img, RichText::new(text).size(14.0).color(color))
    }
}

fn icon_btn(ui: &mut Ui, icon: &str, tip: &str, enabled: bool) -> egui::Response {
    ui.add_enabled(enabled, Button::new(il(icon, "")).min_size(vec2(32.0, 30.0))).on_hover_text(tip)
}

fn heading(text: &str) -> RichText {
    RichText::new(text).family(FontFamily::Name("strong".into())).size(17.0).color(INK)
}

fn vsep(ui: &mut Ui) {
    ui.add_space(4.0);
    let (r, _) = ui.allocate_exact_size(vec2(1.0, 22.0), Sense::hover());
    ui.painter().rect_filled(r, 0.0, LINE);
    ui.add_space(4.0);
}

fn primary(icon: &str, text: &str) -> Button<'static> {
    Button::new(il_c(icon, text, Color32::WHITE)).fill(ACCENT)
}

pub fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let (ui_font, strong_font, icon_font, symbol_font) = system_fonts();
    if let Some(b) = ui_font {
        fonts.font_data.insert("ui".into(), Arc::new(b));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "ui".into());
    }
    let prop: Vec<String> = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut strong = prop.clone();
    if let Some(b) = strong_font {
        fonts.font_data.insert("strong".into(), Arc::new(b));
        strong.insert(0, "strong".into());
    }
    fonts.families.insert(FontFamily::Name("strong".into()), strong);
    let mut icons = prop.clone();
    if let Some(b) = icon_font {
        fonts.font_data.insert("icons".into(), Arc::new(b));
        icons.insert(0, "icons".into());
    }
    fonts.families.insert(FontFamily::Name("icons".into()), icons);
    // Anmerkungstext: dieselbe Schrift wie beim Einbrennen
    let mut annot = prop.clone();
    if let Some(b) = render::font_bytes() {
        fonts.font_data.insert("annot".into(), Arc::new(egui::FontData::from_static(b)));
        annot.insert(0, "annot".into());
    }
    fonts.families.insert(FontFamily::Name("annot".into()), annot);
    if let Some(b) = symbol_font {
        fonts.font_data.insert("symbols".into(), Arc::new(b));
        fonts.families.entry(FontFamily::Proportional).or_default().push("symbols".into());
    }
    ctx.set_fonts(fonts);
}

type Fonts = (Option<egui::FontData>, Option<egui::FontData>, Option<egui::FontData>, Option<egui::FontData>);

/// Oberfläche, fett, Symbole, Sonderzeichen
#[cfg(windows)]
fn system_fonts() -> Fonts {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let fdir = PathBuf::from(windir).join("Fonts");
    let read = |names: &[&str]| names.iter().find_map(|n| std::fs::read(fdir.join(n)).ok()).map(egui::FontData::from_owned);
    (read(&["SegUIVar.ttf", "segoeui.ttf"]), read(&["segoeuib.ttf"]), read(&["SegoeIcons.ttf", "segmdl2.ttf"]), read(&["seguisym.ttf"]))
}

/// macOS: San Francisco; Symbole: mitgelieferte Material Icons; ⌘ ⇧ ⌥ aus Apple Symbols
#[cfg(target_os = "macos")]
fn system_fonts() -> Fonts {
    let ui = std::fs::read("/System/Library/Fonts/SFNS.ttf").or_else(|_| std::fs::read("/System/Library/Fonts/Helvetica.ttc")).ok();
    (
        ui.map(egui::FontData::from_owned),
        Some(egui::FontData::from_static(include_bytes!("../../assets/fonts/LiberationSans-Bold.ttf"))),
        Some(egui::FontData::from_static(include_bytes!("../../assets/fonts/MaterialIcons-Regular.ttf"))),
        std::fs::read("/System/Library/Fonts/Apple Symbols.ttf").ok().map(egui::FontData::from_owned),
    )
}

/// Linux: Standardschrift des Systems (fontconfig), sonst Noto/DejaVu, sonst Liberation Sans
#[cfg(target_os = "linux")]
fn system_fonts() -> Fonts {
    let ui = std::process::Command::new("fc-match")
        .args(["-f", "%{file}", "sans-serif:style=Regular"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .into_iter()
        .chain(
            [
                "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
                "/usr/share/fonts/noto/NotoSans-Regular.ttf",
                "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                "/usr/share/fonts/dejavu/DejaVuSans.ttf",
            ]
            .map(String::from),
        )
        .filter(|p| p.ends_with(".ttf") || p.ends_with(".otf"))
        .find_map(|p| std::fs::read(p).ok())
        .unwrap_or_else(|| include_bytes!("../../assets/fonts/LiberationSans-Regular.ttf").to_vec());
    let symbols = ["/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "/usr/share/fonts/dejavu/DejaVuSans.ttf"].iter().find_map(|p| std::fs::read(p).ok());
    (
        Some(egui::FontData::from_owned(ui)),
        Some(egui::FontData::from_static(include_bytes!("../../assets/fonts/LiberationSans-Bold.ttf"))),
        Some(egui::FontData::from_static(include_bytes!("../../assets/fonts/MaterialIcons-Regular.ttf"))),
        symbols.map(egui::FontData::from_owned),
    )
}

pub fn setup_style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Light);
    ctx.style_mut_of(egui::Theme::Light, |s| {
        s.spacing.item_spacing = vec2(6.0, 4.0);
        s.spacing.button_padding = vec2(8.0, 5.0);
        s.spacing.interact_size.y = 28.0;
        s.spacing.menu_margin = Margin::same(6);
        s.text_styles.insert(TextStyle::Body, FontId::proportional(14.0));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(14.0));
        s.text_styles.insert(TextStyle::Small, FontId::proportional(12.0));
        s.text_styles.insert(TextStyle::Heading, FontId::new(20.0, FontFamily::Name("strong".into())));

        let v = &mut s.visuals;
        v.panel_fill = CHROME;
        v.window_fill = Color32::WHITE;
        v.extreme_bg_color = Color32::WHITE;
        v.faint_bg_color = RAIL;
        v.hyperlink_color = ACCENT;
        v.window_corner_radius = CornerRadius::same(10);
        v.menu_corner_radius = CornerRadius::same(8);
        v.window_stroke = Stroke::new(1.0, LINE);
        v.selection.bg_fill = ACCENT_SOFT;
        v.selection.stroke = Stroke::new(1.5, ACCENT);
        v.text_cursor.stroke = Stroke::new(2.0, ACCENT);

        let r6 = CornerRadius::same(6);
        let w = &mut v.widgets;
        w.noninteractive.fg_stroke = Stroke::new(1.0, INK);
        w.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        w.noninteractive.corner_radius = r6;

        w.inactive.weak_bg_fill = Color32::TRANSPARENT;
        w.inactive.bg_fill = SEGMENT;
        w.inactive.bg_stroke = Stroke::NONE;
        w.inactive.fg_stroke = Stroke::new(1.0, INK);
        w.inactive.corner_radius = r6;

        w.hovered.weak_bg_fill = HOVER;
        w.hovered.bg_fill = HOVER;
        w.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(205, 208, 214));
        w.hovered.fg_stroke = Stroke::new(1.5, INK);
        w.hovered.corner_radius = r6;
        w.hovered.expansion = 0.0;

        w.active.weak_bg_fill = LINE;
        w.active.bg_fill = LINE;
        w.active.bg_stroke = Stroke::new(1.0, Color32::from_rgb(190, 194, 201));
        w.active.fg_stroke = Stroke::new(1.5, INK);
        w.active.corner_radius = r6;
        w.active.expansion = 0.0;

        w.open.weak_bg_fill = HOVER;
        w.open.bg_fill = HOVER;
        w.open.corner_radius = r6;
    });
}

/// Werkzeuge: (Werkzeug, Symbol, Deutsch, Englisch, Taste)
const TOOLS: [(Tool, &str, &str, &str, &str); 11] = [
    (Tool::Select, IC_SELECT, "Auswählen", "Select", "V"),
    (Tool::Crop, IC_CROP, "Zuschneiden", "Crop", "C"),
    (Tool::Marker, IC_MARKER, "Markieren", "Highlight", "M"),
    (Tool::Pen, IC_PEN, "Stift", "Pen", "P"),
    (Tool::Text, IC_TEXT, "Text", "Text", "T"),
    (Tool::Callout, IC_CALLOUT, "Hinweis", "Callout", "H"),
    (Tool::Arrow, IC_ARROW, "Pfeil", "Arrow", "A"),
    (Tool::Rect, IC_RECT, "Box", "Box", "R"),
    (Tool::Ellipse, IC_ELLIPSE, "Rund", "Round", "E"),
    (Tool::Cover, IC_COVER, "Überdecken", "Cover", "D"),
    (Tool::Blur, IC_BLUR, "Weichzeichnen", "Blur", "B"),
];

const SLIDER_W: f32 = 120.0;

/// Bildschirmskalierung des Systems (Standardgrößen sind Bildpixel)
fn sys_scale() -> f32 {
    #[cfg(windows)]
    return (unsafe { windows::Win32::UI::HiDpi::GetDpiForSystem() } as f32 / 96.0).max(1.0);
    #[cfg(not(windows))]
    return crate::winsys::system_scale();
}

/// Standardgrößen (Mitte der Regler): Strich, Text, Textmarker – wie die Vorgaben
/// in den Einstellungen, auf die Bildschirmskalierung umgerechnet
fn std_sizes() -> (f32, f32, f32) {
    let s = sys_scale();
    let d = settings::Settings::default();
    (d.width * s, d.text_size * s, d.hl_width * s)
}

/// Weichzeichnen: 5 feste Stufen, Standard in der Mitte
pub fn blur_steps() -> [f32; 5] {
    let s = sys_scale() / 2.0;
    [4.0 * s, 7.0 * s, 10.0 * s, 14.0 * s, 20.0 * s].map(|v| v.max(1.0).round())
}

// ===========================================================================

impl App {
    pub(super) fn toolbar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        egui::Panel::top("toolbar").frame(Frame::new().fill(CHROME).inner_margin(Margin::symmetric(10, 7))).show(ui, |ui| {
            let full = ui.available_rect_before_wrap();
            let row = Rect::from_min_size(full.min, vec2(full.width(), 30.0));
            // Rechte Gruppe zuerst: Sie bekommt immer ihren Platz.
            let right_w = ui
                .scope_builder(egui::UiBuilder::new().max_rect(row).layout(Layout::right_to_left(Align::Center)), |ui| self.toolbar_right(ui))
                .response
                .rect
                .width();
            let left_rect = Rect::from_min_max(row.min, pos2((row.max.x - right_w - 12.0).max(row.min.x), row.max.y));
            // Stufen, bis alles Platz hat (Breiten werden je Werkzeug gemessen):
            // 0 alle Beschriftungen · 1 keine Beschriftungen · 2 ohne Größenregler ·
            // 3 ohne Scrolling/Kopieren/Speichern (im Katzen-Menü) · 4 Optionen im Aufklappmenü
            let avail = left_rect.width();
            let tool = self.options_tool();
            let stage = (0..=4u8).find(|s| self.tb_need.get(&(*s, tool)).is_none_or(|n| *n <= avail)).unwrap_or(4);
            let used = ui
                .scope_builder(egui::UiBuilder::new().max_rect(left_rect).layout(Layout::left_to_right(Align::Center)), |ui| {
                    ui.set_clip_rect(left_rect.intersect(ui.clip_rect()));
                    self.toolbar_left(ui, stage);
                })
                .response
                .rect
                .width();
            let old = self.tb_need.insert((stage, tool), used);
            if old.is_none_or(|o| (o - used).abs() > 0.5) {
                ctx.request_repaint();
            }
        });
    }

    /// Werkzeug, dessen Optionen angezeigt werden (ausgewähltes Element hat Vorrang)
    fn options_tool(&self) -> Tool {
        if self.tool == Tool::Crop {
            return Tool::Crop;
        }
        self.selected.and_then(|id| self.item(id)).map(Self::tool_of).unwrap_or(self.tool)
    }

    fn toolbar_right(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if icon_btn(ui, IC_SETTINGS, t("Einstellungen", "Settings"), true).clicked() {
            self.open_settings();
        }
        vsep(ui);
        if icon_btn(ui, IC_REDO, t("Wiederholen (Strg+Y)", "Redo (Ctrl+Y)"), !self.redo.is_empty()).clicked() {
            self.undo_redo(&ctx, false);
        }
        if icon_btn(ui, IC_UNDO, t("Rückgängig (Strg+Z)", "Undo (Ctrl+Z)"), !self.undo.is_empty()).clicked() {
            self.undo_redo(&ctx, true);
        }
        if let Some(id) = self.selected.filter(|_| self.tool != Tool::Crop) {
            if icon_btn(ui, IC_DELETE, t("Ausgewählte Anmerkung löschen (Entf)", "Delete selected annotation (Del)"), true).clicked() {
                self.delete_item(&ctx, id);
            }
            if icon_btn(ui, IC_BAKE, t("Einbacken – fest ins Bild übernehmen, nicht mehr verschiebbar (Strg+B)", "Bake in – merge into the image so it can no longer be moved (Ctrl+B)"), true).clicked() {
                self.bake(&ctx, Some(id));
            }
        }
    }

    fn toolbar_left(&mut self, ui: &mut Ui, stage: u8) {
        let ctx = ui.ctx().clone();
        let labels = stage == 0;
        self.cat_menu(ui);
        ui.add_space(2.0);
        let lbl = |de: &'static str, en: &'static str| if labels { t(de, en) } else { "" };
        if ui
            .add(primary(IC_CAMERA, lbl("Screenshot", "Screenshot")).min_size(vec2(32.0, 30.0)))
            .on_hover_text(format!("{} ({})", t("Neuer Screenshot", "New screenshot"), self.s.hotkey_capture.label()))
            .clicked()
        {
            self.start_capture(&ctx, tray::Cmd::Capture);
        }
        let has_doc = self.doc.is_some();
        if stage <= 2 && EXTRA_MODES {
            if ui
                .add(Button::new(il(IC_SCROLL, lbl("Scrolling", "Scrolling"))).min_size(vec2(32.0, 30.0)))
                .on_hover_text(format!("{} ({})", t("Scrolling-Screenshot", "Scrolling screenshot"), self.s.hotkey_scroll.label()))
                .clicked()
            {
                self.start_capture(&ctx, tray::Cmd::Scroll);
            }
            if ui
                .add(Button::new(il(IC_VIDEO, lbl("Video", "Video"))).min_size(vec2(32.0, 30.0)))
                .on_hover_text(format!("{} ({})", t("Video aufnehmen", "Record video"), self.s.hotkey_video.label()))
                .clicked()
            {
                self.start_capture(&ctx, tray::Cmd::Video);
            }
            vsep(ui);
            if ui
                .add_enabled(has_doc, Button::new(il(IC_COPY, lbl("Kopieren", "Copy"))).min_size(vec2(32.0, 30.0)))
                .on_hover_text(t("Bild mit Anmerkungen in die Zwischenablage kopieren (Strg+C)", "Copy image with annotations to the clipboard (Ctrl+C)"))
                .clicked()
            {
                self.copy();
            }
            if ui
                .add_enabled(has_doc, Button::new(il(IC_SAVE, lbl("Speichern", "Save"))).min_size(vec2(32.0, 30.0)))
                .on_hover_text(t("Als Bild speichern (Strg+S)", "Save as image (Ctrl+S)"))
                .clicked()
            {
                self.save_as();
            }
            vsep(ui);
        } else {
            vsep(ui);
        }
        ui.add_enabled_ui(has_doc, |ui| {
            self.tool_segment(ui, labels);
            if stage <= 3 {
                self.tb_sliders = stage <= 1;
                self.tool_options(ui);
            } else if self.options_tool() != Tool::Select {
                vsep(ui);
                self.tb_sliders = true;
                egui::containers::menu::MenuButton::from_button(Button::new(il(IC_MORE, "")).min_size(vec2(32.0, 30.0)))
                    .ui(ui, |ui| {
                        ui.horizontal(|ui| self.tool_options(ui));
                    })
                    .0
                    .on_hover_text(t("Farbe und Größe", "Colour and size"));
            }
        });
    }

    fn cat_menu(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let btn = match &self.logo {
            Some(tex) => Button::image(egui::Image::new(tex).fit_to_exact_size(vec2(24.0, 24.0))),
            None => Button::new(il("\u{E700}", "")),
        };
        egui::containers::menu::MenuButton::from_button(btn.min_size(vec2(36.0, 30.0)))
            .ui(ui, |ui| {
                ui.set_min_width(260.0);
                if ui.button(il(IC_CAMERA, &format!("{}   ({})", t("Screenshot", "Screenshot"), self.s.hotkey_capture.label()))).clicked() {
                    ui.close();
                    self.start_capture(&ctx, tray::Cmd::Capture);
                }
                if EXTRA_MODES && ui.button(il(IC_SCROLL, &format!("{}   ({})", t("Scrolling-Screenshot", "Scrolling screenshot"), self.s.hotkey_scroll.label()))).clicked() {
                    ui.close();
                    self.start_capture(&ctx, tray::Cmd::Scroll);
                }
                if EXTRA_MODES && ui.button(il(IC_VIDEO, &format!("{}   ({})", t("Video aufnehmen", "Record video"), self.s.hotkey_video.label()))).clicked() {
                    ui.close();
                    self.start_capture(&ctx, tray::Cmd::Video);
                }
                ui.separator();
                if ui.button(il(IC_OPEN, t("Bild öffnen …", "Open image …"))).clicked() {
                    ui.close();
                    self.dialog_open(&ctx);
                }
                if ui.add_enabled(self.doc.is_some(), Button::new(il(IC_PASTE, t("Bild aus Zwischenablage einfügen   (Strg+V)", "Paste image from clipboard   (Ctrl+V)")))).clicked() {
                    ui.close();
                    self.paste_into(&ctx);
                }
                if ui.button(il(IC_PASTE, t("Zwischenablage als neuen Screenshot   (Strg+Umschalt+V)", "Clipboard as new screenshot   (Ctrl+Shift+V)"))).clicked() {
                    ui.close();
                    self.paste_image(&ctx);
                }
                let has_items = self.doc.as_ref().is_some_and(|d| !d.items.is_empty());
                if ui
                    .add_enabled(has_items, Button::new(il(IC_BAKE, t("Alle Anmerkungen einbacken", "Bake in all annotations"))))
                    .on_hover_text(t(
                        "Alle Anmerkungen fest ins Bild übernehmen – sie lassen sich danach nicht mehr verschieben (Rückgängig geht weiterhin)",
                        "Merge all annotations into the image – they can no longer be moved afterwards (Undo still works)",
                    ))
                    .clicked()
                {
                    ui.close();
                    self.bake(&ctx, None);
                }
                ui.add_enabled_ui(self.doc.is_some(), |ui| {
                    if ui.button(il(IC_COPY, t("Kopieren", "Copy"))).clicked() {
                        ui.close();
                        self.copy();
                    }
                    if ui.button(il(IC_SAVE, t("Speichern unter …", "Save as …"))).clicked() {
                        ui.close();
                        self.save_as();
                    }
                });
                if ui.button(il(IC_FOLDER, t("Verlaufsordner öffnen", "Open history folder"))).clicked() {
                    ui.close();
                    let _ = std::fs::create_dir_all(history::dir());
                    winsys::shell_open(&history::dir().display().to_string());
                }
                if EXTRA_MODES && ui.button(il(IC_FOLDER, t("Videoordner öffnen", "Open video folder"))).clicked() {
                    ui.close();
                    let dir = self.s.video_dir.clone().unwrap_or_else(crate::video::default_dir);
                    let _ = std::fs::create_dir_all(&dir);
                    winsys::shell_open(&dir.display().to_string());
                }
                ui.separator();
                if ui.button(il(IC_SETTINGS, t("Einstellungen …", "Settings …"))).clicked() {
                    ui.close();
                    self.open_settings();
                }
                ui.menu_button(il(IC_LANG, t("Sprache", "Language")), |ui| {
                    let cur = self.s.lang;
                    if ui.add(Button::selectable(cur.is_none(), if cfg!(windows) { t("Wie Windows", "Same as Windows") } else { t("Wie System", "Same as system") })).clicked() {
                        self.lang_switch(None);
                        ui.close();
                    }
                    if ui.add(Button::selectable(cur == Some(Lang::De), "Deutsch")).clicked() {
                        self.lang_switch(Some(Lang::De));
                        ui.close();
                    }
                    if ui.add(Button::selectable(cur == Some(Lang::En), "English")).clicked() {
                        self.lang_switch(Some(Lang::En));
                        ui.close();
                    }
                });
                if ui.button(il(IC_INFO, t("Über SpeedyCapture", "About SpeedyCapture"))).clicked() {
                    ui.close();
                    self.about_open = true;
                }
                ui.separator();
                if ui.button(il(IC_HIDE, t("In den Hintergrund", "Send to background"))).on_hover_text(t("Fenster schließen – SpeedyCapture bleibt im Tray aktiv", "Close the window – SpeedyCapture stays active in the tray")).clicked() {
                    ui.close();
                    self.hide_window(&ctx);
                }
                if ui.button(il(IC_POWER, t("Beenden", "Quit"))).clicked() {
                    ui.close();
                    self.quit(&ctx);
                }
            })
            .0
            .on_hover_text(t("Menü", "Menu"));
    }

    fn tool_segment(&mut self, ui: &mut Ui, labels: bool) {
        let tools = TOOLS;
        Frame::new().fill(SEGMENT).corner_radius(8).inner_margin(Margin::same(3)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (tool, ic, de, en, key) in tools {
                let sel = self.tool == tool;
                let col = if sel { Color32::WHITE } else { INK };
                let label = if labels { t(de, en) } else { "" };
                let b = if tool == Tool::Cover { cover_button(ui.ctx(), 16.0, label, col) } else { Button::new(il_c(ic, label, col)) };
                let b = b.fill(if sel { ACCENT } else { Color32::TRANSPARENT }).min_size(vec2(32.0, 26.0));
                let tip = match tool {
                    Tool::Ellipse => t("Runde Box (Ellipse)", "Round box (ellipse)").to_string(),
                    Tool::Rect => t("Eckige Box", "Square box").to_string(),
                    _ => t(de, en).to_string(),
                };
                if ui.add(b).on_hover_text(format!("{tip} ({key})")).clicked() {
                    self.select_tool(tool);
                }
            }
        });
    }

    /// Größe: Zahlenfeld plus Schieberegler (wie in SpeedyPDF). Der Regler ist
    /// logarithmisch, der Standardwert liegt genau in der Mitte; das Zahlenfeld reicht doppelt so weit.
    #[allow(clippy::too_many_arguments)]
    fn size_input(&mut self, ui: &mut Ui, v: &mut f32, center: f32, factor: f32, min: f32, step: f64, tip: &str) -> bool {
        let lo = (center / factor).max(min);
        let hi = center * center / lo; // gleich weit nach unten und oben (logarithmisch)
        let speed = if step < 1.0 { 0.1 } else { 0.3 };
        let mut changed = ui.add(egui::DragValue::new(v).range(lo.min(min)..=hi * 2.0).speed(speed).suffix(" px")).on_hover_text(tip).changed();
        if self.tb_sliders {
            changed |= ui
                .scope(|ui| {
                    ui.spacing_mut().slider_width = SLIDER_W;
                    let s = egui::Slider::new(v, lo..=hi)
                        .logarithmic(true)
                        .step_by(step)
                        .clamping(egui::SliderClamping::Edits)
                        .show_value(false);
                    ui.add(s)
                })
                .inner
                .on_hover_text(tip)
                .changed();
        }
        changed
    }

    /// Farbpunkte: runde Swatches, das gewählte mit Ring.
    fn color_dots(ui: &mut Ui, colors: &[(&'static str, &'static str, [u8; 4])], current: &mut usize) -> bool {
        let mut changed = false;
        ui.spacing_mut().item_spacing.x = 1.0;
        for (i, (de, en, c)) in colors.iter().enumerate() {
            let (rect, resp) = ui.allocate_exact_size(vec2(22.0, 26.0), Sense::click());
            let sel = *current == i;
            let center = rect.center();
            if sel {
                ui.painter().circle_stroke(center, 9.5, Stroke::new(2.0, ACCENT));
            } else if resp.hovered() {
                ui.painter().circle_stroke(center, 9.5, Stroke::new(1.0, MUTED));
            }
            ui.painter().circle_filled(center, 6.5, color32(*c));
            ui.painter().circle_stroke(center, 6.5, Stroke::new(1.0, Color32::from_black_alpha(45)));
            if resp.on_hover_text(t(de, en)).clicked() {
                *current = i;
                changed = true;
            }
        }
        ui.spacing_mut().item_spacing.x = 6.0;
        changed
    }

    fn tool_options(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let sel_item = self.selected.and_then(|id| self.item(id)).cloned();
        let tool = self.options_tool();
        if tool == Tool::Select {
            return;
        }
        vsep(ui);
        if tool == Tool::Crop {
            let c = self.crop_rect.map(crate::items::norm).unwrap_or(self.full_rect());
            ui.label(RichText::new(format!("{} × {} px", (c[2] - c[0]).round(), (c[3] - c[1]).round())).color(MUTED));
            if ui.add(primary(IC_CHECK, t("Zuschneiden", "Crop"))).on_hover_text(t("Zuschnitt übernehmen (Enter)", "Apply crop (Enter)")).clicked() {
                self.apply_crop(&ctx);
            }
            if ui.button(t("Zurücksetzen", "Reset")).on_hover_text(t("Rahmen wieder auf das ganze Bild (Esc)", "Frame back to the whole image (Esc)")).clicked() {
                self.crop_rect = Some(self.full_rect());
            }
            return;
        }
        let find = |list: &[(&str, &str, [u8; 4])], c: [u8; 4]| list.iter().position(|x| x.2 == c);
        match tool {
            Tool::Marker => {
                let mut c = sel_item.as_ref().and_then(|i| find(&items::MARKER_COLORS, i.color)).unwrap_or(self.s.hl_color);
                if Self::color_dots(ui, &items::MARKER_COLORS, &mut c) {
                    self.s.hl_color = c;
                    self.apply_to_selected(&ctx, |i| i.color = items::MARKER_COLORS[c].2);
                }
                let mut w = sel_item.as_ref().map(|i| i.width).unwrap_or(self.s.hl_width);
                if self.size_input(ui, &mut w, std_sizes().2, 4.0, 2.0, 1.0, t("Breite", "Width")) {
                    self.s.hl_width = w;
                    self.apply_to_selected(&ctx, |i| i.width = w);
                }
            }
            Tool::Cover => {
                let mut c = sel_item.as_ref().and_then(|i| find(&items::COVER_COLORS, i.color)).unwrap_or(self.s.cover_color);
                if Self::color_dots(ui, &items::COVER_COLORS, &mut c) {
                    self.s.cover_color = c;
                    self.apply_to_selected(&ctx, |i| i.color = items::COVER_COLORS[c].2);
                }
            }
            Tool::Blur => {
                let mut s = match sel_item.as_ref().map(|i| &i.kind) {
                    Some(Kind::Blur { strength, .. }) => *strength,
                    _ => self.s.blur,
                };
                ui.label(RichText::new(t("Stärke", "Strength")).color(MUTED));
                let steps = blur_steps();
                let mut idx = steps
                    .iter()
                    .enumerate()
                    .min_by(|a, b| (a.1 - s).abs().total_cmp(&(b.1 - s).abs()))
                    .map(|(i, _)| i)
                    .unwrap_or(2);
                let r = ui
                    .scope(|ui| {
                        ui.spacing_mut().slider_width = SLIDER_W;
                        ui.add(egui::Slider::new(&mut idx, 0..=4).step_by(1.0).show_value(false))
                    })
                    .inner
                    .on_hover_text(t("Stärke (5 Stufen)", "Strength (5 steps)"));
                if r.changed() {
                    s = steps[idx];
                    self.s.blur = s;
                    self.apply_to_selected(&ctx, |i| {
                        if let Kind::Blur { strength, .. } = &mut i.kind {
                            *strength = s;
                        }
                    });
                }
            }
            _ => {
                let mut c = sel_item.as_ref().and_then(|i| find(&items::COLORS, i.color)).unwrap_or(self.s.color);
                if Self::color_dots(ui, &items::COLORS, &mut c) {
                    self.s.color = c;
                    self.apply_to_selected(&ctx, |i| i.color = items::COLORS[c].2);
                }
                if tool == Tool::Text || tool == Tool::Callout {
                    let (mut size, mut boxed) = match sel_item.as_ref().map(|i| &i.kind) {
                        Some(Kind::Text { size, boxed, .. }) => (*size, *boxed),
                        Some(Kind::Callout { size, .. }) => (*size, true),
                        _ => (self.s.text_size, self.s.text_boxed),
                    };
                    if self.size_input(ui, &mut size, std_sizes().1, 5.0, 6.0, 1.0, t("Schriftgröße", "Font size")) {
                        self.s.text_size = size;
                        self.apply_to_selected(&ctx, |i| {
                            if let Kind::Text { size: s, .. } | Kind::Callout { size: s, .. } = &mut i.kind {
                                *s = size;
                            }
                        });
                    }
                    if tool == Tool::Text && ui.add(Button::selectable(boxed, il(IC_RECT, t("Box", "Box")))).on_hover_text(t("Text in weißer Box mit farbigem Rahmen", "Text in a white box with a coloured border")).clicked() {
                        boxed = !boxed;
                        self.s.text_boxed = boxed;
                        self.apply_to_selected(&ctx, |i| {
                            if let Kind::Text { boxed: b, .. } = &mut i.kind {
                                *b = boxed;
                            }
                        });
                    }
                } else {
                    let mut w = sel_item.as_ref().map(|i| i.width).unwrap_or(self.s.width);
                    if self.size_input(ui, &mut w, std_sizes().0, 5.0, 1.0, 0.5, t("Strichstärke", "Stroke width")) {
                        self.s.width = w;
                        self.apply_to_selected(&ctx, |i| i.width = w);
                    }
                    if tool == Tool::Rect {
                        let mut r = match sel_item.as_ref().map(|i| &i.kind) {
                            Some(Kind::Rect { rounded, .. }) => *rounded,
                            _ => self.s.rounded,
                        };
                        if ui.add(Button::selectable(r, t("Abgerundet", "Rounded"))).on_hover_text(t("Abgerundete Ecken", "Rounded corners")).clicked() {
                            r = !r;
                            self.s.rounded = r;
                            self.apply_to_selected(&ctx, |i| {
                                if let Kind::Rect { rounded, .. } = &mut i.kind {
                                    *rounded = r;
                                }
                            });
                        }
                    }
                }
            }
        }
    }

    pub(super) fn status_bar(&mut self, ui: &mut Ui) {
        egui::Panel::bottom("status").frame(Frame::new().fill(CHROME).inner_margin(Margin::symmetric(10, 3))).show(ui, |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.doc.is_some() {
                    self.zoom_controls(ui);
                    ui.add_space(8.0);
                }
                let (ic, tip) = if self.s.hide_recent {
                    (IC_SHOW, t("Letzte Screenshots einblenden", "Show recent screenshots"))
                } else {
                    (IC_HIDE, t("Letzte Screenshots ausblenden", "Hide recent screenshots"))
                };
                if ui.add(Button::new(il(ic, "")).min_size(vec2(26.0, 22.0))).on_hover_text(tip).clicked() {
                    self.s.hide_recent = !self.s.hide_recent;
                }
                if !self.status.is_empty() {
                    ui.add(egui::Label::new(RichText::new(&self.status).color(MUTED).size(12.0)).truncate());
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    if let Some(d) = &self.doc {
                        ui.label(RichText::new(&d.name).color(INK).size(12.5));
                        ui.label(RichText::new(format!("{} × {} px", d.base.width(), d.base.height())).color(MUTED).size(12.0));
                        ui.add_space(10.0);
                        ui.add(egui::Label::new(RichText::new(self.tool.hint()).color(MUTED).size(12.0)).truncate());
                    } else if !EXTRA_MODES {
                        ui.label(RichText::new(format!("{}: {}", t("Screenshot", "Screenshot"), self.s.hotkey_capture.label())).color(MUTED).size(12.0));
                    } else {
                        ui.label(
                            RichText::new(format!(
                                "{}: {}   ·   {}: {}   ·   {}: {}",
                                t("Screenshot", "Screenshot"),
                                self.s.hotkey_capture.label(),
                                t("Scrolling", "Scrolling"),
                                self.s.hotkey_scroll.label(),
                                t("Video", "Video"),
                                self.s.hotkey_video.label()
                            ))
                            .color(MUTED)
                            .size(12.0),
                        );
                    }
                });
            });
        });
    }

    fn zoom_controls(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.x = 2.0;
        if ui.add(Button::new(il(IC_ZOOM_IN, "")).min_size(vec2(26.0, 22.0))).on_hover_text(t("Vergrößern (Strg++)", "Zoom in (Ctrl++)")).clicked() {
            self.set_zoom(self.zoom * 1.25, None);
        }
        let pct = format!("{:.0} %", self.zoom * 100.0);
        if ui.add(Button::new(RichText::new(pct).size(12.5)).min_size(vec2(56.0, 22.0))).on_hover_text(t("Originalgröße (Strg+1)", "Actual size (Ctrl+1)")).clicked() {
            self.set_zoom(1.0, None);
        }
        if ui.add(Button::new(il(IC_ZOOM_OUT, "")).min_size(vec2(26.0, 22.0))).on_hover_text(t("Verkleinern (Strg+-)", "Zoom out (Ctrl+-)")).clicked() {
            self.set_zoom(self.zoom / 1.25, None);
        }
        if ui.add(Button::selectable(self.fit, il(IC_FIT, t("Einpassen", "Fit"))).min_size(vec2(0.0, 22.0))).on_hover_text(t("An Fenster anpassen (Strg+0)", "Fit to window (Ctrl+0)")).clicked() {
            self.fit = true;
            self.pan = Vec2::ZERO;
        }
        ui.spacing_mut().item_spacing.x = 6.0;
    }

    /// Unten: die letzten Screenshots
    pub(super) fn recent_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let mut open: Option<String> = None;
        let mut delete: Option<String> = None;
        let mut copy: Option<String> = None;
        let mut save: Option<String> = None;
        let mut show: Option<String> = None;
        egui::Panel::bottom("recent")
            .exact_size(118.0)
            .frame(Frame::new().fill(RAIL).inner_margin(Margin::symmetric(10, 8)))
            .show(ui, |ui| {
                if self.history.is_empty() {
                    ui.centered_and_justified(|ui| {
                        ui.label(RichText::new(t("Hier erscheinen deine letzten Screenshots.", "Your recent screenshots will appear here.")).color(MUTED));
                    });
                    return;
                }
                let cur = self.doc.as_ref().and_then(|d| d.id.clone());
                let ids = self.history.clone();
                let mut budget = 4;
                egui::ScrollArea::horizontal().id_salt("recent_scroll").auto_shrink(false).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        for id in &ids {
                            let (rect, resp) = ui.allocate_exact_size(vec2(150.0, 98.0), Sense::click());
                            if !ui.is_rect_visible(rect) {
                                continue;
                            }
                            let img_box = Rect::from_min_size(rect.min, vec2(150.0, 80.0));
                            let active = cur.as_deref() == Some(id.as_str());
                            let p = ui.painter();
                            if active {
                                p.rect_filled(img_box.expand(4.0), 7.0, ACCENT);
                            } else if resp.hovered() {
                                p.rect_filled(img_box.expand(4.0), 7.0, LINE);
                            }
                            let tex = self.thumb(&ctx, id, &mut budget);
                            let p = ui.painter();
                            match tex.and_then(|t| self.thumbs.get(id).and_then(|o| o.as_ref()).map(|h| (t, h.size_vec2()))) {
                                Some((tid, size)) => {
                                    let s = (img_box.width() / size.x).min(img_box.height() / size.y);
                                    let r = Rect::from_center_size(img_box.center(), size * s);
                                    p.rect_filled(r.translate(vec2(0.0, 1.5)), 2.0, Color32::from_black_alpha(30));
                                    p.image(tid, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                                }
                                None => {
                                    p.rect_filled(img_box.shrink(6.0), 3.0, Color32::WHITE);
                                }
                            }
                            p.text(
                                pos2(rect.center().x, rect.max.y - 7.0),
                                Align2::CENTER_CENTER,
                                history::label(id),
                                FontId::proportional(11.5),
                                if active { ACCENT_DARK } else { MUTED },
                            );
                            if resp.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if resp.clicked() {
                                open = Some(id.clone());
                            }
                            resp.context_menu(|ui| {
                                ui.set_min_width(200.0);
                                if ui.button(il(IC_OPEN, t("Öffnen", "Open"))).clicked() {
                                    open = Some(id.clone());
                                    ui.close();
                                }
                                if ui.button(il(IC_COPY, t("Kopieren", "Copy"))).clicked() {
                                    copy = Some(id.clone());
                                    ui.close();
                                }
                                if ui.button(il(IC_SAVE, t("Speichern unter …", "Save as …"))).clicked() {
                                    save = Some(id.clone());
                                    ui.close();
                                }
                                if ui.button(il(IC_FOLDER, t("Im Ordner zeigen", "Show in folder"))).clicked() {
                                    show = Some(id.clone());
                                    ui.close();
                                }
                                ui.separator();
                                if ui.button(il_c(IC_DELETE, t("Löschen", "Delete"), RED)).clicked() {
                                    delete = Some(id.clone());
                                    ui.close();
                                }
                            });
                        }
                    });
                });
            });
        if let Some(id) = open {
            self.open_history(&ctx, &id);
        }
        if let Some(id) = copy {
            self.open_history(&ctx, &id);
            self.copy();
        }
        if let Some(id) = save {
            self.open_history(&ctx, &id);
            self.save_as();
        }
        if let Some(id) = show {
            winsys::show_in_folder(&history::png_path(&id));
        }
        if let Some(id) = delete {
            self.delete_history(&ctx, &id);
        }
    }

    pub(super) fn welcome(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.16).max(24.0));
            if let Some(tex) = &self.logo {
                ui.add(egui::Image::new(tex).fit_to_exact_size(vec2(112.0, 112.0)));
            }
            ui.add_space(10.0);
            ui.label(RichText::new("SpeedyCapture").family(FontFamily::Name("strong".into())).size(30.0).color(INK));
            ui.label(RichText::new(t("Bildschirm aufnehmen, markieren und teilen.", "Capture, annotate and share your screen.")).size(15.0).color(MUTED));
            ui.add_space(22.0);
            ui.horizontal(|ui| {
                let n = if EXTRA_MODES { 4.0 } else { 2.0 };
                let w = n * 200.0 + (n - 1.0) * 12.0;
                ui.add_space(((ui.available_width() - w) / 2.0).max(0.0));
                if ui.add(primary(IC_CAMERA, t("Screenshot", "Screenshot")).min_size(vec2(200.0, 46.0))).clicked() {
                    self.start_capture(&ctx, tray::Cmd::Capture);
                }
                ui.add_space(6.0);
                let outline = |b: Button<'static>| b.fill(Color32::WHITE).stroke(Stroke::new(1.0, LINE)).min_size(vec2(200.0, 46.0));
                if EXTRA_MODES {
                    if ui.add(outline(Button::new(il(IC_SCROLL, t("Scrolling-Screenshot", "Scrolling screenshot"))))).clicked() {
                        self.start_capture(&ctx, tray::Cmd::Scroll);
                    }
                    ui.add_space(6.0);
                    if ui.add(outline(Button::new(il(IC_VIDEO, t("Video aufnehmen", "Record video"))))).clicked() {
                        self.start_capture(&ctx, tray::Cmd::Video);
                    }
                    ui.add_space(6.0);
                }
                if ui.add(outline(Button::new(il(IC_OPEN, t("Bild öffnen", "Open image"))))).clicked() {
                    self.dialog_open(&ctx);
                }
            });
            ui.add_space(14.0);
            let keys = if EXTRA_MODES {
                format!(
                    "{} {}  ·  {} {}  ·  {} {}",
                    self.s.hotkey_capture.label(),
                    t("für einen Screenshot", "for a screenshot"),
                    self.s.hotkey_scroll.label(),
                    t("für einen Scrolling-Screenshot", "for a scrolling screenshot"),
                    self.s.hotkey_video.label(),
                    t("für ein Video", "for a video"),
                )
            } else {
                format!("{} {}", self.s.hotkey_capture.label(), t("für einen Screenshot", "for a screenshot"))
            };
            ui.label(RichText::new(keys).color(MUTED).size(12.5));
            ui.label(RichText::new(t("SpeedyCapture läuft im Hintergrund weiter, wenn du dieses Fenster schließt.", "SpeedyCapture keeps running in the background when you close this window.")).color(MUTED).size(12.5));
        });
    }

    // -----------------------------------------------------------------------
    // Dialoge

    pub(super) fn dialogs(&mut self, ctx: &egui::Context) {
        if let Some(e) = self.error.clone() {
            let mut close = false;
            egui::Modal::new(Id::unique("error")).show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.label(heading(t("Das hat nicht geklappt", "That didn't work")));
                ui.add_space(6.0);
                ui.label(e);
                ui.add_space(12.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(Button::new(RichText::new("OK").color(Color32::WHITE)).fill(ACCENT).min_size(vec2(80.0, 30.0))).clicked()
                        || ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Escape))
                    {
                        close = true;
                    }
                });
            });
            if close {
                self.error = None;
            }
        }
        if self.about_open {
            let mut close = false;
            egui::Modal::new(Id::unique("about")).show(ctx, |ui| {
                ui.set_width(360.0);
                ui.vertical_centered(|ui| {
                    if let Some(tex) = &self.logo {
                        ui.add(egui::Image::new(tex).fit_to_exact_size(vec2(84.0, 84.0)));
                    }
                    ui.label(RichText::new("SpeedyCapture").family(FontFamily::Name("strong".into())).size(22.0).color(INK));
                    ui.label(RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION"))).color(MUTED));
                    ui.add_space(6.0);
                    ui.label(t("Schnelle Bildschirmaufnahmen mit Editor – geschrieben in Rust.", "Fast screen captures with an editor – written in Rust."));
                    ui.add_space(10.0);
                    if ui.add(Button::new(RichText::new("OK").color(Color32::WHITE)).fill(ACCENT).min_size(vec2(80.0, 30.0))).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        close = true;
                    }
                });
            });
            if close {
                self.about_open = false;
            }
        }
        if self.settings_open {
            self.settings_dialog(ctx);
        }
    }

    fn hotkey_row(&mut self, ui: &mut Ui, which: u8, label: &str) {
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(vec2(170.0, 26.0), Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_width(170.0);
                ui.label(label);
            });
            let hk = match which {
                0 => self.s.hotkey_capture,
                1 => self.s.hotkey_scroll,
                _ => self.s.hotkey_video,
            };
            let recording = self.recording == Some(which);
            let text = if recording { t("Taste drücken … (Esc: abbrechen)", "Press a key … (Esc: cancel)").to_string() } else { hk.label() };
            Frame::new().fill(if recording { ACCENT_SOFT } else { Color32::WHITE }).stroke(Stroke::new(1.0, if recording { ACCENT } else { LINE })).corner_radius(6).inner_margin(Margin::symmetric(10, 4)).show(ui, |ui| {
                ui.set_min_width(170.0);
                ui.label(RichText::new(text).color(INK).family(FontFamily::Name("strong".into())).size(13.5));
            });
            if !recording && ui.add_enabled(self.recording.is_none(), Button::new(il(IC_KEYBOARD, t("Ändern", "Change")))).clicked() {
                self.recording = Some(which);
                hook::set_route(hook::Route::Record);
            }
        });
    }

    fn settings_dialog(&mut self, ctx: &egui::Context) {
        let mut close = false;
        egui::Modal::new(Id::unique("settings")).show(ctx, |ui| {
            ui.set_width(520.0);
            ui.label(heading(t("Einstellungen", "Settings")));
            ui.add_space(10.0);

            ui.label(RichText::new(t("Tastenkürzel", "Shortcuts")).color(ACCENT_DARK).family(FontFamily::Name("strong".into())));
            self.hotkey_row(ui, 0, t("Screenshot", "Screenshot"));
            if EXTRA_MODES {
                self.hotkey_row(ui, 1, t("Scrolling-Screenshot", "Scrolling screenshot"));
                self.hotkey_row(ui, 2, t("Video", "Video"));
            }
            #[cfg(not(windows))]
            if self.recording.is_some() {
                if let Some(h) = hook::recorded(ctx) {
                    events::push(Event::HotkeyRecorded(h));
                }
            }
            let mut snip = self.snip_key;
            let snip_label = if cfg!(windows) {
                t("Druck-Taste öffnet das Windows-Snipping-Tool", "Print Screen opens the Windows Snipping Tool")
            } else {
                t("Druck-Taste öffnet das GNOME-Bildschirmfoto", "Print Screen opens the GNOME screenshot tool")
            };
            let show_snip = cfg!(windows) || (cfg!(target_os = "linux") && gnome_desktop());
            if show_snip
                && ui
                .checkbox(&mut snip, snip_label)
                .on_hover_text(t(
                    "Ausgeschaltet bekommt SpeedyCapture die Druck-Taste. Die Änderung wirkt unter Umständen erst nach einer Neuanmeldung.",
                    "When off, SpeedyCapture gets the Print Screen key. The change may only take effect after signing in again.",
                ))
                .changed()
            {
                if winsys::set_snipping_print_key(snip) {
                    self.snip_key = snip;
                    self.s.take_print_key = !snip;
                }
            }
            ui.add_space(10.0);

            ui.label(RichText::new(t("Nach der Aufnahme", "After capturing")).color(ACCENT_DARK).family(FontFamily::Name("strong".into())));
            ui.checkbox(&mut self.s.copy_after_capture, t("In die Zwischenablage kopieren", "Copy to the clipboard"));
            ui.checkbox(&mut self.s.open_editor_after_capture, t("Editor öffnen", "Open the editor"));
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.s.autosave, t("Automatisch speichern in", "Save automatically to"));
                let dir = self.s.autosave_dir.clone().unwrap_or_else(|| winsys::pictures_dir().join("Screenshots"));
                let shown = dir.display().to_string();
                if ui.add(Button::new(il(IC_FOLDER, &shown)).truncate()).on_hover_text(t("Ordner wählen", "Choose folder")).clicked() {
                    if let Some(p) = rfd::FileDialog::new().set_directory(&dir).pick_folder() {
                        self.s.autosave_dir = Some(p);
                        self.s.autosave = true;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.add_space(24.0);
                ui.label(RichText::new(t("Format", "Format")).color(MUTED));
                ui.selectable_value(&mut self.s.autosave_format, settings::Format::Png, "PNG");
                ui.selectable_value(&mut self.s.autosave_format, settings::Format::Jpg, "JPG");
            });
            ui.add_space(10.0);

            if EXTRA_MODES {
            ui.label(RichText::new(t("Video", "Video")).color(ACCENT_DARK).family(FontFamily::Name("strong".into())));
            ui.horizontal(|ui| {
                ui.label(t("Countdown vor der Aufnahme", "Countdown before recording"));
                ui.add(egui::DragValue::new(&mut self.s.video_countdown).range(0..=10).speed(0.1).suffix(t(" Sekunden", " seconds")));
            });
            ui.horizontal(|ui| {
                ui.label(t("Videos speichern in", "Save videos to"));
                let dir = self.s.video_dir.clone().unwrap_or_else(crate::video::default_dir);
                if ui.add(Button::new(il(IC_FOLDER, &dir.display().to_string())).truncate()).on_hover_text(t("Ordner wählen", "Choose folder")).clicked() {
                    let start = if dir.exists() { dir.clone() } else { dir.parent().map(|p| p.to_path_buf()).unwrap_or(dir.clone()) };
                    if let Some(p) = rfd::FileDialog::new().set_directory(&start).pick_folder() {
                        self.s.video_dir = Some(p);
                    }
                }
            });
            ui.add_space(10.0);
            }

            ui.label(RichText::new(t("Allgemein", "General")).color(ACCENT_DARK).family(FontFamily::Name("strong".into())));
            let mut auto = self.autostart;
            let auto_label = if cfg!(windows) {
                t("Mit Windows starten (im Hintergrund)", "Start with Windows (in the background)")
            } else {
                t("Beim Anmelden starten (im Hintergrund)", "Start at login (in the background)")
            };
            if ui.checkbox(&mut auto, auto_label).changed() && winsys::set_autostart(auto) {
                self.autostart = auto;
            }
            ui.checkbox(&mut self.s.window_snap, t("Auswahl rastet an Fenstern ein", "Selection snaps to windows"));
            ui.horizontal(|ui| {
                ui.label(t("Verlauf: höchstens", "History: at most"));
                ui.add(egui::DragValue::new(&mut self.s.history_max).range(5..=500).speed(0.5));
                ui.label(t("Screenshots", "screenshots"));
            });
            ui.add_space(14.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(Button::new(RichText::new(t("Fertig", "Done")).color(Color32::WHITE)).fill(ACCENT).min_size(vec2(90.0, 30.0))).clicked()
                    || (self.recording.is_none() && ui.input(|i| i.key_pressed(Key::Escape)))
                {
                    close = true;
                }
            });
        });
        if close {
            if self.recording.is_some() {
                hook::set_route(hook::Route::Hotkeys);
                self.recording = None;
            }
            self.settings_open = false;
        }
    }
}

/// GNOME-Desktop (Druck-Taste lässt sich dort übernehmen)
#[allow(dead_code)]
fn gnome_desktop() -> bool {
    #[cfg(target_os = "linux")]
    return crate::desk::gnome::is_gnome();
    #[cfg(not(target_os = "linux"))]
    return false;
}
