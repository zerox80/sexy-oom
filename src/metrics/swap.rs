//! Swap devices and zram.

use super::memory::kib;
use crate::{read, GIB, MIB};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zram {
    pub orig: u64,
    pub ram: u64,
    pub limit: u64,
}

impl Zram {
    pub fn parse(text: &str) -> Option<Self> {
        let mut v = text.split_whitespace();
        let orig = v.next()?.parse().ok()?;
        v.next()?.parse::<u64>().ok()?;
        let ram = v.next()?.parse().ok()?;
        let limit = v.next()?.parse().ok()?;
        Some(Self { orig, ram, limit })
    }
}

#[derive(Clone, Debug)]
pub struct Swap {
    pub name: String,
    pub total: u64,
    pub used: u64,
    pub priority: i32,
    pub zram: bool,
    pub stats: Option<Zram>,
}

impl Swap {
    pub fn example() -> Self {
        Self {
            name: "/dev/zram0".into(),
            total: 8 * GIB,
            used: 2 * GIB,
            priority: 100,
            zram: true,
            stats: Some(Zram {
                orig: 2 * GIB,
                ram: 800 * MIB,
                limit: 0,
            }),
        }
    }
}

pub fn swaps(text: &str, sys: &Path) -> Option<Vec<Swap>> {
    let mut lines = text.lines();
    if !lines.next()?.starts_with("Filename") {
        return None;
    }
    let mut list = Vec::new();
    for line in lines.filter(|x| !x.trim().is_empty()) {
        let mut fields = line.split_whitespace().rev();
        let priority = fields.next()?.parse().ok()?;
        let used = kib(fields.next()?)?;
        let total = kib(fields.next()?)?;
        if total == 0 || used > total {
            return None;
        }
        let kind = fields.next()?;
        let name = fields.next()?;
        if fields.next().is_some() {
            return None;
        }
        let zram = kind == "partition"
            && name
                .strip_prefix("/dev/zram")
                .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()));
        let stats = name
            .strip_prefix("/dev/")
            .filter(|_| zram)
            .and_then(|device| read(&sys.join("block").join(device).join("mm_stat")).ok())
            .and_then(|x| Zram::parse(&x));
        list.push(Swap {
            name: name.to_string(),
            total,
            used,
            priority,
            zram,
            stats,
        });
    }
    Some(list)
}

/// Free swap in general is not enough. All devices of the top priority
/// must fit the additional request.
pub fn zram_ok(list: Option<&[Swap]>, step: u64) -> Result<(), &'static str> {
    let list = list.ok_or("swap status unknown")?;
    if !list.iter().any(|d| d.zram) {
        return Err("no active zram swap");
    }
    let top = list.iter().map(|d| d.priority).max().ok_or("no swap")?;
    for d in list.iter().filter(|d| d.priority == top) {
        if !d.zram {
            return Err("other swap has the same or a higher priority");
        }
        let z = d.stats.ok_or("mm_stat missing")?;
        let low = |used: u64, cap: u64| {
            u128::from(used) * 10 >= u128::from(cap) * 9 || cap.saturating_sub(used) < 2 * step
        };
        if low(d.used, d.total) {
            return Err("zram almost full");
        }
        if z.limit > 0 && low(z.ram, z.limit) {
            return Err("zram at its RAM limit");
        }
        if z.orig >= 32 * MIB && u128::from(z.orig) * 10 < u128::from(z.ram) * 12 {
            return Err("zram saves too little RAM");
        }
    }
    Ok(())
}
