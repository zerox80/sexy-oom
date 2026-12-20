//! Find and check the monitored group.

use super::mode::{uid, Mode};
use super::systemctl::ctl;
use crate::metrics::Kernel;
use crate::{err, Result};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::{env, fs};

pub fn validate_group(raw: &str, mode: Mode, owner: u32) -> Result<&str> {
    let p = Path::new(raw);
    let expected = format!("user@{owner}.service");
    if p.is_absolute()
        && p.file_name() == Some(mode.name().as_ref())
        && p.parent().and_then(Path::file_name) == Some(expected.as_ref())
        && !p.components().any(|c| matches!(c, Component::ParentDir))
    {
        return Ok(raw.trim_start_matches('/'));
    }
    err(format!(
        "{} is not active in this user session",
        mode.name()
    ))
}

pub fn group(k: &Kernel, mode: Mode) -> Result<PathBuf> {
    let root = k.root();
    if !root.join("cgroup.controllers").is_file() {
        return err("cgroup v2 is missing under /sys/fs/cgroup");
    }
    let path = if mode.systemd() {
        let raw = ctl(&["show", "-p", "ControlGroup", "--value", mode.name()])?;
        root.join(validate_group(&raw, mode, uid()?)?)
    } else {
        root.join(mode.name())
    };
    if !path.join("memory.high").is_file() || !path.join("memory.current").is_file() {
        return err(format!(
            "No active group {} with memory controller",
            mode.name()
        ));
    }
    Ok(path)
}

pub fn state_path(systemd: bool) -> Result<PathBuf> {
    if !systemd {
        return Ok("/run/ramwache-rs.state".into());
    }
    let path = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .ok_or("No systemd user session")?;
    if !path.is_absolute() || fs::metadata(&path)?.uid() != uid()? {
        return err("Invalid XDG_RUNTIME_DIR");
    }
    Ok(path.join("ramwache-rs.state"))
}
