//! Target paths and safe creation of the files.

use super::units::SERVICE;
use crate::control::{uid, user_only, Mode};
use crate::{err, Result};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::{env, fs};

pub(super) struct Paths {
    pub(super) bin: PathBuf,
    pub(super) unit: PathBuf,
    pub(super) extra: Option<PathBuf>,
}

impl Paths {
    pub(super) fn new(mode: Mode) -> Result<Self> {
        if mode == Mode::OpenRc {
            if uid()? != 0 {
                return err("OpenRC installation needs administrator rights");
            }
            if Path::new("/run/systemd/system").is_dir() || !Path::new("/sbin/openrc-run").exists()
            {
                return err("No OpenRC system found");
            }
            return Ok(Self {
                bin: "/usr/local/bin/ramwache".into(),
                unit: "/etc/init.d/ramwache".into(),
                extra: None,
            });
        }
        user_only()?;
        let home = PathBuf::from(env::var_os("HOME").ok_or("HOME is missing")?);
        let config = env::var_os("XDG_CONFIG_HOME")
            .filter(|p| !p.is_empty())
            .map_or_else(|| home.join(".config"), PathBuf::from);
        if !home.is_absolute() || !config.is_absolute() {
            return err("Invalid user directory");
        }
        let units = config.join("systemd/user");
        Ok(Self {
            bin: home.join(".local/bin/ramwache"),
            unit: units.join(SERVICE),
            extra: (mode == Mode::Private).then(|| units.join("ramwache.slice")),
        })
    }
    pub(super) fn files(&self) -> Vec<&Path> {
        let mut v = vec![self.bin.as_path(), self.unit.as_path()];
        if let Some(extra) = &self.extra {
            v.push(extra);
        }
        v
    }
}

pub(super) fn create_file(
    path: &Path,
    mode: u32,
    content: impl FnOnce(&mut File) -> Result<()>,
) -> Result<()> {
    fs::create_dir_all(path.parent().ok_or("No target directory")?)?;
    let mut dst = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(path)?;
    if let Err(e) =
        content(&mut dst).and_then(|()| Ok(dst.set_permissions(fs::Permissions::from_mode(mode))?))
    {
        let _ = fs::remove_file(path);
        return Err(e);
    }
    Ok(())
}

pub(super) fn create_text(path: &Path, mode: u32, s: &str) -> Result<()> {
    create_file(path, mode, |f| Ok(f.write_all(s.as_bytes())?))
}
