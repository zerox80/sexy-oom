//! Operating modes and who is running the program.

use crate::{err, Result};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

pub fn systemd() -> bool {
    Path::new("/run/systemd/system").is_dir()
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
            "ramwache.slice" => Ok(Self::Private),
            "ramwache.apps" => Ok(Self::OpenRc),
            _ => err("Invalid group"),
        }
    }
    pub const fn name(self) -> &'static str {
        match self {
            Self::Apps => "app.slice",
            Self::Private => "ramwache.slice",
            Self::OpenRc => "ramwache.apps",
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
