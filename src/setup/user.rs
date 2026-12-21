//! Installation for one user (systemd) or as an `OpenRC` service.

use super::checks::check;
use super::files::{create_file, create_text, Paths};
use super::openrc::rc;
use super::units::{systemd_unit, MARKER, PRIVATE_UNIT, RC_UNIT, SERVICE, USER_PROGRAM};
use crate::cli::Options;
use crate::control::{ctl, Mode, State};
use crate::metrics::Kernel;
use crate::{control, err, read, Result};
use std::fs::File;
use std::path::PathBuf;
use std::time::Duration;
use std::{fs, io};

/// Put `value` as the default into `${name:-...}` of the script, whatever the default
/// was before. A script without that variable is an error, not a silent no-op.
pub(super) fn with_default(script: &str, name: &str, value: &str) -> Result<String> {
    let open = format!("${{{name}:-");
    let missing = || format!("The OpenRC script has no default for {name}");
    let (head, rest) = script.split_once(&open).ok_or_else(missing)?;
    let (_, tail) = rest.split_once('}').ok_or_else(missing)?;
    Ok(format!("{head}{open}{value}}}{tail}"))
}

/// The `OpenRC` script with the chosen values as defaults.
pub(super) fn rc_unit(reserve: u8, kill_at: u8, wide: bool, zram: bool) -> Result<String> {
    let script = with_default(RC_UNIT, "sexy_oom_reserve", &reserve.to_string())?;
    let script = with_default(&script, "sexy_oom_kill_at", &kill_at.to_string())?;
    let scope = if wide { "system" } else { "group" };
    let script = with_default(&script, "sexy_oom_scope", scope)?;
    with_default(&script, "sexy_oom_zram", if zram { "yes" } else { "no" })
}

/// How far the setup got. This decides what an abort rolls back.
#[derive(Default)]
struct Progress<'a> {
    created: Vec<&'a PathBuf>,
    started: bool,
    enabling: bool,
}

/// Create the files, start the service and wait for its confirmation.
fn set_up<'a>(
    chosen: Options,
    wide: bool,
    paths: &'a Paths,
    done: &mut Progress<'a>,
) -> Result<()> {
    let Options {
        mode,
        reserve,
        kill_at,
        zram,
    } = chosen;
    let systemd = mode.systemd();
    create_file(&paths.bin, 0o755, |dst| {
        io::copy(&mut File::open("/proc/self/exe")?, dst)?;
        Ok(())
    })?;
    done.created.push(&paths.bin);
    if let Some(p) = &paths.extra {
        create_text(p, 0o644, PRIVATE_UNIT)?;
        done.created.push(p);
    }
    if systemd {
        let unit = systemd_unit(mode, reserve, kill_at, USER_PROGRAM);
        create_text(&paths.unit, 0o644, &unit)?;
    } else {
        create_text(&paths.unit, 0o755, &rc_unit(reserve, kill_at, wide, zram)?)?;
    }
    done.created.push(&paths.unit);
    if systemd {
        ctl(&["daemon-reload"])?;
        done.started = true;
        ctl(&["start", SERVICE])?;
    } else {
        rc("start")?;
        done.started = true;
    }
    let state = control::state_path(systemd)?;
    let kernel = Kernel::default();
    for _ in 0..50 {
        if let Some(s) = State::load(&state)? {
            if s.mode == mode && control::active(&kernel, &s) {
                done.enabling = true;
                if systemd {
                    ctl(&["enable", SERVICE])?;
                } else {
                    rc("add")?;
                }
                println!(
                    "sexy-oom active for {}. Target {}% available RAM. Ends processes from {}% in use.",
                    mode.name(),
                    s.reserve,
                    s.kill_at
                );
                return Ok(());
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    err("No confirmation of the memory limit")
}

/// Roll back an aborted start: service, autostart and files.
fn roll_back(mode: Mode, done: &Progress<'_>) -> Result<()> {
    let systemd = mode.systemd();
    if done.started {
        if systemd {
            ctl(&["stop", SERVICE])?;
        } else {
            rc("stop")?;
        }
        control::reset(mode)?;
    }
    if done.enabling {
        let cleanup = if systemd {
            ctl(&["disable", SERVICE]).map(|_| ())
        } else {
            rc("del")
        };
        if let Err(e) = cleanup {
            eprintln!("Please check the autostart after the abort: {e}");
        }
    }
    for f in done.created.iter().rev() {
        fs::remove_file(f)?;
    }
    if systemd {
        ctl(&["daemon-reload"])?;
    }
    Ok(())
}

pub fn install(chosen: Options, wide: bool) -> Result<()> {
    let mode = chosen.mode;
    let paths = Paths::new(mode)?;
    check(mode, &paths)?;
    // zram comes first: if this machine cannot have it, nothing is installed.
    if chosen.zram {
        super::swap()?;
    }
    eprintln!("Warning: From {}% RAM in use, suitable processes are ended automatically. Unsaved data can be lost.", chosen.kill_at);
    let mut done = Progress::default();
    if let Err(failure) = set_up(chosen, wide, &paths, &mut done) {
        eprintln!("Start aborted: {failure}");
        super::swap_stays();
        roll_back(mode, &done)?;
        return err("Installation rolled back. Check the service log");
    }
    Ok(())
}

pub fn uninstall(systemd: bool) -> Result<()> {
    let mut mode = if systemd { Mode::Apps } else { Mode::OpenRc };
    let mut paths = Paths::new(mode)?;
    let unit = read(&paths.unit)?;
    if systemd && unit.contains("_serve sexyoom.slice ") {
        mode = Mode::Private;
        paths = Paths::new(mode)?;
    }
    for path in paths.files() {
        if !path.symlink_metadata()?.is_file() {
            return err("Unexpected file type, check the installation");
        }
    }
    if !unit.lines().take(2).any(|s| s == MARKER) {
        return err("Unknown unit is kept");
    }
    if let Some(path) = &paths.extra {
        if read(path)? != PRIVATE_UNIT.trim() {
            return err("Modified slice file is kept");
        }
    }
    if fs::read(&paths.bin)? != fs::read("/proc/self/exe")? {
        return err(format!(
            "To remove, use the installed file {}",
            paths.bin.display()
        ));
    }
    if systemd {
        ctl(&["disable", "--now", SERVICE])?;
    } else {
        if rc("status").is_ok() {
            rc("stop")?;
        }
        rc("del")?;
    }
    control::reset(mode)?;
    for p in paths.files().iter().rev() {
        fs::remove_file(p)?;
    }
    if systemd {
        ctl(&["daemon-reload"])?;
    }
    println!("sexy-oom removed. Apps that are already running keep running.");
    super::swap_stays();
    Ok(())
}
