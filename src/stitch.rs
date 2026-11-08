//! Scrolling-Screenshot: aufeinanderfolgende Bilder desselben Bereichs zu einem
//! langen Bild zusammensetzen.
//!
//! Verglichen wird zeilenweise über Prüfsummen. Feststehende Kopf- und Fußzeilen
//! (z. B. eine fixierte Navigationsleiste) werden erkannt: Kopfzeilen bleiben
//! nur oben, die Fußzeile kommt einmal ans Ende. Der rechte Rand (Scrollleiste,
//! deren Griff wandert) wird beim Vergleich ignoriert.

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
    /// Breite (in Pixeln), die beim Vergleich zählt
    cmp_w: usize,
    /// bisheriges Ergebnis ohne Fußzeile
    body: Vec<u8>,
    prev: Vec<u8>,
    prev_hash: Vec<u64>,
    /// Höhe der Fußzeile (wird beim ersten echten Scrollschritt festgelegt)
    footer: Option<usize>,
    last_dy: Option<usize>,
}

fn row_hashes(frame: &[u8], w: usize, h: usize, bpp: usize, cmp_w: usize) -> Vec<u64> {
    (0..h)
        .map(|y| {
            let row = &frame[y * w * bpp..(y * w + cmp_w) * bpp];
            // FNV-1a über 8-Byte-Blöcke
            let mut hsh: u64 = 0xcbf29ce484222325;
            let mut chunks = row.chunks_exact(8);
            for c in &mut chunks {
                hsh ^= u64::from_le_bytes(c.try_into().unwrap());
                hsh = hsh.wrapping_mul(0x100000001b3);
            }
            for &b in chunks.remainder() {
                hsh ^= b as u64;
                hsh = hsh.wrapping_mul(0x100000001b3);
            }
            hsh
        })
        .collect()
}

impl Stitcher {
    pub fn new(first: Vec<u8>, w: usize, h: usize, bpp: usize) -> Self {
        assert_eq!(first.len(), w * h * bpp);
        let sb = if w >= 160 { 24 } else { 0 };
        let cmp_w = w - sb;
        let prev_hash = row_hashes(&first, w, h, bpp, cmp_w);
        Stitcher { w, h, bpp, cmp_w, body: first.clone(), prev: first, prev_hash, footer: None, last_dy: None }
    }

    /// Bisherige Gesamthöhe
    pub fn height(&self) -> usize {
        self.body.len() / (self.w * self.bpp) + if self.footer.is_some() { self.footer.unwrap_or(0) } else { 0 }
    }

    pub fn push(&mut self, frame: Vec<u8>) -> Step {
        let (w, h, bpp) = (self.w, self.h, self.bpp);
        assert_eq!(frame.len(), w * h * bpp);
        let hb = row_hashes(&frame, w, h, bpp, self.cmp_w);
        let ha = &self.prev_hash;

        // praktisch gleich (blinkender Cursor o. Ä. erlaubt)?
        let same = ha.iter().zip(&hb).filter(|(a, b)| a == b).count();
        if same as f32 >= h as f32 * 0.985 {
            return Step::Unchanged;
        }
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
        let mut best: Option<(usize, f32, usize)> = None; // (dy, score, matched informative rows)
        for dy in 1..=region.saturating_sub(min_overlap) {
            // B[y] == A[y + dy] für y in top..end-dy
            let (mut hit, mut total, mut info_hit, mut info_total) = (0usize, 0usize, 0usize, 0usize);
            for y in top..end - dy {
                let m = hb[y] == ha[y + dy];
                total += 1;
                hit += m as usize;
                if informative[y + dy] {
                    info_total += 1;
                    info_hit += m as usize;
                }
            }
            if total == 0 {
                continue;
            }
            let score = if info_total >= 3 { info_hit as f32 / info_total as f32 } else { hit as f32 / total as f32 };
            let raw = hit as f32 / total as f32;
            if raw < 0.9 || score < 0.9 {
                continue;
            }
            let better = match best {
                None => true,
                Some((bdy, bs, bi)) => {
                    if (score - bs).abs() > 0.004 {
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
                best = Some((dy, score, info_hit));
            }
        }
        let Some((dy, _, _)) = best else { return Step::NoMatch };

        // Fußzeile festschreiben: Inhalt des ersten Bildes darunter abschneiden
        if self.footer.is_none() {
            self.footer = Some(footer);
            let keep = (self.body.len() / (w * bpp)) - footer;
            self.body.truncate(keep * w * bpp);
        }
        // neue Zeilen: B[end - dy .. end]
        self.body.extend_from_slice(&frame[(end - dy) * w * bpp..end * w * bpp]);
        self.prev = frame;
        self.prev_hash = hb;
        self.last_dy = Some(dy);
        Step::Appended(dy)
    }

    /// Fertiges Bild: (Breite, Höhe, Pixel)
    pub fn finish(mut self) -> (usize, usize, Vec<u8>) {
        let (w, h, bpp) = (self.w, self.h, self.bpp);
        if let Some(f) = self.footer {
            self.body.extend_from_slice(&self.prev[(h - f) * w * bpp..]);
        }
        let rows = self.body.len() / (w * bpp);
        (w, rows, self.body)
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

    #[test]
    fn detects_no_overlap() {
        let (w, h, total) = (200, 100, 1000);
        let d = doc(w, total);
        let mut s = Stitcher::new(frame(&d, w, h, 0, 0, 0), w, h, 1);
        assert_eq!(s.push(frame(&d, w, h, 400, 0, 0)), Step::NoMatch);
    }
}
