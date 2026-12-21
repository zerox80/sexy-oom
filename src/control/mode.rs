//! Operating modes and who is running the program.

use crate::metrics::Kernel;
use crate::{err, read, Result};
use std::fs;
use std::os::unix::fs::MetadataExt;

/// systemd is the service manager of this machine.
pub fn systemd() -> bool {
    Kernel::default().systemd()
}

/// A sexy-oom process with this ID runs as `owner`. The name protects against a
/// process ID that has been reused in the meantime, the owner against a process of
/// another user that merely has the same name.
pub fn running(k: &Kernel, pid: u32, owner: u32) -> bool {
    let process = k.proc.join(pid.to_string());
    fs::metadata(&process).is_ok_and(|m| m.uid() == owner)
        && read(&process.join("comm")).is_ok_and(|name| name == "sexy-oom")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Apps,
    Private,
    OpenRc,
}

impl Mode {
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "app.slice" => Ok(Self::Apps),
            "sexyoom.slice" => Ok(Self::Private),
            "sexy-oom.apps" => Ok(Self::OpenRc),
            _ => err("Invalid group"),
        }
    }
    pub const fn name(self) -> &'static str {
        match self {
            Self::Apps => "app.slice",
            Self::Private => "sexyoom.slice",
            Self::OpenRc => "sexy-oom.apps",
        }
    }
    pub fn systemd(self) -> bool {
        self != Self::OpenRc
    }
}

pub fn uid() -> Result<u32> {
    Ok(fs::metadata("/proc/self")?.uid())
}

pub fn user_only() -> Result<()> {
    if uid()? == 0 {
        return err("Start as a normal user without sudo");
    }
    Ok(())
}
