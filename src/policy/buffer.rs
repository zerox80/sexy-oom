//! The reserve of available RAM.

use crate::{err, Result};

pub fn reserve(text: &str) -> Result<u8> {
    let n = text.parse::<u8>().unwrap_or(0);
    if (5..=40).contains(&n) {
        Ok(n)
    } else {
        err("The reserve must be between 5 and 40 percent")
    }
}

// The reserve lies above the kill line. Otherwise the soft limit would only
// take effect when processes are already being ended.
pub const DEFAULT_RESERVE: u8 = 15;

pub fn percent(total: u64, pct: u8) -> u64 {
    u64::try_from(u128::from(total) * u128::from(pct) / 100).unwrap_or(u64::MAX)
}

/// Smallest sensible reserve for a kill line: one point more than the RAM left at that line.
pub const fn least_reserve(kill_at: u8) -> u8 {
    100u8.saturating_sub(kill_at).saturating_add(1)
}
