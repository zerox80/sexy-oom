//! Measuring interval and step.

use super::buffer::percent;
use crate::{GIB, MIB};

/// How fast a program can fill RAM before a measurement shows it: a bit more than
/// 1 GiB per second and core. At least 6 GiB per second apply, the same figure
/// earlyoom uses.
pub fn fill_rate(cores: usize) -> u64 {
    let cores = u64::try_from(cores).unwrap_or(u64::MAX);
    cores.saturating_mul(5 * GIB / 4).max(6 * GIB)
}

/// If RAM is falling very fast, the guard acts this many seconds before the
/// kill line.
pub const LEAD: u64 = 1;

/// From this many seconds before the kill line on, at the highest pace of the last
/// seconds, the guard keeps a close watch: it measures at least ten times per second,
/// counts the processes ahead of time and acts if the machine stalls.
pub const WATCH: u64 = 3;

/// Milliseconds until the next measurement. The closer to the kill line, the
/// shorter: even at the fill rate `rate`, RAM must not reach the line before then.
/// If RAM is currently falling by `fall` bytes per second, twice that speed counts,
/// because it can still increase, and the target is the point RAM reaches at this
/// speed `LEAD` seconds before the line. Then it measures up to 50 times per second,
/// and never less than ten times while the line is within `WATCH` seconds.
pub fn pause_ms(total: u64, avail: u64, kill_at: u8, rate: u64, fall: u64) -> u64 {
    let room = avail.saturating_sub(percent(total, 100u8.saturating_sub(kill_at)));
    let falling = fall >= total / 100;
    let least = if falling { 20 } else { 50 };
    let most = if falling && room <= fall.saturating_mul(WATCH) {
        100
    } else {
        1000
    };
    let rate = rate.max(fall.saturating_mul(2));
    let ahead = room.saturating_sub(fall.saturating_mul(LEAD));
    (ahead / (rate / 1000).max(1)).clamp(least, most)
}

pub fn step_limit(total: u64) -> u64 {
    (total / 200).min(64 * MIB)
}
