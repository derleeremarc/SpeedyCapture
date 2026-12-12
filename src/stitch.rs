//! Scrolling-Screenshot: aufeinanderfolgende Bilder desselben Bereichs zu einem
//! langen Bild zusammensetzen.
//!
//! Verglichen wird zeilenweise über Prüfsummen – aber nur im Spaltenbereich, der
//! sich beim Scrollen tatsächlich verändert. Feststehende Teile daneben (z. B.
//! eine Seitenleiste) stören so nicht. Am rechten Rand dieses Bereichs liegt
//! meist die Scrollleiste, deren Griff wandert; er wird ignoriert. Feststehende
//! Kopf- und Fußzeilen (z. B. eine fixierte Navigationsleiste) werden erkannt:
//! Kopfzeilen bleiben nur oben, die Fußzeile kommt einmal ans Ende.

/// Ergebnis eines neuen Bildes
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Kein (nennenswerter) Unterschied – Ende erreicht oder nicht gescrollt
    Unchanged,
    /// Um `dy` Pixel weitergescrollt, neue Zeilen angehängt
    Appended(usize),
    /// Keine Überlappung gefunden (zu weit gescrollt oder Inhalt verändert)
    NoMatch,
}

pub struct Stitcher {
    w: usize,
    h: usize,
    /// Bytes je Pixel
    bpp: usize,
    /// bisheriges Ergebnis ohne Fußzeile
    body: Vec<u8>,
    prev: Vec<u8>,
    /// Höhe der Fußzeile (wird beim ersten echten Scrollschritt festgelegt)
    footer: Option<usize>,
    last_dy: Option<usize>,
    /// Spalten, die sich beim Scrollen bewegt haben (alle Schritte zusammen)
    moved: Option<(usize, usize)>,
    /// Mauszeiger im Bereich beim vorigen Bild
    prev_cursor: Option<(usize, usize)>,
    /// feste Kopfzeile beim letzten Anschluss
    last_top: usize,
    /// je Ergebniszeile: Abstand zu Mauszeiger und unterem Rand im Quellbild
    quality: Vec<usize>,
}

/// Kachelbreite in Pixeln
const TILE: usize = 32;

/// Wie unverfälscht Bildzeile `y` vermutlich ist: Abstand zum Mauszeiger (Hover)
/// und zum unteren Rand `end` (Link-Vorschau); ohne Zeiger im Bereich unbegrenzt
fn clean(y: usize, end: usize, cursor: Option<(usize, usize)>) -> usize {
    match cursor {
        None => usize::MAX,
        Some((_, cy)) => y.abs_diff(cy).min(end.saturating_sub(y)),
    }
}

/// FNV-1a über 8-Byte-Blöcke
fn fnv(bytes: &[u8]) -> u64 {
    let mut hsh: u64 = 0xcbf29ce484222325;
    let mut chunks = bytes.chunks_exact(8);
    for c in &mut chunks {
        hsh ^= u64::from_le_bytes(c.try_into().unwrap());
        hsh = hsh.wrapping_mul(0x100000001b3);
    }
    for &b in chunks.remainder() {
        hsh ^= b as u64;
        hsh = hsh.wrapping_mul(0x100000001b3);
    }
    hsh
}

/// Je Zeile und Kachel (`x0..x1`): Prüfsumme und ob die Kachel einfarbig ist
fn tile_grid(frame: &[u8], w: usize, h: usize, bpp: usize, tiles: &[(usize, usize)]) -> (Vec<u64>, Vec<bool>) {
    let mut g = Vec::with_capacity(h * tiles.len());
    let mut u = Vec::with_capacity(h * tiles.len());
    for y in 0..h {
        for &(x0, x1) in tiles {
            let s = &frame[(y * w + x0) * bpp..(y * w + x1) * bpp];
            g.push(fnv(s));
            u.push(s.chunks_exact(bpp).all(|p| p == &s[..bpp]));
        }
    }
    (g, u)
}

impl Stitcher {
    #[cfg(test)]
    pub fn new(first: Vec<u8>, w: usize, h: usize, bpp: usize) -> Self {
        Self::new_at(first, w, h, bpp, None)
    }

    /// Erstes Bild; `cursor` wie bei [`Stitcher::push_at`]
    pub fn new_at(first: Vec<u8>, w: usize, h: usize, bpp: usize, cursor: Option<(usize, usize)>) -> Self {
        assert_eq!(first.len(), w * h * bpp);
        let quality = (0..h).map(|y| clean(y, h, cursor)).collect();
        Stitcher { w, h, bpp, body: first.clone(), prev: first, footer: None, last_dy: None, moved: None, prev_cursor: cursor, quality, last_top: 0 }
    }

    /// Bisherige Gesamthöhe
    pub fn height(&self) -> usize {
        self.body.len() / (self.w * self.bpp) + self.footer.unwrap_or(0)
    }

    #[cfg(test)]
    pub fn push(&mut self, frame: Vec<u8>) -> Step {
        self.push_at(frame, None)
    }

    /// Neues Bild ansetzen. `cursor`: Mauszeiger im Bereich (x, y), falls er
    /// darin liegt – dort und am unteren Rand können Hover-Effekte und die
    /// Link-Vorschau des Browsers das Bild verfälschen.
    pub fn push_at(&mut self, frame: Vec<u8>, cursor: Option<(usize, usize)>) -> Step {
        let (w, h, bpp) = (self.w, self.h, self.bpp);
        assert_eq!(frame.len(), w * h * bpp);

        // Welche Zeilen und Spalten haben sich verändert?
        let mut diff_rows = 0usize;
        // je Spalte: in wie vielen Zeilen verändert?
        let mut cnt = vec![0usize; w];
        for y in 0..h {
            let a = &self.prev[y * w * bpp..(y + 1) * w * bpp];
            let b = &frame[y * w * bpp..(y + 1) * w * bpp];
            if a == b {
                continue;
            }
            diff_rows += 1;
            for (x, (p, q)) in a.chunks_exact(bpp).zip(b.chunks_exact(bpp)).enumerate() {
                if p != q {
                    cnt[x] += 1;
                }
            }
        }
        // Als bewegt gilt eine Spalte erst, wenn sie sich in einem nennenswerten Teil
        // der Zeilen ändert: Örtliche Änderungen (Link-Vorschau unten, Ladeanzeige)
        // würden sonst feste Teile daneben – etwa den durchscheinenden Rand einer
        // Tableiste – mit dem Inhalt verbinden.
        let min_rows = (h * 4 / 100).max(1);
        let col: Vec<bool> = cnt.iter().map(|&c| c >= min_rows).collect();
        // breitester zusammenhängender Block geänderter Spalten (Lücken bis 48 px,
        // etwa leere Ränder im Inhalt, zählen dazu). Einzelne Änderungen daneben –
        // ein Fensterrahmen, der beim Aktivieren die Farbe wechselt, ein Hover in
        // einer festen Seitenleiste – bleiben so außen vor.
        let (mut x0, mut x1) = (0usize, 0usize);
        let mut x = 0;
        while x < w {
            if !col[x] {
                x += 1;
                continue;
            }
            let start = x;
            let mut last = x;
            while x < w && x - last <= 48 {
                if col[x] {
                    last = x;
                }
                x += 1;
            }
            if last + 1 - start > x1 - x0 {
                (x0, x1) = (start, last + 1);
            }
            x = last + 1;
        }
        // praktisch gleich (blinkender Cursor o. Ä. erlaubt)?
        if diff_rows as f32 <= h as f32 * 0.015 || x1 <= x0 + 8 {
            return Step::Unchanged;
        }
        let block = (x0, x1);
        // Rechts im bewegten Bereich liegt meist die Scrollleiste (wandernder Griff)
        if x1 - x0 >= 160 {
            x1 -= 24;
        }
        // Nur Spalten vergleichen, die sich verändert haben: Unveränderte tragen
        // nichts bei, können aber stören – etwa eine feste Seitenleiste (vertikale
        // Tabs), die direkt an den Inhalt grenzt und in den Block geraten ist.
        let mut runs = Vec::new();
        let mut x = x0;
        while x < x1 {
            if !col[x] {
                x += 1;
                continue;
            }
            let s = x;
            while x < x1 && col[x] {
                x += 1;
            }
            runs.push((s, x));
        }
        // Schmale, abgesetzte Abschnitte am Rand gehören meist zu etwas Festem,
        // das sich nur verändert hat (Ladeanzeige in einem Tab, Hover) – weg damit
        while runs.len() > 1 && runs[0].1 - runs[0].0 < 32 && runs[1].0 - runs[0].1 >= 4 {
            runs.remove(0);
        }
        while let [.., a, b] = runs[..] {
            if b.1 - b.0 < 32 && b.0 - a.1 >= 4 {
                runs.pop();
            } else {
                break;
            }
        }
        // Verglichen wird in Kacheln (32 px breit) statt in ganzen Zeilen: Örtliche
        // Änderungen – Hover-Effekt unter dem Mauszeiger, die Link-Vorschau des
        // Browsers unten links, eine Ladeanzeige – betreffen nur wenige Kacheln.
        let tiles: Vec<(usize, usize)> =
            runs.iter().flat_map(|&(a, b)| (a..b).step_by(TILE).map(move |s| (s, (s + TILE).min(b)))).collect();
        let nt = tiles.len();
        let (ga, ua) = tile_grid(&self.prev, w, h, bpp, &tiles);
        let (gb, ub) = tile_grid(&frame, w, h, bpp, &tiles);
        // Zeile ya des alten mit Zeile yb des neuen Bildes: (Abweichungen, Treffer)
        // über die aussagekräftigen Kacheln (beide einfarbig sagt nichts)
        let cmp = |ya: usize, yb: usize| -> (usize, usize) {
            let (mut mis, mut hit) = (0, 0);
            for t in 0..nt {
                let (i, j) = (ya * nt + t, yb * nt + t);
                if ua[i] && ub[j] {
                    continue;
                }
                if ga[i] == gb[j] {
                    hit += 1;
                } else {
                    mis += 1;
                }
            }
            (mis, hit)
        };

        // feststehender Kopf- und Fußbereich (bis auf einzelne Kacheln gleich, damit
        // etwa die Link-Vorschau über dem unteren Fensterrand nicht stört)
        let fixed = |y: usize| (0..nt).filter(|&t| ga[y * nt + t] != gb[y * nt + t]).count() * 100 <= nt * 15;
        let top = (0..h).take_while(|&y| fixed(y)).count().min(h * 2 / 5);
        let bottom_now = (0..h).rev().take_while(|&y| fixed(y)).count().min(h / 4);
        let footer = self.footer.unwrap_or(bottom_now).min(h.saturating_sub(top + 8));
        let end = h - footer;
        if end <= top + 8 {
            return Step::NoMatch;
        }
        let region = end - top;

        // Anschluss bei Versatz dy prüfen: B[y] gegen A[y + dy] für y in top..end-dy.
        // Ergebnis: (Trefferquote, Streifenhöhe, Treffer, ausgelassener Streifen)
        let prev_cursor = self.prev_cursor;
        let mut m: Vec<(usize, usize)> = Vec::with_capacity(region);
        let mut excl: Vec<bool> = Vec::with_capacity(region);
        let mut eval = |dy: usize, min_overlap: usize| -> Option<(f32, usize, usize, (usize, usize))> {
            m.clear();
            // je Zeile: (passt nicht, passt) – eine Zeile passt, wenn höchstens jede
            // zehnte aussagekräftige Kachel abweicht (einzelne Kacheln allein, etwa
            // senkrechte Kartenränder, passen bei jedem Versatz und zählen so nicht)
            m.extend((top..end - dy).map(|y| {
                let (mi, hi) = cmp(y + dy, y);
                match mi + hi {
                    0 => (0, 0),
                    n if mi * 10 <= n => (0, 1),
                    _ => (1, 0),
                }
            }));
            let n = m.len();
            excl.clear();
            excl.resize(n, false);
            // Abweichungen am Mauszeiger (Hover) und am unteren Rand (Link-Vorschau
            // des Browsers) – im alten wie im neuen Bild – zählen nicht: von dort aus
            // zusammenhängend veränderte Zeilen werden ausgelassen
            let mut grow = |a: i64| {
                let has = |i: i64| i >= 0 && (i as usize) < n && m[i as usize].0 > 0;
                let Some(j) = (0..=24).flat_map(|d| [a - d, a + d]).find(|&i| has(i)) else { return };
                let (mut lo, mut hi) = (j, j);
                while let Some(k) = (1..=6).map(|d| hi + d).find(|&i| has(i)) {
                    hi = k;
                }
                while let Some(k) = (1..=6).map(|d| lo - d).find(|&i| has(i)) {
                    lo = k;
                }
                for i in lo..=hi {
                    excl[i as usize] = true;
                }
            };
            let rel = |y: i64| y - top as i64;
            if let Some((_, cy)) = cursor {
                grow(rel(cy as i64));
                grow(rel(end as i64 - 24));
            }
            if let Some((_, cy)) = prev_cursor {
                grow(rel(cy as i64 - dy as i64));
                grow(n as i64 - 1);
            }
            // dazu ein Streifen mit den meisten Abweichungen (größte Teilsumme)
            let (mut cur, mut cur_start, mut band_sum, mut b0, mut b1) = (0i64, 0usize, 0i64, 0usize, 0usize);
            for (i, &(mis, hit)) in m.iter().enumerate() {
                if cur <= 0 {
                    cur = 0;
                    cur_start = i;
                }
                if !excl[i] {
                    cur += mis as i64 - hit as i64;
                }
                if cur > band_sum {
                    (band_sum, b0, b1) = (cur, cur_start, i + 1);
                }
            }
            let band = b1 - b0;
            let (mut mis, mut hit, mut kept) = (0usize, 0usize, 0usize);
            for (i, &(a, b)) in m.iter().enumerate() {
                if !excl[i] && (i < b0 || i >= b1) {
                    mis += a;
                    hit += b;
                    kept += 1;
                }
            }
            if kept * 3 < n || kept < min_overlap || mis + hit < 8 {
                return None;
            }
            let score = hit as f32 / (mis + hit) as f32;
            // ohne Streifen wie bisher, mit Streifen etwas strenger
            let need = if band == 0 { 0.9 } else { 0.93 };
            (score >= need).then_some((score, band, hit, (top + b0, top + b1)))
        };

        // Gar nicht gescrollt, nur örtlich verändert (Hover, Link-Vorschau)?
        if eval(0, 8).is_some() {
            let be = if self.footer.is_some() { end } else { h };
            // Ohne Versatz liegt das bisherige Ergebnis ab der festen Kopfzeile des
            // letzten Anschlusses deckungsgleich (`top` selbst ist hier zu groß:
            // unveränderte Zeilen sehen wie eine feste Kopfzeile aus)
            self.repair(&frame, 0, self.last_top.min(end), end, be, cursor, (0, 0));
            self.prev = frame;
            self.prev_cursor = cursor;
            return Step::Unchanged;
        }

        let min_overlap = (region / 6).max(6);
        // Ein zusammenhängender Streifen darf nicht passen: Viele Seiten verändern
        // ihre feste Kopfzeile beim ersten Scrollen (kleiner, Schatten …), ein
        // Bildkarussell wechselt, ein Banner blendet sich ein. Außerhalb muss es
        // streng passen. Verstreute Abweichungen – typisch für einen falschen
        // Versatz bei ähnlich aussehendem Inhalt – lassen sich so nicht wegerklären.
        // (dy, Streifenhöhe, Trefferquote, Treffer, Streifen)
        let mut best: Option<(usize, usize, f32, usize, (usize, usize))> = None;
        for dy in 1..=region.saturating_sub(min_overlap) {
            let Some((score, band, hit, skip)) = eval(dy, min_overlap) else { continue };
            let better = match best {
                None => true,
                Some((bdy, bband, bs, bh, _)) => {
                    if band.abs_diff(bband) > 8 {
                        band < bband
                    } else if (score - bs).abs() > 0.004 {
                        score > bs
                    } else if let Some(exp) = self.last_dy {
                        // gleich gut: näher an der bisherigen Schrittweite
                        (dy as i64 - exp as i64).abs() < (bdy as i64 - exp as i64).abs()
                    } else {
                        hit > bh
                    }
                }
            };
            if better {
                best = Some((dy, band, score, hit, skip));
            }
        }
        let Some((dy, _, _, _, skip)) = best else { return Step::NoMatch };

        // Fußzeile festschreiben: Inhalt des ersten Bildes darunter abschneiden
        if self.footer.is_none() {
            self.footer = Some(footer);
            let keep = (self.body.len() / (w * bpp)) - footer;
            self.body.truncate(keep * w * bpp);
            self.quality.truncate(keep);
        }
        self.repair(&frame, dy, top, end, end, cursor, skip);
        // neue Zeilen: B[end - dy .. end]
        self.body.extend_from_slice(&frame[(end - dy) * w * bpp..end * w * bpp]);
        self.quality.extend((end - dy..end).map(|y| clean(y, end, cursor)));
        self.prev = frame;
        self.prev_cursor = cursor;
        self.last_dy = Some(dy);
        self.last_top = top;
        // Bewegt hat sich, was in diesem Schritt nicht unverändert blieb
        let (m0, m1) = (runs.first().map_or(block.0, |r| r.0), block.1);
        self.moved = Some(match self.moved {
            None => (m0, m1),
            Some((a, b)) => (a.min(m0), b.max(m1)),
        });
        Step::Appended(dy)
    }

    /// Überlappung zwischen bisherigem Ergebnis und neuem Bild abgleichen. Hover-
    /// Effekte entstehen unter dem Mauszeiger, die Link-Vorschau des Browsers am
    /// unteren Rand. Je Zeile gilt deshalb die Version aus dem Bild, in dem sie am
    /// weitesten von beidem entfernt lag; ohne Zeiger im Bereich ist sie sauber.
    /// `be`: Bildzeile, bei der das bisherige Ergebnis endet.
    #[allow(clippy::too_many_arguments)]
    fn repair(
        &mut self,
        frame: &[u8],
        dy: usize,
        top: usize,
        end: usize,
        be: usize,
        cursor: Option<(usize, usize)>,
        skip: (usize, usize),
    ) {
        let (w, bpp) = (self.w, self.bpp);
        let bl = self.body.len() / (w * bpp);
        if bl < be || end <= top + dy {
            return;
        }
        let off = bl - be; // Ergebniszeile zu Zeile a des alten Bildes: off + a
        for y in top..end - dy {
            // Streifen, der beim Anschluss ausgelassen wurde (veränderte Kopfzeile …)
            if y >= skip.0 && y < skip.1 {
                continue;
            }
            let row = off + y + dy;
            let q = clean(y, end, cursor);
            // Gleichstand: das neuere Bild – Chromium lässt den Hover beim Scrollen am
            // Element haften und verschiebt ihn erst danach
            if q < self.quality[row] {
                continue;
            }
            self.quality[row] = q;
            // über die ganze Breite: Hover-Teile liegen auch neben dem Vergleichsbereich
            for (x0, x1) in (0..w).step_by(TILE).map(|s| (s, (s + TILE).min(w))) {
                let (dst, src) = ((row * w + x0) * bpp..(row * w + x1) * bpp, (y * w + x0) * bpp..(y * w + x1) * bpp);
                if self.body[dst.clone()] != frame[src.clone()] {
                    self.body[dst].copy_from_slice(&frame[src]);
                }
            }
        }
    }

    /// Fertiges Bild: (Breite, Höhe, Pixel)
    pub fn finish(mut self) -> (usize, usize, Vec<u8>) {
        let (w, h, bpp) = (self.w, self.h, self.bpp);
        if let Some(f) = self.footer {
            self.body.extend_from_slice(&self.prev[(h - f) * w * bpp..]);
        }
        let rows = self.body.len() / (w * bpp);
        // Feste Seitenleisten links/rechts abschneiden: Sie würden im angesetzten
        // Teil bruchstückhaft wiederholt. Erhalten bleibt alles, was sich bewegt
        // hat, plus einfarbige Spalten daneben (Seitenränder des Inhalts).
        let Some((m0, m1)) = self.moved else { return (w, rows, self.body) };
        // geprüft wird nur der angesetzte Teil, ohne Fußzeile und ohne die untersten
        // Zeilen – dort kann die Link-Vorschau des Browsers stehen geblieben sein
        let first = h - self.footer.unwrap_or(0);
        let last = (rows - self.footer.unwrap_or(0)).saturating_sub(48);
        if last <= first + 1 {
            return (w, rows, self.body);
        }
        let plain = |x: usize| {
            let px = |y: usize| &self.body[(y * w + x) * bpp..(y * w + x + 1) * bpp];
            (first + 1..last).all(|y| px(y) == px(first))
        };
        let (mut l, mut r) = (m0, m1);
        while l > 0 && plain(l - 1) {
            l -= 1;
        }
        while r < w && plain(r) {
            r += 1;
        }
        if l == 0 && r == w {
            return (w, rows, self.body);
        }
        let nw = r - l;
        let mut out = Vec::with_capacity(nw * rows * bpp);
        for y in 0..rows {
            out.extend_from_slice(&self.body[(y * w + l) * bpp..(y * w + r) * bpp]);
        }
        (nw, rows, out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Künstliches „Dokument“: jede Zeile hat ein eigenes Muster, mit Leerzeilen.
    fn doc(w: usize, h: usize) -> Vec<u8> {
        let mut v = vec![255u8; w * h];
        for y in 0..h {
            if y % 7 == 3 {
                continue; // Leerzeile
            }
            for x in 0..w {
                v[y * w + x] = ((x * 31 + y * 17 + (y * y) % 13) % 251) as u8;
            }
        }
        v
    }

    fn frame(doc: &[u8], w: usize, h: usize, scroll: usize, header: usize, footer: usize) -> Vec<u8> {
        let mut f = vec![0u8; w * h];
        for y in 0..h {
            let src_row = if y < header {
                // Kopfzeile: festes Muster
                None
            } else if y >= h - footer {
                None
            } else {
                Some(scroll + y)
            };
            for x in 0..w {
                f[y * w + x] = match src_row {
                    Some(r) => doc[r * w + x],
                    None => 200 + (y % 3) as u8 + (x % 5) as u8,
                };
            }
        }
        f
    }

    #[test]
    fn stitches_plain_scroll() {
        let (w, h, total) = (200, 120, 600);
        let d = doc(w, total);
        let mut s = Stitcher::new(frame(&d, w, h, 0, 0, 0), w, h, 1);
        let mut pos = 0;
        for step in [37, 50, 50, 50, 41, 50, 50, 50, 50, 52] {
            pos += step;
            if pos + h > total {
                pos = total - h;
            }
            let r = s.push(frame(&d, w, h, pos, 0, 0));
            assert!(matches!(r, Step::Appended(_) | Step::Unchanged), "{r:?}");
        }
        assert_eq!(s.push(frame(&d, w, h, pos, 0, 0)), Step::Unchanged);
        let (_, rows, px) = s.finish();
        assert_eq!(rows, total);
        assert_eq!(&px[..], &d[..]);
    }

    #[test]
    fn keeps_header_and_footer_once() {
        let (w, h, total, hd, ft) = (180, 150, 500, 20, 15);
        let d = doc(w, total);
        let mut s = Stitcher::new(frame(&d, w, h, 0, hd, ft), w, h, 1);
        let mut pos = 0;
        while pos + h - ft < total {
            pos = (pos + 45).min(total - h + ft);
            s.push(frame(&d, w, h, pos, hd, ft));
        }
        let (_, rows, px) = s.finish();
        // Kopf (hd) + Dokument ab Zeile hd bis Ende + Fuß (ft)
        assert_eq!(rows, hd + (total - hd) + ft);
        let first = frame(&d, w, h, 0, hd, ft);
        assert_eq!(&px[..hd * w], &first[..hd * w]);
        assert_eq!(&px[hd * w..(rows - ft) * w], &d[hd * w..]);
    }

    /// Feste Kopfzeile, die nach dem ersten Scrollen anders aussieht (kleiner
    /// Schatten o. Ä.) – darf den Anschluss nicht verhindern
    #[test]
    fn header_changing_on_scroll() {
        let (w, h, total, hd) = (200, 160, 700, 30);
        let d = doc(w, total);
        let make = |pos: usize| {
            let mut f = frame(&d, w, h, pos, hd, 0);
            if pos > 0 {
                for y in 0..hd {
                    for x in 0..w {
                        f[y * w + x] = 90 + ((x + y) % 7) as u8; // „geschrumpfte“ Kopfzeile
                    }
                }
            }
            f
        };
        let mut s = Stitcher::new(make(0), w, h, 1);
        let mut pos = 0;
        while pos + h < total {
            pos = (pos + 25).min(total - h);
            let r = s.push(make(pos));
            assert!(matches!(r, Step::Appended(_)), "pos {pos}: {r:?}");
        }
        let (_, rows, px) = s.finish();
        assert_eq!(rows, total);
        assert_eq!(&px[hd * w..], &d[hd * w..]);
    }

    /// Bildkarussell im Inhalt, das zwischen zwei Bildern die Farbe wechselt
    #[test]
    fn carousel_changing_between_frames() {
        let (w, h, total) = (200, 160, 700);
        let d = doc(w, total);
        let make = |pos: usize, color: u8| {
            let mut f = frame(&d, w, h, pos, 0, 0);
            for y in 0..h {
                let row = pos + y;
                if (100..150).contains(&row) {
                    for x in 20..180 {
                        f[y * w + x] = color;
                    }
                }
            }
            f
        };
        let mut s = Stitcher::new(make(0, 10), w, h, 1);
        let mut pos = 0;
        let mut k = 0u8;
        while pos + h < total {
            pos = (pos + 40).min(total - h);
            k += 1;
            let r = s.push(make(pos, 10 + (k % 3) * 70));
            assert!(matches!(r, Step::Appended(_)), "pos {pos}: {r:?}");
        }
        let (_, rows, _) = s.finish();
        assert_eq!(rows, total);
    }

    /// Mauszeiger über der Seite: Das Element darunter ändert sich (Hover), bei
    /// Links blendet der Browser unten links eine Vorschau ein; darunter ein fester
    /// Fensterrand. Nichts davon darf den Anschluss stören oder im Ergebnis landen.
    #[test]
    fn hover_and_link_preview() {
        let (w, h, total) = (320, 300, 1200);
        let d = doc(w, total);
        let cur = (160, 100);
        let make = |pos: usize, hover: bool| {
            let mut f = vec![50u8; w * h]; // unten 2 Zeilen Fensterrand
            f[..(h - 2) * w].copy_from_slice(&d[pos * w..(pos + h - 2) * w]);
            if hover {
                let el = (pos + cur.1) / 40; // Element unter dem Zeiger
                for y in 0..h - 2 {
                    if (pos + y) / 40 == el {
                        f[y * w..y * w + 8].fill(7); // farbige Kante
                        f[y * w + 280..y * w + 300].fill(9); // Pin
                    }
                }
                if el % 2 == 0 {
                    for y in h - 26..h - 4 {
                        f[y * w..y * w + 100].fill(200); // Link-Vorschau
                    }
                }
            }
            f
        };
        let mut s = Stitcher::new_at(make(0, true), w, h, 1, Some(cur));
        let mut pos = 0;
        while pos + h - 2 < total {
            pos = (pos + 30).min(total - (h - 2));
            let r = s.push_at(make(pos, true), Some(cur));
            assert!(matches!(r, Step::Appended(_)), "pos {pos}: {r:?}");
        }
        // zum Schluss: Zeiger aus dem Bereich, sauberes Bild
        assert_eq!(s.push_at(make(pos, false), None), Step::Unchanged);
        let (nw, rows, px) = s.finish();
        assert_eq!((nw, rows), (w, total + 2));
        for y in 0..total {
            assert_eq!(&px[y * w..(y + 1) * w], &d[y * w..(y + 1) * w], "Zeile {y}");
        }
    }

    #[test]
    fn detects_no_overlap() {
        let (w, h, total) = (200, 100, 1000);
        let d = doc(w, total);
        let mut s = Stitcher::new(frame(&d, w, h, 0, 0, 0), w, h, 1);
        assert_eq!(s.push(frame(&d, w, h, 400, 0, 0)), Step::NoMatch);
    }

    /// Feste Seitenleiste links und ein wandernder Scrollleisten-Griff mitten im
    /// Bereich (Auswahl breiter als der scrollende Inhalt)
    #[test]
    fn ignores_fixed_sidebar_and_scroll_thumb() {
        let (w, h, total, side) = (400, 160, 700, 120);
        let cw = 240; // Inhaltsbreite, danach eine Scrollleiste (16 px) und Rest
        let d = doc(cw, total);
        let make = |pos: usize| {
            let mut f = vec![240u8; w * h];
            let thumb = pos * h / total;
            for y in 0..h {
                for x in 0..side {
                    f[y * w + x] = ((x * 7 + y * 3) % 97) as u8; // Seitenleiste, fest
                }
                // Fensterrand, der seine Farbe wechselt (aktiv/inaktiv)
                f[y * w] = if (pos / 70) % 2 == 0 { 20 } else { 220 };
                for x in 0..cw {
                    f[y * w + side + x] = d[(pos + y) * cw + x];
                }
                for x in side + cw..side + cw + 16 {
                    f[y * w + x] = if y >= thumb && y < thumb + 30 { 90 } else { 230 };
                }
            }
            f
        };
        let mut s = Stitcher::new(make(0), w, h, 1);
        let mut pos = 0;
        while pos + h < total {
            pos = (pos + 70).min(total - h);
            let r = s.push(make(pos));
            assert!(matches!(r, Step::Appended(_)), "pos {pos}: {r:?}");
        }
        let (nw, rows, px) = s.finish();
        assert_eq!(rows, total);
        // Seitenleiste abgeschnitten, Scrollleiste und einfarbiger Rest bleiben
        assert_eq!(nw, w - side);
        for y in 0..total {
            assert_eq!(&px[y * nw..y * nw + cw], &d[y * cw..(y + 1) * cw], "Zeile {y}");
        }
    }

    /// Vertikale Tabs direkt neben dem Inhalt, in denen sich etwas bewegt
    /// (Ladeanzeige) – dürfen weder den Anschluss stören noch im Ergebnis landen
    #[test]
    fn adjacent_tab_strip_with_spinner() {
        let (w, h, total, side) = (300, 160, 700, 40);
        let cw = w - side;
        let d = doc(cw, total);
        let make = |pos: usize, k: usize| {
            let mut f = vec![0u8; w * h];
            for y in 0..h {
                for x in 0..side {
                    f[y * w + x] = ((x * 5 + y * 11) % 89) as u8; // Tab-Symbole, fest
                }
                // Ladeanzeige im zweiten Tab
                if (40..52).contains(&y) {
                    for x in 10..22 {
                        f[y * w + x] = (k * 40 % 250) as u8 + 3;
                    }
                }
                for x in 0..cw {
                    f[y * w + side + x] = d[(pos + y) * cw + x];
                }
            }
            f
        };
        let mut s = Stitcher::new(make(0, 0), w, h, 1);
        let (mut pos, mut k) = (0, 0);
        while pos + h < total {
            pos = (pos + 35).min(total - h);
            k += 1;
            let r = s.push(make(pos, k));
            assert!(matches!(r, Step::Appended(_)), "pos {pos}: {r:?}");
        }
        let (nw, rows, px) = s.finish();
        assert_eq!((nw, rows), (cw, total));
        assert_eq!(px, d);
    }
}
