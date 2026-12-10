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

/// Sprache des Systems: Deutsch, falls die Oberfläche deutsch ist, sonst Englisch.
pub fn system() -> Lang {
    #[cfg(windows)]
    {
        let id = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
        if id & 0x3ff == 0x07 {
            return Lang::De;
        }
        Lang::En
    }
    #[cfg(target_os = "macos")]
    {
        if crate::desk::mac::prefers_german() {
            Lang::De
        } else {
            Lang::En
        }
    }
    #[cfg(target_os = "linux")]
    {
        // erste gesetzte Variable gilt (LANGUAGE kann eine Liste sein: "de_CH:de:en")
        let l = ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty())).unwrap_or_default();
        if l.starts_with("de") {
            Lang::De
        } else {
            Lang::En
        }
    }
}
