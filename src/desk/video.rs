//! Videoaufnahme unter macOS/Linux: folgt in einer späteren Version.

use std::path::PathBuf;

#[allow(dead_code)]
pub fn is_active() -> bool {
    false
}

#[allow(dead_code)]
pub fn request_stop() {}

/// ~/Movies/SpeedyCapture (macOS) bzw. ~/Videos/SpeedyCapture (Linux)
pub fn default_dir() -> PathBuf {
    super::sys::videos_dir().join("SpeedyCapture")
}
