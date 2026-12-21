//! The status command: RAM, zram, PSI and the services at a glance.

mod lines;

use crate::control::{active, alive, current_state, Mode};
use crate::metrics::Kernel;
use crate::policy::{percent, DEFAULT_RESERVE};
use crate::termination::DEFAULT_KILL_AT;
use crate::{control, size, Result};
use std::fs;

pub fn distribution(text: &str) -> &str {
    text.lines()
        .find_map(|line| line.strip_prefix("ID="))
        .map(|v| v.trim().trim_matches(['"', '\'']))
        .filter(|id| {
            !id.is_empty()
                && id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        })
        .unwrap_or("linux")
}

/// The service managers sexy-oom can be installed with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Manager {
    Systemd,
    OpenRc,
}

impl Manager {
    const fn name(self) -> &'static str {
        match self {
            Self::Systemd => "systemd",
            Self::OpenRc => "OpenRC",
        }
    }
}

pub fn zram_hint(id: &str, manager: Manager) -> Option<&'static str> {
    match (id, manager) {
        ("fedora", Manager::Systemd) => Some("zram-generator-defaults"),
        ("arch", Manager::Systemd) => Some("zram-generator and /etc/systemd/zram-generator.conf"),
        ("gentoo", Manager::OpenRc) => Some("sys-block/zram-init and /etc/conf.d/zram-init"),
        _ => None,
    }
}

fn manager(k: &Kernel) -> Option<Manager> {
    if k.systemd() {
        Some(Manager::Systemd)
    } else if k.run.join("openrc/softlevel").exists() {
        Some(Manager::OpenRc)
    } else {
        None
    }
}

/// The state of the own service: the user service, or the `OpenRC` service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Service {
    /// Running, and its soft limit is set.
    Active,
    /// Running, but its soft limit is not set right now. Ending processes at the kill
    /// line keeps working anyway.
    Paused,
    /// Not running, or not confirmed.
    Inactive,
}

/// The lines for the two services. `own` means: there is a service of its own here,
/// `service` is its state.
fn services(systemd: bool, wide: bool, own: bool, service: Service) {
    let system = match (wide, systemd) {
        (true, _) => "active | also ends processes of root and other users",
        (false, true) => "not set up | to set up: sudo sexy-oom install-system",
        (false, false) => "not set up | to set up: sexy-oom install-openrc --system",
    };
    println!("System-wide {system}");
    if !own {
        return;
    }
    let part = match (service, wide, systemd) {
        (Service::Active, true, true) => "active | soft limit and desktop notices",
        (Service::Active, true, false) => "active | soft limit for sexy-oom.apps",
        (Service::Active, false, true) => "active | ends your own apps only",
        (Service::Active, false, false) => "active | ends only programs in sexy-oom.apps",
        (Service::Paused, ..) => "active, soft limit paused",
        (Service::Inactive, true, true) => {
            "inactive | without it the soft limit and desktop notices are missing"
        }
        (Service::Inactive, ..) => "inactive or not confirmed",
    };
    let label = if systemd { "User" } else { "Service" };
    println!("{label:<10} {part}");
}

pub fn status() -> Result<()> {
    let kernel = Kernel::default();
    let release = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let distro = distribution(&release);
    let manager = manager(&kernel);
    let systemd = manager == Some(Manager::Systemd);
    let guard = control::Guard::alive(&kernel);
    // Under systemd, root has no user service of its own. The system service counts there.
    let own = !(systemd && control::uid()? == 0);
    let state = if own {
        current_state().unwrap_or_else(|e| {
            eprintln!("Runtime data: {e}");
            None
        })
    } else {
        None
    };
    let mode = state.as_ref().map_or_else(
        || if systemd { Mode::Apps } else { Mode::OpenRc },
        |s| s.mode,
    );
    let reserve = state.as_ref().map_or(DEFAULT_RESERVE, |s| s.reserve);
    let kill_at = guard.map_or_else(
        || state.as_ref().map_or(DEFAULT_KILL_AT, |s| s.kill_at),
        |g| g.kill_at,
    );
    let g = if own {
        control::group(&kernel, mode)
            .map_err(|e| eprintln!("Hint: {e}"))
            .ok()
    } else {
        None
    };
    let s = kernel.sample(g.as_deref())?;
    let goal = percent(s.total, reserve);
    let running = state.as_ref().filter(|s| alive(&kernel, s));
    let service = match running {
        Some(s) if active(&kernel, s) => Service::Active,
        Some(_) => Service::Paused,
        None => Service::Inactive,
    };
    services(systemd, guard.is_some(), own, service);
    println!(
        "System     {distro} | {} | {}",
        manager.map_or("no supported service manager detected", Manager::name),
        std::env::consts::ARCH
    );
    println!(
        "RAM        {} of {} available ({:.1}%)",
        size(s.avail),
        size(s.total),
        s.avail as f64 * 100.0 / s.total as f64
    );
    if own {
        let diff = if s.avail < goal {
            format!("{} missing", size(goal - s.avail))
        } else {
            "reached".into()
        };
        println!("Target     {reserve}% = {} | {diff}", size(goal));
    }
    let used = 100.0 * (s.total - s.avail) as f64 / s.total as f64;
    if guard.is_some() || running.is_some() {
        println!(
            "Kill       at {kill_at}% RAM in use | now {used:.2}% | SIGTERM, then SIGKILL if needed"
        );
    } else {
        println!("Kill       no service active | now {used:.2}% RAM in use");
    }
    println!("PSI 10 s   {}", lines::psi(s.sys_psi));
    if let Some(g) = &g {
        lines::apps(g, mode, &s)?;
    }
    lines::swaps(&s);
    lines::zram(&kernel, &s, distro, manager);
    if let Some(g) = &g {
        lines::regulation(&kernel, g, &s, reserve, kill_at);
    }
    Ok(())
}
