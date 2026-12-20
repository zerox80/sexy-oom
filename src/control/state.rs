//! Change journal of the user service: what it has set on the limit.

use super::mode::{systemd, Mode};
use crate::metrics::Kernel;
use crate::{control, err, policy, read, termination, Result};
use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::{fs, io, process};

/// The service process from the runtime data is still running. The name protects
/// against a process ID that has been reused in the meantime.
pub fn alive(s: &State) -> bool {
    read(Path::new(&format!("/proc/{}/comm", s.pid))).is_ok_and(|name| name == "ramwache")
}

/// Running and has set its soft limit.
pub fn active(s: &State) -> bool {
    alive(s)
        && control::group(&Kernel::default(), s.mode)
            .and_then(|g| read(&g.join("memory.high")))
            .is_ok_and(|v| v == s.high.to_string())
}

pub fn current_state() -> Result<Option<State>> {
    let manager = systemd();
    let state = State::load(&control::state_path(manager)?)?;
    if state.as_ref().is_some_and(|s| s.mode.systemd() != manager) {
        return err("Runtime data does not match the service");
    }
    Ok(state)
}

#[derive(Clone, Debug)]
pub struct State {
    pub mode: Mode,
    pub reserve: u8,
    pub pid: u32,
    pub high: u64,
    pub previous: String,
    pub kill_at: u8,
}

impl State {
    pub fn load(path: &Path) -> Result<Option<Self>> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let fields: Vec<_> = text.split_whitespace().collect();
        // Ramwache 2.1 wrote five fields, back then the limit was fixed at 90%.
        let (mode, reserve, pid, high, previous, kill_at) = match fields.as_slice() {
            [mode, reserve, pid, high, previous] => (mode, reserve, pid, high, previous, None),
            [mode, reserve, pid, high, previous, kill_at] => {
                (mode, reserve, pid, high, previous, Some(kill_at))
            }
            _ => return err("Invalid runtime data"),
        };
        let state = Self {
            mode: Mode::parse(mode)?,
            reserve: policy::reserve(reserve)?,
            pid: pid.parse()?,
            high: high.parse()?,
            previous: (*previous).to_string(),
            kill_at: match kill_at {
                Some(text) => termination::kill_at(text)?,
                None => termination::DEFAULT_KILL_AT,
            },
        };
        if state.high == 0
            || state.pid == 0
            || (*previous != "max" && previous.parse::<u64>().is_err())
        {
            return err("Invalid runtime data");
        }
        Ok(Some(state))
    }
    pub(super) fn save(&self, path: &Path) -> Result<()> {
        let tmp = path.with_extension(format!("tmp.{}", process::id()));
        let mut f = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o644)
            .open(&tmp)?;
        let result = (|| -> Result<()> {
            writeln!(
                f,
                "{} {} {} {} {} {}",
                self.mode.name(),
                self.reserve,
                self.pid,
                self.high,
                self.previous,
                self.kill_at
            )?;
            if self.mode == Mode::OpenRc {
                f.set_permissions(fs::Permissions::from_mode(0o644))?;
            }
            fs::rename(&tmp, path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
}
