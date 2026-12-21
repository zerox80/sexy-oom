//! Until 3.2.0 this program was called Ramwache. Two guards must not run next to each
//! other, so nothing is installed while the old one is still set up.

use crate::{err, Result};
use std::env;
use std::path::{Path, PathBuf};

const SYSTEM: &str = "sudo /usr/local/bin/ramwache uninstall-system";
const OPENRC: &str = "sudo /usr/local/bin/ramwache uninstall-openrc";
const USER: &str = "~/.local/bin/ramwache uninstall";

/// The first file an installation of Ramwache left behind, with the command that removes it.
pub(super) fn trace(
    root: &Path,
    home: Option<&Path>,
    config: Option<&Path>,
) -> Option<(PathBuf, &'static str)> {
    let mut places = vec![
        (root.join("etc/systemd/system/ramwache.service"), SYSTEM),
        (root.join("etc/systemd/user/ramwache.service"), SYSTEM),
        (root.join("etc/init.d/ramwache"), OPENRC),
    ];
    if let Some(config) = config {
        places.push((config.join("systemd/user/ramwache.service"), USER));
    }
    if let Some(home) = home {
        places.push((home.join(".local/bin/ramwache"), USER));
    }
    places
        .into_iter()
        .find(|(path, _)| path.symlink_metadata().is_ok())
}

/// Refuse an installation next to Ramwache and say how to remove it.
pub(super) fn refuse() -> Result<()> {
    let home = env::var_os("HOME").map(PathBuf::from);
    let config = env::var_os("XDG_CONFIG_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|dir| dir.join(".config")));
    match trace(Path::new("/"), home.as_deref(), config.as_deref()) {
        Some((path, remove)) => err(format!(
            "{} belongs to Ramwache, the old name of this program. Remove it first: {remove}",
            path.display()
        )),
        None => Ok(()),
    }
}
