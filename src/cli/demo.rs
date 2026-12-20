//! The demo command: play through the regulation without changing anything on the system.

use crate::metrics::{Psi, Sample};
use crate::policy::{plan, DEFAULT_RESERVE};
use crate::termination::DEFAULT_KILL_AT;
use crate::{size, termination, GIB};

pub fn demo() {
    println!(
        "Simulation with 16 GiB RAM, target {DEFAULT_RESERVE}% available, kill line at {DEFAULT_KILL_AT}%. No changes to the system."
    );
    println!("RAM in use   MemoryHigh     Action on a suitable process");
    for (pct, condition) in [
        (25, ""),
        (14, ""),
        (11, ""),
        (10, ""),
        (8, ""),
        (7, "zram full"),
        (6, "high PSI"),
        (4, "no swap"),
        (16, ""),
    ] {
        let mut s = Sample::example(pct);
        match condition {
            "zram full" => {
                if let Some(swap) = s.swaps.as_mut().and_then(|list| list.first_mut()) {
                    swap.used = 8 * GIB;
                }
            }
            "high PSI" => {
                s.app_psi = Some(Psi {
                    some: 12.0,
                    full: 4.0,
                });
            }
            "no swap" => s.swaps = Some(vec![]),
            _ => {}
        }
        let p = plan(&s, DEFAULT_RESERVE);
        let action = if termination::critical(s.total, s.avail, DEFAULT_KILL_AT) {
            "SIGTERM, SIGKILL right away if it does not improve".to_owned()
        } else if termination::high(s.total, s.avail, DEFAULT_KILL_AT) {
            "SIGTERM, SIGKILL after 2 s if needed".to_owned()
        } else if p.reclaim > 0 {
            format!("reclaim {}", size(p.reclaim))
        } else {
            "no signal".to_owned()
        };
        println!(
            "{:3}%         {:15}{action} {}",
            100 - pct,
            size(p.high),
            condition
        );
    }
    println!("Independent examples, before any waiting and permission checks. No signal is sent.");
}
