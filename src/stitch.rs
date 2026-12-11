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
}

/// Prüfsummen je Zeile über die Spaltenabschnitte `runs` (jeweils `x0..x1`)
fn row_hashes(frame: &[u8], w: usize, h: usize, bpp: usize, runs: &[(usize, usize)]) -> Vec<u64> {
    (0..h)
        .map(|y| {
            // FNV-1a über 8-Byte-Blöcke
            let mut hsh: u64 = 0xcbf29ce484222325;
            for &(x0, x1) in runs {
                let row = &frame[(y * w + x0) * bpp..(y * w + x1) * bpp];
                let mut chunks = row.chunks_exact(8);
                for c in &mut chunks {
                    hsh ^= u64::from_le_bytes(c.try_into().unwrap());
                    hsh = hsh.wrapping_mul(0x100000001b3);
                }
                for &b in chunks.remainder() {
                    hsh ^= b as u64;
                    hsh = hsh.wrapping_mul(0x100000001b3);
                }
            }
            hsh
        })
        .collect()
}

impl Stitcher {
    pub fn new(first: Vec<u8>, w: usize, h: usize, bpp: usize) -> Self {
        assert_eq!(first.len(), w * h * bpp);
        Stitcher { w, h, bpp, body: first.clone(), prev: first, footer: None, last_dy: None, moved: None }
    }

    /// Bisherige Gesamthöhe
    pub fn height(&self) -> usize {
        self.body.len() / (self.w * self.bpp) + self.footer.unwrap_or(0)
    }

    pub fn push(&mut self, frame: Vec<u8>) -> Step {
        let (w, h, bpp) = (self.w, self.h, self.bpp);
        assert_eq!(frame.len(), w * h * bpp);

        // Welche Zeilen und Spalten haben sich verändert?
        let mut diff_rows = 0usize;
        let mut col = vec![false; w];
        for y in 0..h {
            let a = &self.prev[y * w * bpp..(y + 1) * w * bpp];
            let b = &frame[y * w * bpp..(y + 1) * w * bpp];
            if a == b {
                continue;
            }
            diff_rows += 1;
            for (x, (p, q)) in a.chunks_exact(bpp).zip(b.chunks_exact(bpp)).enumerate() {
                if p != q {
                    col[x] = true;
                }
            }
        }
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
        let ha = row_hashes(&self.prev, w, h, bpp, &runs);
        let hb = row_hashes(&frame, w, h, bpp, &runs);

        // feststehender Kopf- und Fußbereich
        let top = ha.iter().zip(&hb).take_while(|(a, b)| a == b).count();
        let bottom_now = ha.iter().rev().zip(hb.iter().rev()).take_while(|(a, b)| a == b).count();
        let footer = self.footer.unwrap_or(bottom_now).min(h.saturating_sub(top + 8));
        let end = h - footer;
        if end <= top + 8 {
            return Step::NoMatch;
        }
        let region = end - top;

        // „Informative“ Zeilen: unterscheiden sich von der Zeile darüber
        let informative: Vec<bool> = (0..h).map(|y| y == 0 || ha[y] != ha[y - 1]).collect();

        let min_overlap = (region / 6).max(6);
        // Ein zusammenhängender Streifen darf nicht passen: Viele Seiten verändern
        // ihre feste Kopfzeile beim ersten Scrollen (kleiner, Schatten …), ein
        // Bildkarussell wechselt, ein Banner blendet sich ein. Der Streifen wird so
        // klein wie möglich gewählt (höchstens die halbe Überlappung); außerhalb muss
        // es streng passen. Verstreute Abweichungen – typisch für einen falschen
        // Versatz bei ähnlich aussehendem Inhalt – lassen sich so nicht wegerklären.
        // (dy, Streifenhöhe, Trefferquote, passende informative Zeilen)
        let mut best: Option<(usize, usize, f32, usize)> = None;
        let mut m = Vec::with_capacity(region);
        for dy in 1..=region.saturating_sub(min_overlap) {
            // B[y] == A[y + dy] für y in top..end-dy
            m.clear();
            m.extend((top..end - dy).map(|y| hb[y] == ha[y + dy]));
            let n = m.len();
            // Streifen mit den meisten Abweichungen (größte Teilsumme: +1 Abweichung, −1 Treffer)
            let (mut cur, mut cur_start, mut band_sum, mut b0, mut b1) = (0i64, 0usize, 0i64, 0usize, 0usize);
            for (i, &ok) in m.iter().enumerate() {
                if cur <= 0 {
                    cur = 0;
                    cur_start = i;
                }
                cur += if ok { -1 } else { 1 };
                if cur > band_sum {
                    (band_sum, b0, b1) = (cur, cur_start, i + 1);
                }
            }
            let band = b1 - b0;
            if band * 2 > n || n - band < min_overlap {
                continue;
            }
            let (mut hit, mut info_hit, mut info_total) = (0usize, 0usize, 0usize);
            for (i, &ok) in m.iter().enumerate() {
                if i >= b0 && i < b1 {
                    continue;
                }
                hit += ok as usize;
                if informative[top + i + dy] {
                    info_total += 1;
                    info_hit += ok as usize;
                }
            }
            let rest = n - band;
            let raw = hit as f32 / rest as f32;
            let score = if info_total >= 3 { info_hit as f32 / info_total as f32 } else { raw };
            // ohne Streifen wie bisher, mit Streifen etwas strenger
            let need = if band == 0 { 0.9 } else { 0.93 };
            if raw < need || score < need {
                continue;
            }
            let better = match best {
                None => true,
                Some((bdy, bband, bs, bi)) => {
                    if band.abs_diff(bband) > 8 {
                        band < bband
                    } else if (score - bs).abs() > 0.004 {
                        score > bs
                    } else if let Some(exp) = self.last_dy {
                        // gleich gut: näher an der bisherigen Schrittweite
                        (dy as i64 - exp as i64).abs() < (bdy as i64 - exp as i64).abs()
                    } else {
                        info_hit > bi
                    }
                }
            };
            if better {
                best = Some((dy, band, score, info_hit));
            }
        }
        let Some((dy, _, _, _)) = best else { return Step::NoMatch };

        // Fußzeile festschreiben: Inhalt des ersten Bildes darunter abschneiden
        if self.footer.is_none() {
            self.footer = Some(footer);
            let keep = (self.body.len() / (w * bpp)) - footer;
            self.body.truncate(keep * w * bpp);
        }
        // neue Zeilen: B[end - dy .. end]
        self.body.extend_from_slice(&frame[(end - dy) * w * bpp..end * w * bpp]);
        self.prev = frame;
        self.last_dy = Some(dy);
        // Bewegt hat sich, was in diesem Schritt nicht unverändert blieb
        let (m0, m1) = (runs.first().map_or(block.0, |r| r.0), block.1);
        self.moved = Some(match self.moved {
            None => (m0, m1),
            Some((a, b)) => (a.min(m0), b.max(m1)),
        });
        Step::Appended(dy)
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
        // geprüft wird nur der angesetzte Teil (ohne Fußzeile)
        let first = h - self.footer.unwrap_or(0);
        let last = rows - self.footer.unwrap_or(0);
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

