//! Set, check and take back the soft limit `MemoryHigh`.

use super::group::{group, state_path};
use super::mode::{uid, user_only, Mode};
use super::state::State;
use super::systemctl::ctl;
use crate::metrics::Kernel;
use crate::{err, read, termination, Result};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;
use std::{fs, process};

pub struct Target {
    pub mode: Mode,
    pub path: PathBuf,
    pub state: PathBuf,
    pub kill_at: u8,
}

impl Target {
    pub fn new(k: &Kernel, mode: Mode) -> Result<Self> {
        if mode.systemd() {
            user_only()?;
        } else if uid()? != 0 || Path::new("/run/systemd/system").is_dir() {
            return err("Use OpenRC control only as an OpenRC service");
        }
        Ok(Self {
            mode,
            path: group(k, mode)?,
            state: state_path(mode.systemd())?,
            kill_at: termination::DEFAULT_KILL_AT,
        })
    }
    pub(super) fn high(&self) -> Result<String> {
        read(&self.path.join("memory.high"))
    }
    fn set(&self, value: &str) -> Result<()> {
        if self.mode.systemd() {
            let v = if value == "max" { "infinity" } else { value };
            ctl(&[
                "--runtime",
                "set-property",
                self.mode.name(),
                &format!("MemoryHigh={v}"),
            ])?;
        } else {
            // Write directly only to the own OpenRC group.
            let mut f = OpenOptions::new()
                .write(true)
                .truncate(true)
                .open(self.path.join("memory.high"))?;
            f.write_all(value.as_bytes())?;
        }
        for _ in 0..15 {
            if self.high()? == value {
                return Ok(());
            }
            sleep(Duration::from_millis(40));
        }
        err("The kernel did not accept the soft limit")
    }
    pub fn adjust(&self, old: Option<u64>, new: Option<u64>, reserve: u8) -> Result<()> {
        let expected = old.map_or_else(|| "max".to_owned(), |v| v.to_string());
        if self.high()? != expected {
            return err("Existing or foreign-changed MemoryHigh is kept");
        }
        if let Some(high) = new {
            // Log first. Even after an abort between the two writes, the stop command
            // can take the limit back.
            let mut s = State {
                mode: self.mode,
                reserve,
                pid: process::id(),
                high,
                previous: expected,
                kill_at: self.kill_at,
            };
            s.save(&self.state)?;
            self.set(&high.to_string())?;
            if old.is_some() {
                s.previous = high.to_string();
                s.save(&self.state)?;
            }
        }
        Ok(())
    }
    pub fn restore(&self) -> Result<()> {
        let Some(s) = State::load(&self.state)? else {
            return Ok(());
        };
        if s.mode != self.mode {
            return err("Another sexy-oom instance is active");
        }
        let value = self.high()?;
        if value != "max" && (value == s.high.to_string() || value == s.previous) {
            self.set("max")?;
        } else if value != "max" {
            eprintln!("Foreign memory limit left unchanged");
        }
        fs::remove_file(&self.state)?;
        Ok(())
    }
}

pub fn reset(mode: Mode) -> Result<()> {
    let path = state_path(mode.systemd())?;
    if !path.exists() {
        return Ok(());
    }
    Target::new(&Kernel::default(), mode)?.restore()
}
