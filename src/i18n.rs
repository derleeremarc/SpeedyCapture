//! Zweisprachigkeit (Deutsch / Englisch).
//! Texte stehen direkt im Code: `t("Öffnen", "Open")`.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Lang {
    De,
    En,
}

static LANG: AtomicU8 = AtomicU8::new(0);

pub fn set(lang: Lang) {
    LANG.store(if lang == Lang::En { 1 } else { 0 }, Ordering::Relaxed);
}

pub fn get() -> Lang {
    if LANG.load(Ordering::Relaxed) == 1 {
        Lang::En
    } else {
        Lang::De
    }
}

/// Wählt den Text in der aktuellen Sprache.
pub fn t(de: &'static str, en: &'static str) -> &'static str {
    if get() == Lang::En {
        en
    } else {
        de
    }
}

/// Sprache des Systems: Deutsch, falls die Windows-Oberfläche deutsch ist, sonst Englisch.
pub fn system() -> Lang {
    #[cfg(windows)]
    {
        let id = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
        if id & 0x3ff == 0x07 {
            return Lang::De;
        }
        Lang::En
    }
    #[cfg(not(windows))]
    {
        match std::env::var("LANG") {
            Ok(l) if l.starts_with("de") => Lang::De,
            _ => Lang::En,
        }
    }
}
