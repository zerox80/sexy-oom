//! Checks before an installation.

use super::files::Paths;
use super::units::SERVICE;
use crate::control::{check_version, ctl, systemd, uid, Mode, State};
use crate::metrics::Kernel;
use crate::{control, err, read, Result};
use std::fs;

pub(super) fn check(mode: Mode, paths: &Paths) -> Result<()> {
    crate::termination::check_support()?;
    for p in paths.files() {
        if p.symlink_metadata().is_ok() {
            return err(format!(
                "{} already exists. Remove the old installation first.",
                p.display()
            ));
        }
    }
    let kernel = Kernel::default();
    let root = kernel.root();
    if !root.join("cgroup.controllers").is_file() {
        return err("No cgroup v2 hierarchy under /sys/fs/cgroup");
    }
    let state = control::state_path(mode.systemd())?;
    if state.exists() {
        let running = State::load(&state)
            .ok()
            .flatten()
            .filter(|s| control::alive(&kernel, s));
        return err(match running {
            Some(s) => format!("sexy-oom already runs as process {}", s.pid),
            None => format!(
                "sexy-oom was not stopped cleanly. To take back its soft limit and remove {}, run: sexy-oom _reset {}",
                state.display(),
                mode.name()
            ),
        });
    }
    if mode.systemd() {
        check_version(&ctl(&["show", "-p", "Version", "--value"])?)?;
        // After a removal systemd can still have the old unit in memory, after
        // uninstall-system every user manager does. A reload makes it forget.
        ctl(&["daemon-reload"])?;
        for op in ["list-units", "list-unit-files"] {
            // The slice of --only-run stays loaded after a removal, also with programs
            // in it. It only belongs to somebody else if there is a unit file for it.
            let slice = mode == Mode::Private && op == "list-unit-files";
            let entries = ctl(&[op, "--all", "--plain", "--no-legend"])?;
            if entries
                .lines()
                .filter_map(|line| line.split_whitespace().next())
                .any(|x| x == SERVICE || (slice && x == mode.name()))
            {
                return err("A sexy-oom unit already exists");
            }
        }
        if let Ok(g) = control::group(&kernel, mode) {
            if read(&g.join("memory.high"))? != "max" {
                return err("Existing limit is kept. Use install --only-run if needed");
            }
        }
    } else {
        if root.join(mode.name()).exists() {
            return err("The cgroup sexy-oom.apps already exists. Check it before installing");
        }
        if !read(&root.join("cgroup.controllers"))?
            .split_whitespace()
            .any(|s| s == "memory")
        {
            return err("Memory controller missing");
        }
        if !read(&root.join("cgroup.subtree_control"))?
            .split_whitespace()
            .any(|s| s == "memory")
            && !conf_yes("sexy_oom_enable_memory")
        {
            return err("Memory controller not active for subgroups. Check the option sexy_oom_enable_memory=yes in /etc/conf.d/sexy-oom");
        }
    }
    Ok(())
}

/// Whether the settings of the `OpenRC` service switch this on.
fn conf_yes(name: &str) -> bool {
    let conf = fs::read_to_string("/etc/conf.d/sexy-oom").unwrap_or_default();
    says_yes(&conf, name)
}

pub(super) fn says_yes(conf: &str, name: &str) -> bool {
    conf.lines().any(|l| {
        l.trim()
            .strip_prefix(name)
            .and_then(|rest| rest.strip_prefix('='))
            .is_some_and(|value| matches!(value, "yes" | "\"yes\""))
    })
}

pub(super) fn root_with_systemd(action: &str) -> Result<()> {
    if uid()? != 0 {
        return err(format!(
            "{action} needs administrator rights, so run it with sudo"
        ));
    }
    if !systemd() {
        return err("No systemd found. Use install-openrc on OpenRC");
    }
    Ok(())
}
