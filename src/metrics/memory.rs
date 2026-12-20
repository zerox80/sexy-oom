//! RAM values from /proc/meminfo.

use crate::{err, Result};

pub(super) fn kib(s: &str) -> Option<u64> {
    s.parse::<u64>().ok()?.checked_mul(1024)
}

pub fn ram(text: &str) -> Result<(u64, u64)> {
    let field = |key: &str| {
        let line = text.lines().find_map(|s| s.strip_prefix(key))?;
        let mut fields = line.split_whitespace();
        let bytes = kib(fields.next()?)?;
        (fields.next()? == "kB").then_some(bytes)
    };
    match (field("MemTotal:"), field("MemAvailable:")) {
        (Some(t), Some(a)) if t > 0 && a <= t => Ok((t, a)),
        _ => err("MemTotal or MemAvailable is missing or invalid"),
    }
}
