//! The kill line and all time limits.

use crate::policy::percent;
use crate::{Result, MIB};
use std::time::Duration;

pub const DEFAULT_KILL_AT: u8 = 90;

pub(super) const GRACE: Duration = Duration::from_secs(2);

pub(super) const GAP: Duration = Duration::from_secs(3);

pub(super) const GAP_CRITICAL: Duration = Duration::from_millis(500);

pub(super) const WINDOW: Duration = Duration::from_secs(60);

/// Without a visible culprit: at most this many actions per window.
pub(super) const MAX_ACTIONS: usize = 8;

/// If the same group is up again this soon, twice as many of its processes are hit
/// as last time.
pub(super) const STREAK: Duration = Duration::from_secs(30);

/// An action plans this many seconds of growth ahead: until the next one is possible.
pub(super) const AHEAD: u64 = 3;

/// If RAM is falling very fast, the action plans further ahead.
pub(super) const AHEAD_FAST: u64 = 5;

/// A single action never hits more processes than this.
pub(super) const MAX_VICTIMS: usize = 128;

/// While RAM is falling fast towards the line, a census is taken ahead of time and
/// kept at most this often. Once an action before the line is due, as often as
/// comparing two of them can show anything.
pub(super) const EARLY_EVERY: Duration = Duration::from_millis(500);

/// A census from before the line may be this old for the comparison with it to
/// show who is growing right now. Older ones are dropped.
pub(super) const EARLY_SPAN: std::ops::RangeInclusive<Duration> =
    Duration::from_millis(80)..=Duration::from_secs(3);

/// The regular look every 30 s keeps the size of every process too. It may be this
/// old to show which processes of a racing group have grown: a hog the kernel is
/// holding back grows in jerks, and the last moments alone miss some of its
/// processes.
pub(super) const LOOKBACK: std::ops::RangeInclusive<Duration> =
    Duration::from_secs(5)..=Duration::from_secs(60);

/// If there is no such census, a second one is taken after this pause. If it is
/// only too fresh, after the rest up to the minimum age.
pub(super) const PROBE_MS: u64 = 150;

/// The machine hangs if everything stood still for memory for at least half of this
/// long.
pub(super) const HANG_SPAN: Duration = Duration::from_secs(5);

/// From this long on a hang is ended. Moving a lot to zram or fetching a large program
/// back can stop everything for a few seconds too, and then it goes on.
pub(super) const HANG: Duration = Duration::from_secs(8);

/// After hanging for this long, a process of the largest group is hit even if no
/// culprit can be made out. Nobody can work with the machine any more by then.
pub(super) const HANG_LONG: Duration = Duration::from_secs(15);

/// An action against a hang frees at least this share of RAM in percent.
pub(super) const HANG_RELIEF: u8 = 5;

// Every 30 s remember how large each group is. Six of them reach back about three minutes.
pub(super) const SNAPSHOT: Duration = Duration::from_secs(30);

pub(super) const SNAPSHOTS: usize = 6;

pub fn kill_at(text: &str) -> Result<u8> {
    let n = text.parse::<u8>().unwrap_or(0);
    if (70..=97).contains(&n) {
        Ok(n)
    } else {
        crate::err("The kill line must be between 70 and 97 percent")
    }
}

fn at_most(total: u64, available: u64, kill_at: u8, parts: u128) -> bool {
    total > 0
        && available <= total
        && u128::from(available) * parts
            <= u128::from(total) * u128::from(100u8.saturating_sub(kill_at))
}

/// The kill line is reached. No rounding, exactly the line already counts.
pub fn high(total: u64, available: u64, kill_at: u8) -> bool {
    at_most(total, available, kill_at, 100)
}

/// Only half the reserve is left. From here on the waiting times no longer apply.
pub fn critical(total: u64, available: u64, kill_at: u8) -> bool {
    at_most(total, available, kill_at, 200)
}

/// Available RAM exactly at the kill line.
pub(super) fn line(total: u64, kill_at: u8) -> u64 {
    percent(total, 100u8.saturating_sub(kill_at))
}

/// RAM in use in whole percent, for messages.
pub(super) fn used_percent(total: u64, available: u64) -> u64 {
    let free = u128::from(available) * 100 / u128::from(total.max(1));
    100u64.saturating_sub(u64::try_from(free).unwrap_or(100))
}

/// After an action RAM should be below the line with some room to spare.
pub(super) const fn margin(total: u64) -> u64 {
    total / 100
}

pub(super) fn minimum(total: u64) -> u64 {
    (total / 100).clamp(1, 32 * MIB)
}
