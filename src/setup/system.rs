//! Installation for the whole machine: system service plus a user service for everyone.

use super::checks::root_with_systemd;
use super::files::{create_file, create_text};
use super::predecessor;
use super::units::{
    system_unit, systemd_unit, GLOBAL_UNIT, MARKER, SERVICE, SYSTEM_BIN, SYSTEM_UNIT,
};
use crate::control::{sys, Guard, Mode};
use crate::metrics::Kernel;
use crate::{control, err, read, termination, Result};
use std::fs::File;
use std::path::Path;
use std::time::Duration;
use std::{fs, io};

/// Protection for the whole machine: a system service that also ends processes of root and
/// other users, plus the user service for every login.
pub fn install_system(reserve: u8, kill_at: u8, zram: bool) -> Result<()> {
    root_with_systemd("install-system")?;
    termination::check_support()?;
    predecessor::refuse()?;
    let files = [SYSTEM_BIN, SYSTEM_UNIT, GLOBAL_UNIT].map(Path::new);
    for p in files {
        if p.symlink_metadata().is_ok() {
            return err(format!(
                "{} already exists. Remove the old installation first with uninstall-system.",
                p.display()
            ));
        }
    }
    let kernel = Kernel::default();
    if !kernel.root().join("cgroup.controllers").is_file() {
        return err("No cgroup v2 hierarchy under /sys/fs/cgroup");
    }
    if Guard::alive(&kernel).is_some() {
        return err("The system service is already running");
    }
    let version = sys(&["show", "-p", "Version", "--value"])?;
    let major = version
        .split(|c: char| !c.is_ascii_digit())
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    if major < 247 {
        return err("systemd 247 or newer required");
    }
    if sys(&["list-unit-files", "--plain", "--no-legend", SERVICE]).is_ok_and(|out| {
        out.lines()
            .any(|line| line.split_whitespace().next() == Some(SERVICE))
    }) {
        return err("A unit sexy-oom.service already exists on the system");
    }
    // zram comes first: if this machine cannot have it, nothing is installed.
    if zram {
        super::swap()?;
    }
    eprintln!("Warning: From {kill_at}% RAM in use, suitable processes are ended automatically, including those of root and other users. Unsaved data can be lost.");
    let mut created = Vec::new();
    let mut started = false;
    let setup = (|| -> Result<()> {
        create_file(files[0], 0o755, |dst| {
            io::copy(&mut File::open("/proc/self/exe")?, dst)?;
            Ok(())
        })?;
        created.push(files[0]);
        create_text(files[1], 0o644, &system_unit(kill_at, zram))?;
        created.push(files[1]);
        let unit = systemd_unit(Mode::Apps, reserve, kill_at, SYSTEM_BIN);
        create_text(files[2], 0o644, &unit)?;
        created.push(files[2]);
        sys(&["daemon-reload"])?;
        started = true;
        sys(&["start", SERVICE])?;
        let mut confirmed = false;
        for _ in 0..50 {
            if Guard::alive(&kernel).is_some_and(|g| g.kill_at == kill_at) {
                confirmed = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if !confirmed {
            return err("No confirmation from the system service");
        }
        sys(&["enable", SERVICE])?;
        sys(&["--global", "enable", SERVICE])?;
        Ok(())
    })();
    if let Err(failure) = setup {
        eprintln!("Start aborted: {failure}");
        super::swap_stays();
        if started {
            let _ = sys(&["disable", "--now", SERVICE]);
            let _ = sys(&["--global", "disable", SERVICE]);
        }
        for f in created.iter().rev() {
            fs::remove_file(f)?;
        }
        sys(&["daemon-reload"])?;
        return err("Installation rolled back. Check the log: journalctl -u sexy-oom");
    }
    println!("sexy-oom now protects the whole machine. It ends processes from {kill_at}% RAM in use, including those of root and other users.");
    // Anyone who is already logged in gets their user service right away.
    for (user, group) in control::sessions() {
        // An own installation in the user directory takes precedence over the unit for everyone.
        if Path::new(&format!("/run/user/{user}/sexy-oom.state")).exists() {
            println!("UID {user} already runs its own user service and it stays in place. If it comes from a version before 3.0, remove it there with uninstall and log in again.");
            continue;
        }
        if control::ctl_as(user, group, &["daemon-reload"])
            && control::ctl_as(user, group, &["start", SERVICE])
        {
            println!("User service for UID {user} started: soft limit with {reserve}% reserve and desktop notices.");
        } else {
            println!("User service for UID {user} starts at the next login. To start it right now, run as that user: systemctl --user daemon-reload && systemctl --user start sexy-oom");
        }
    }
    println!("All other users get their service automatically at login.");
    Ok(())
}

pub fn uninstall_system() -> Result<()> {
    root_with_systemd("uninstall-system")?;
    let [bin, unit, global] = [SYSTEM_BIN, SYSTEM_UNIT, GLOBAL_UNIT].map(Path::new);
    let marked = |text: &str| text.lines().take(2).any(|s| s == MARKER);
    let text = read(unit)?;
    if !marked(&text) || !text.contains(" _serve system ") {
        return err("Unknown unit is kept");
    }
    let shared = global.symlink_metadata().is_ok();
    if shared && !marked(&read(global)?) {
        return err("Unknown user unit is kept");
    }
    for path in [bin, unit] {
        if !path.symlink_metadata()?.is_file() {
            return err("Unexpected file type, check the installation");
        }
    }
    if fs::read(bin)? != fs::read("/proc/self/exe")? {
        return err(format!("To remove, use the installed file {SYSTEM_BIN}"));
    }
    sys(&["disable", "--now", SERVICE])?;
    if shared {
        sys(&["--global", "disable", SERVICE])?;
    }
    // Stop running user services while their program is still there. Their unit
    // takes back the soft limit. Only then delete the files.
    let kernel = Kernel::default();
    let stopped = termination::stop_user_services(&kernel, bin);
    if stopped > 0 {
        let mut calm = 0;
        for _ in 0..100 {
            calm = if termination::count_running(&kernel, bin) == 0 {
                calm + 1
            } else {
                0
            };
            if calm >= 5 {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        println!("Running user services stopped: {stopped}");
    }
    for path in [global, unit, bin] {
        if path.symlink_metadata().is_ok() {
            fs::remove_file(path)?;
        }
    }
    sys(&["daemon-reload"])?;
    println!("sexy-oom removed. Programs that are already running keep running.");
    super::swap_stays();
    Ok(())
}
