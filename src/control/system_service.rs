//! The system service: ends processes from the kill line on, for all users and root.

use super::guard::Guard;
use super::mode::uid;
use super::notify::notify;
use super::STARTED;
use crate::metrics::Kernel;
use crate::{err, metrics, policy, read, size, termination, Result};
use std::sync::atomic::Ordering;
use std::thread::sleep;
use std::time::{Duration, Instant};
use std::{env, process};

/// The system service: runs as root, watches the whole machine and ends processes
/// from the kill line on, including those of root and other users. The soft limit
/// stays with the user services, because it belongs to the session of that user.
pub fn serve_system(kill_at: u8) -> Result<()> {
    if uid()? != 0 {
        return err(
            "The system service needs root rights. Set up with: sudo ramwache install-system",
        );
    }
    if env::var_os("NOTIFY_SOCKET").is_none() {
        return err("Please start as a service");
    }
    let kernel = Kernel::default();
    termination::check_support()?;
    if Guard::alive(&kernel).is_some_and(|other| other.pid != process::id()) {
        return err("The system service is already running");
    }
    let scope = termination::Scope::system(false);
    let mut watch = termination::Watch::new(kill_at);
    let rate = policy::fill_rate(metrics::cores());
    if let Err(e) = termination::pin_memory() {
        eprintln!("Own memory stays swappable: {e}");
    }
    let level = || metrics::ram(&read(&kernel.proc.join("meminfo"))?);
    level()?;
    Guard {
        pid: process::id(),
        kill_at,
    }
    .save(&kernel)?;
    notify()?;
    STARTED.store(true, Ordering::Relaxed);
    println!("System-wide active | Ending at {kill_at}% RAM in use | all users and root");
    let start = Instant::now();
    let mut misses = 0;
    let mut was_high = false;
    let mut unpublished = false;
    loop {
        // A single measuring error does not end the service. Otherwise the protection
        // would be gone exactly when the system is under pressure.
        let (total, avail) = match level() {
            Ok(v) => {
                misses = 0;
                v
            }
            Err(e) if misses < 30 => {
                if misses == 0 {
                    eprintln!("Measurement failed, trying again: {e}");
                }
                misses += 1;
                sleep(Duration::from_secs(1));
                continue;
            }
            Err(e) => return Err(e),
        };
        let acted = match watch.tick(&kernel, &scope, start, total, avail) {
            Ok(acted) => acted,
            Err(e) => {
                eprintln!("Process check: {e}");
                false
            }
        };
        if let Some(text) = watch.notice.take() {
            match Guard::publish(&kernel, &text) {
                Ok(()) => unpublished = false,
                Err(e) if !unpublished => {
                    eprintln!("Notice for the desktops not stored: {e}");
                    unpublished = true;
                }
                Err(_) => {}
            }
        }
        let high = termination::high(total, avail, kill_at);
        if high != was_high {
            let state = if high {
                "Kill line reached"
            } else {
                "Back below the kill line"
            };
            println!("{state} | {} available", size(avail));
            was_high = high;
        }
        if acted {
            sleep(Duration::from_millis(200));
            continue;
        }
        sleep(Duration::from_millis(policy::pause_ms(
            total,
            avail,
            kill_at,
            rate,
            watch.falling(),
        )));
    }
}
