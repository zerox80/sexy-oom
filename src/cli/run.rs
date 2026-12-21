//! The run command: start a program in the monitored group.

use crate::control::{alive, current_state, Mode};
use crate::metrics::Kernel;
use crate::{control, err, read, Result};
use std::ffi::OsString;
use std::io::Write;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::{fs, process};

pub fn run(mut args: &[OsString]) -> Result<()> {
    control::user_only()?;
    let helper = match args.first().and_then(|x| x.to_str()) {
        Some("--sudo") => Some("/usr/bin/sudo"),
        Some("--doas") => Some("/usr/bin/doas"),
        _ => None,
    };
    if helper.is_some() {
        args = args.get(1..).unwrap_or_default();
    }
    if args.first().is_some_and(|s| s == "--") {
        args = args.get(1..).unwrap_or_default();
    }
    let Some((program, rest)) = args.split_first() else {
        return err("Specify a program, e.g. sexy-oom run -- cat /proc/self/cgroup");
    };
    let kernel = Kernel::default();
    let s = current_state()?
        .filter(|s| alive(&kernel, s))
        .ok_or("sexy-oom is not active")?;
    if s.mode.systemd() {
        if helper.is_some() {
            return err("On systemd, use run without --sudo or --doas");
        }
        let mut cmd = Command::new("/usr/bin/systemd-run");
        let help = Command::new("/usr/bin/systemd-run")
            .arg("--help")
            .output()?;
        cmd.args(["--user", "--scope", "--quiet"])
            .arg(format!("--slice={}", s.mode.name()));
        if String::from_utf8_lossy(&help.stdout).contains("--expand-environment=") {
            cmd.arg("--expand-environment=no");
        } else if args
            .iter()
            .any(|arg| arg.as_encoded_bytes().contains(&b'$'))
        {
            return err("Arguments with $ need systemd-run 254 or newer");
        }
        return Err(cmd.arg("--").args(args).exec().into());
    }
    // Only hand the caller's PID to the fixed group. Neither the target program nor its
    // arguments are passed on to sudo or doas.
    let group = Mode::OpenRc.name();
    let procs = kernel.root().join(group).join("cgroup.procs");
    let pid = format!("{}\n", process::id());
    if let Some(tool) = helper {
        let mut child = Command::new(tool)
            .arg("/usr/bin/tee")
            .arg(&procs)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()?;
        let write = child
            .stdin
            .take()
            .ok_or("No input for tee")?
            .write_all(pid.as_bytes());
        let status = child.wait()?;
        write?;
        if !status.success() {
            return err("Switching to the OpenRC group failed");
        }
    } else if fs::write(&procs, pid).is_err() {
        return err("No write permission for the group. On OpenRC, use run --sudo -- PROGRAM or run --doas -- PROGRAM");
    }
    let expected = format!("0::/{group}");
    if !read(&kernel.proc.join("self/cgroup"))?
        .lines()
        .any(|l| l == expected)
    {
        return err("Group switch not confirmed");
    }
    Err(Command::new(program).args(rest).exec().into())
}
