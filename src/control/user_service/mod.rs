//! The user service: soft limit, desktop notices and, if needed, ending own apps.

mod soft;

use super::guard::Guard;
use super::mode::Mode;
use super::notify::{desktop_note, notify};
use super::relay::Relay;
use super::state::State;
use super::target::Target;
use super::STARTED;
use crate::metrics::Kernel;
use crate::{err, metrics, policy, size, termination, Result};
use soft::Soft;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::thread::sleep;
use std::time::{Duration, Instant};
use std::{env, process};

/// The scope in which this service may end processes.
fn scope_for(k: &Kernel, mode: Mode, wide: bool, target: &Target) -> Result<termination::Scope> {
    if !wide {
        return termination::Scope::new(k, mode, &target.path);
    }
    if mode != Mode::OpenRc {
        return err("Under systemd the system service ends processes for everyone: install-system");
    }
    Ok(termination::Scope::system(false))
}

/// Take back the limit of an earlier instance. If that one still runs, do not start.
fn take_over(target: &Target) -> Result<()> {
    if let Some(state) = State::load(&target.state)? {
        if Path::new(&format!("/proc/{}/exe", state.pid)).exists() && state.pid != process::id() {
            return err("Check the old instance, its process ID is still active");
        }
        target.restore()?;
    }
    Ok(())
}

/// The first pass succeeded: report the start.
fn announce(k: &Kernel, mode: Mode, kill_at: u8, wide: bool) -> Result<()> {
    if mode.systemd() {
        notify()?;
    }
    if wide {
        // So that status and preview know the system-wide scope.
        Guard {
            pid: process::id(),
            kill_at,
        }
        .save(k)?;
        println!("Ending at {kill_at}% applies to all processes of the machine, including root");
    }
    STARTED.store(true, Ordering::Relaxed);
    Ok(())
}

/// If the system service runs, it ends processes for everyone. Only the soft limit
/// stays here. Every change is reported once.
fn defers(k: &Kernel, before: bool, kill_at: u8) -> bool {
    // The own entry does not count as a foreign system service.
    let guard = Guard::alive(k).filter(|g| g.pid != process::id());
    if guard.is_some() != before {
        if let Some(guard) = guard {
            println!(
                "The system service ends processes at {}% for all users and root. The soft limit keeps running here.",
                guard.kill_at
            );
        } else {
            println!("No system service active any more. Ending at {kill_at}% runs here again.");
        }
    }
    guard.is_some()
}

/// `wide` exists only under `OpenRC`: the service already runs as root there and
/// then ends all processes of the machine from the kill line on, not just those of
/// its group.
pub fn serve(mode: Mode, reserve: u8, kill_at: u8, wide: bool) -> Result<()> {
    if mode.systemd() && env::var_os("NOTIFY_SOCKET").is_none() {
        return err("Please start as a service");
    }
    let least = policy::least_reserve(kill_at);
    if reserve < least {
        eprintln!("Reserve {reserve}% is not above the kill line {kill_at}%. Using {least}%.");
    }
    let reserve = reserve.max(least);
    let kernel = Kernel::default();
    let mut target = Target::new(&kernel, mode)?;
    target.kill_at = kill_at;
    termination::check_support()?;
    let scope = scope_for(&kernel, mode, wide, &target)?;
    let mut watch = termination::Watch::new(kill_at);
    let rate = policy::fill_rate(metrics::cores());
    take_over(&target)?;
    if let Err(e) = termination::pin_memory() {
        eprintln!("Own memory stays swappable: {e}");
    }
    let mut soft = Soft::new(&target, reserve, kill_at);
    let mut relay = Relay::new(&kernel);
    let mut deferred = false;
    let start = Instant::now();
    let mut prev = None;
    let mut ready = false;
    let mut misses = 0;
    loop {
        // After the start, a single error no longer ends the service.
        // Otherwise the protection would be gone exactly when the system is under pressure.
        let s = match kernel.sample(Some(&target.path)) {
            Ok(s) => {
                misses = 0;
                s
            }
            Err(e) if ready && misses < 30 => {
                if misses == 0 {
                    eprintln!("Measurement failed, trying again: {e}");
                }
                misses += 1;
                sleep(Duration::from_secs(1));
                continue;
            }
            Err(e) => return Err(e),
        };
        let p = policy::plan(&s, reserve);
        let now = start.elapsed().as_secs();
        // The start must succeed cleanly so that the installation notices errors.
        soft.adjust(&target, now, &s, &p, ready)?;
        if !ready {
            announce(&kernel, mode, kill_at, wide)?;
            ready = true;
        }
        deferred = defers(&kernel, deferred, kill_at);
        // The kill line applies regardless of swap, PSI and the soft target.
        // After a signal, read the measured values again for all further actions.
        let acted = !deferred
            && watch
                .tick(&kernel, &scope, start, s.total, s.avail)
                .unwrap_or_else(|e| {
                    eprintln!("Process check: {e}");
                    false
                });
        if mode.systemd() {
            for text in watch.notice.take().into_iter().chain(relay.poll(&kernel)) {
                desktop_note(&text);
            }
        }
        if acted {
            sleep(Duration::from_millis(200));
            continue;
        }
        let why = soft.reclaim(&kernel, &target, now, start, &s, &p);
        let state = if termination::high(s.total, s.avail, kill_at) {
            "Kill line reached"
        } else {
            p.state
        };
        if prev != Some((state, why)) {
            println!(
                "{} | {} available | {} MemoryHigh {} | {}",
                state,
                size(s.avail),
                mode.name(),
                size(soft.high().unwrap_or(p.high)),
                why
            );
            prev = Some((state, why));
        }
        // While the system service ends processes, the calm interval is enough here.
        let pause = if deferred {
            policy::pause_ms(s.total, s.avail, kill_at, policy::fill_rate(1), 0).max(100)
        } else {
            policy::pause_ms(s.total, s.avail, kill_at, rate, watch.falling())
        };
        sleep(Duration::from_millis(pause));
    }
}
