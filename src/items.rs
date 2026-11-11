//! Anmerkungen auf einem Screenshot. Koordinaten in Bildpixeln.

use serde::{Deserialize, Serialize};

pub type P = [f32; 2];

/// Rechteck als [x0, y0, x1, y1] (normalisiert: x0 ≤ x1, y0 ≤ y1)
pub type R = [f32; 4];

pub fn norm(r: R) -> R {
    [r[0].min(r[2]), r[1].min(r[3]), r[0].max(r[2]), r[1].max(r[3])]
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    /// Freihandlinie; `marker`: halbtransparenter Textmarker
    Pen { points: Vec<P>, marker: bool },
    Arrow { a: P, b: P },
    Rect { rect: R, rounded: bool },
    Ellipse { rect: R },
    /// Deckend überdecken
    Cover { rect: R },
    /// Weichzeichnen
    Blur { rect: R, strength: f32 },
    /// Textfeld; `pos` = linke obere Ecke
    Text { pos: P, text: String, size: f32, boxed: bool },
    /// Hinweis: gefüllte Textbox mit Pfeil zur Spitze `tip`. Der Pfeil beginnt in der
    /// Mitte der Box und liegt dahinter – er tritt dort aus, wohin er zeigt.
    Callout { pos: P, tip: P, text: String, size: f32 },
    /// Eingefügtes Bild: angezeigt in `rect`, Ausschnitt `crop` (Pixel des Quellbilds),
    /// Pixel im Bildspeicher unter dem Schlüssel `src`
    Image { rect: R, src: String, crop: R },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    #[serde(skip, default = "new_id")]
    pub id: u64,
    pub kind: Kind,
    pub color: [u8; 4],
    pub width: f32,
}

pub fn new_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(1);
    N.fetch_add(1, Ordering::Relaxed)
}

impl Item {
    pub fn new(kind: Kind, color: [u8; 4], width: f32) -> Self {
        Item { id: new_id(), kind, color, width }
    }

    /// Rechteck-artige Elemente: ihr Rechteck
    pub fn rect(&self) -> Option<R> {
        match &self.kind {
            Kind::Rect { rect, .. } | Kind::Ellipse { rect } | Kind::Cover { rect } | Kind::Blur { rect, .. } | Kind::Image { rect, .. } => Some(*rect),
            _ => None,
        }
    }

    pub fn set_rect(&mut self, r: R) {
        match &mut self.kind {
            Kind::Rect { rect, .. } | Kind::Ellipse { rect } | Kind::Cover { rect } | Kind::Blur { rect, .. } | Kind::Image { rect, .. } => *rect = norm(r),
            _ => {}
        }
    }

    pub fn translate(&mut self, dx: f32, dy: f32) {
        let mv = |p: &mut P| {
            p[0] += dx;
            p[1] += dy;
        };
        match &mut self.kind {
            Kind::Pen { points, .. } => points.iter_mut().for_each(mv),
            Kind::Arrow { a, b } => {
                mv(a);
                mv(b);
            }
            Kind::Text { pos, .. } => mv(pos),
            Kind::Callout { pos, tip, .. } => {
                mv(pos);
                mv(tip);
            }
            _ => {
                if let Some(r) = self.rect() {
                    self.set_rect([r[0] + dx, r[1] + dy, r[2] + dx, r[3] + dy]);
                }
            }
        }
    }

    /// Wird zuerst (direkt auf das Bild) angewendet?
    pub fn is_blur(&self) -> bool {
        matches!(self.kind, Kind::Blur { .. })
    }
}

/// Farben der Stifte, Pfeile, Rahmen und Texte
pub const COLORS: [(&str, &str, [u8; 4]); 9] = [
    ("Rot", "Red", [229, 57, 53, 255]),
    ("Orange", "Orange", [251, 140, 0, 255]),
    ("Gelb", "Yellow", [253, 216, 53, 255]),
    ("Grün", "Green", [67, 160, 71, 255]),
    ("Türkis", "Turquoise", [0, 172, 178, 255]),
    ("Blau", "Blue", [30, 136, 229, 255]),
    ("Pink", "Pink", [236, 64, 122, 255]),
    ("Schwarz", "Black", [33, 33, 33, 255]),
    ("Weiß", "White", [255, 255, 255, 255]),
];

/// Textmarker-Farben (werden multiplizierend aufgetragen)
pub const MARKER_COLORS: [(&str, &str, [u8; 4]); 5] = [
    ("Gelb", "Yellow", [255, 235, 59, 255]),
    ("Grün", "Green", [118, 255, 122, 255]),
    ("Türkis", "Turquoise", [100, 232, 236, 255]),
    ("Pink", "Pink", [255, 128, 191, 255]),
    ("Orange", "Orange", [255, 183, 77, 255]),
];

/// Farben zum Überdecken
pub const COVER_COLORS: [(&str, &str, [u8; 4]); 4] = [
    ("Schwarz", "Black", [20, 20, 20, 255]),
    ("Weiß", "White", [255, 255, 255, 255]),
    ("Grau", "Gray", [128, 128, 128, 255]),
    ("Türkis", "Turquoise", [0, 150, 155, 255]),
];
