//! The individual sections of the status output.

use super::{zram_hint, Manager};
use crate::control::Mode;
use crate::metrics::{Kernel, Psi, Sample};
use crate::policy::plan;
use crate::{metrics, policy, read, size, termination, Result};
use std::path::Path;

pub(super) fn psi(p: Option<Psi>) -> String {
    p.map_or_else(
        || "not available".into(),
        |x| format!("some {:.2}%, full {:.2}%", x.some, x.full),
    )
}

/// The monitored group: usage, limit, PSI.
pub(super) fn apps(g: &Path, mode: Mode, s: &Sample) -> Result<()> {
    let raw = read(&g.join("memory.high"))?;
    let limit = if raw == "max" {
        "unlimited".into()
    } else {
        size(raw.parse()?)
    };
    println!(
        "Apps       {} in use {}, MemoryHigh {limit}",
        mode.name(),
        size(s.current)
    );
    println!("App-PSI    {}", psi(s.app_psi));
    if read(&g.join("cgroup.events"))?
        .lines()
        .any(|l| l == "populated 0")
    {
        let launch = if mode.systemd() {
            "sexy-oom run --"
        } else {
            "sexy-oom run --sudo --"
        };
        println!("Hint       Empty group. Start programs with {launch} PROGRAM.");
    }
    Ok(())
}

pub(super) fn swaps(s: &Sample) {
    let Some(list) = &s.swaps else {
        println!("Swap       status not readable");
        return;
    };
    if list.is_empty() {
        println!("Swap       none active");
    }
    for d in list {
        print!(
            "Swap       {}  {} / {} ({:.1}%), priority {}",
            d.name,
            size(d.used),
            size(d.total),
            d.used as f64 * 100.0 / d.total as f64,
            d.priority
        );
        if let Some(z) = d.stats {
            print!(", RAM in use {}", size(z.ram));
            if z.ram > 0 && z.orig > 0 {
                print!(", data/RAM {:.2}×", z.orig as f64 / z.ram as f64);
            }
            if z.limit > 0 {
                print!(", limit {}", size(z.limit));
            }
        }
        println!();
    }
}

/// Whether zram is preferred and has headroom, plus hints about zram and zswap.
pub(super) fn zram(k: &Kernel, s: &Sample, distro: &str, manager: Option<Manager>) {
    let z = metrics::zram_ok(s.swaps.as_deref(), policy::step_limit(s.total));
    println!(
        "zram       {}",
        z.err().unwrap_or("preferred and with headroom")
    );
    if s.swaps
        .as_ref()
        .is_some_and(|list| !list.iter().any(|d| d.zram))
    {
        if let Some(manager) = manager {
            let install = match manager {
                Manager::Systemd => "sudo sexy-oom install-system --zram",
                Manager::OpenRc => "sexy-oom install-openrc --zram",
            };
            println!("Hint       No zram swap. An installation with {install} sets one up.");
            if let Some(hint) = zram_hint(distro, manager) {
                println!("Hint       For zram, please check {hint}.");
            }
        }
    }
    if read(&k.sys.join("module/zswap/parameters/enabled"))
        .is_ok_and(|v| matches!(v.as_str(), "Y" | "1" | "y"))
    {
        println!("zswap      additional swap cache active");
    }
}

/// What the regulation is doing right now and why.
pub(super) fn regulation(k: &Kernel, g: &Path, s: &Sample, reserve: u8, kill_at: u8) {
    let p = plan(s, reserve);
    let reason = if !g.join("memory.reclaim").is_file() {
        "memory.reclaim missing"
    } else if p.reclaim > 0 && !k.swap_room(g, p.reclaim) {
        "swap limit of the group reached or unknown"
    } else {
        p.why
    };
    let level = if termination::high(s.total, s.avail, kill_at) {
        "kill line reached"
    } else {
        p.state
    };
    println!("Regulation {level} | {reason}");
}
