//! Runtime data of the system service under /run/ramwache.

use crate::metrics::Kernel;
use crate::{read, termination, Result};
use std::fs;
use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// Runtime data of the system service under /run/ramwache. Anyone can read it,
/// only root can write it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guard {
    pub pid: u32,
    pub kill_at: u8,
}

impl Guard {
    pub(super) fn dir(k: &Kernel) -> PathBuf {
        k.run.join("ramwache")
    }
    /// The running system service, if there is one.
    pub fn alive(k: &Kernel) -> Option<Self> {
        let path = Self::dir(k).join("system.state");
        let text = fs::read_to_string(&path).ok()?;
        let mut fields = text.split_whitespace();
        if fields.next()? != "system" {
            return None;
        }
        let pid = fields.next()?.parse::<u32>().ok().filter(|pid| *pid > 0)?;
        let kill_at = termination::kill_at(fields.next()?).ok()?;
        if fields.next().is_some() {
            return None;
        }
        // The name protects against a reused process ID. The process must also belong
        // to the same user as the file, which only root can create.
        let process = k.proc.join(pid.to_string());
        let owner = fs::metadata(&path).ok()?.uid();
        (fs::metadata(&process).ok()?.uid() == owner
            && read(&process.join("comm")).is_ok_and(|name| name == "ramwache"))
        .then_some(Self { pid, kill_at })
    }
    fn write(k: &Kernel, file: &str, text: &str) -> Result<()> {
        let dir = Self::dir(k);
        fs::create_dir_all(&dir)?;
        let tmp = dir.join(format!("{file}.tmp"));
        let _ = fs::remove_file(&tmp);
        let mut f = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o644)
            .open(&tmp)?;
        // Readable for everyone, whatever the umask is.
        f.set_permissions(fs::Permissions::from_mode(0o644))?;
        f.write_all(text.as_bytes())?;
        fs::rename(&tmp, dir.join(file))?;
        Ok(())
    }
    pub fn save(self, k: &Kernel) -> Result<()> {
        Self::write(
            k,
            "system.state",
            &format!("system {} {}\n", self.pid, self.kill_at),
        )
    }
    /// Store a notice for the desktops of the logged-in users.
    pub fn publish(k: &Kernel, text: &str) -> Result<()> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        Self::write(k, "notice", &format!("{stamp} {text}\n"))
    }
}
