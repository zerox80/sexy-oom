//! Calls to systemd: user instance, system instance and on behalf of logged-in users.

use super::detach::detach;
use crate::{err, Result};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::Duration;

fn systemctl(user: bool, args: &[&str]) -> Result<String> {
    let mut cmd = Command::new("/usr/bin/systemctl");
    if user {
        cmd.arg("--user");
    }
    let out = cmd
        .args(["--no-pager", "--no-ask-password"])
        .args(args)
        .output()?;
    if !out.status.success() {
        return err(format!(
            "systemctl {}: {}",
            args.first().copied().unwrap_or_default(),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8(out.stdout)?.trim().to_owned())
}

/// The systemd instance of the logged-in user.
pub fn ctl(args: &[&str]) -> Result<String> {
    systemctl(true, args)
}

/// The systemd instance of the machine, root only.
pub fn sys(args: &[&str]) -> Result<String> {
    systemctl(false, args)
}

/// Refuse a systemd older than 247. `version` is what `systemctl show -p Version --value`
/// says, for example `255.4-1-arch` or `256~rc1`.
pub fn check_version(version: &str) -> Result<()> {
    let major = version
        .split(|c: char| !c.is_ascii_digit())
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    if major < 247 {
        return err("systemd 247 or newer required");
    }
    Ok(())
}

/// Logged-in users with their own systemd instance as (UID, GID).
pub fn sessions() -> Vec<(u32, u32)> {
    let mut list = Vec::new();
    let Ok(entries) = fs::read_dir("/run/user") else {
        return list;
    };
    for entry in entries.flatten() {
        let uid = entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse::<u32>().ok());
        let (Some(uid), Ok(meta)) = (uid, entry.metadata()) else {
            continue;
        };
        if uid >= 1000
            && uid != 65534
            && meta.is_dir()
            && meta.uid() == uid
            && entry.path().join("systemd/private").exists()
        {
            list.push((uid, meta.gid()));
        }
    }
    list.sort_unstable();
    list
}

/// A program that root starts with the rights of another user. From its start on it
/// belongs to that user, who can attach to it with a debugger. That is why it must not
/// keep anything of root: with the terminal the user could type commands into the shell
/// of root, and through the working directory reach files behind a closed directory.
pub(super) fn as_user(program: &str, uid: u32, gid: u32) -> Command {
    let dir = format!("/run/user/{uid}");
    let mut cmd = Command::new(program);
    cmd.env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("XDG_RUNTIME_DIR", &dir)
        .env("DBUS_SESSION_BUS_ADDRESS", format!("unix:path={dir}/bus"))
        .uid(uid)
        .gid(gid)
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    detach(&mut cmd);
    cmd
}

/// systemctl --user on behalf of a logged-in user, root only. The call runs with
/// that user's rights, waits at most 15 seconds and may fail.
pub fn ctl_as(uid: u32, gid: u32, args: &[&str]) -> bool {
    let child = as_user("/usr/bin/systemctl", uid, gid)
        .args(["--user", "--no-pager", "--no-ask-password"])
        .args(args)
        .spawn();
    let Ok(mut child) = child else {
        return false;
    };
    for _ in 0..150 {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => sleep(Duration::from_millis(100)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}
