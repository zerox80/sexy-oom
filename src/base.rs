//! Small helpers for the whole program: errors, reading files, displaying sizes.

use std::fs;
use std::path::Path;

pub const MIB: u64 = 1024 * 1024;

pub const GIB: u64 = 1024 * MIB;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub fn err<T>(msg: impl Into<String>) -> Result<T> {
    Err(msg.into().into())
}

pub fn read(path: &Path) -> Result<String> {
    Ok(fs::read_to_string(path)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .trim()
        .to_owned())
}

pub fn size(bytes: u64) -> String {
    if bytes >= GIB {
        format!("{:.2} GiB", bytes as f64 / GIB as f64)
    } else {
        format!("{:.1} MiB", bytes as f64 / MIB as f64)
    }
}
