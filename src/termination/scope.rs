//! Which processes the service may touch at all.

use super::process::group_of;
use crate::control::Mode;
use crate::metrics::Kernel;
use crate::{control, Result};
use std::path::{Path, PathBuf};

pub struct Scope {
    pub(super) mode: Mode,
    pub(super) relative: PathBuf,
    pub(super) owner: u32,
    /// System service: every group and every user, root included.
    pub(super) everything: bool,
    /// Only for the preview without root. There the program path of other users'
    /// processes cannot be read. They still count as endable then.
    pub(super) guess: bool,
}

/// What counts as an app in a user session: everything in app.slice and background.slice,
/// that is started programs, terminal tabs, services of the user and groups a program
/// made there by itself, like the build steps of a container. Elsewhere only scopes and
/// app-*.service count, for example a terminal tab in session.slice. Never the session
/// itself: its login scope, its service manager and the desktop in session.slice.
// These are names of systemd units. The exact spelling matters there.
#[allow(clippy::case_sensitive_file_extension_comparisons)]
fn session_app<'a>(parts: impl Iterator<Item = &'a str>) -> bool {
    let mut app = false;
    for (depth, unit) in parts.enumerate() {
        if unit == "init.scope" || (unit.starts_with("session-") && unit.ends_with(".scope")) {
            return false;
        }
        app |= (depth == 0 && matches!(unit, "app.slice" | "background.slice"))
            || unit.ends_with(".scope")
            || (unit.starts_with("app-") && unit.ends_with(".service"));
    }
    app
}

impl Scope {
    /// Reach of the system service: all processes on the machine.
    pub fn system(guess: bool) -> Self {
        Self {
            mode: Mode::Apps,
            relative: "/".into(),
            owner: 0,
            everything: true,
            guess,
        }
    }
    pub fn new(k: &Kernel, mode: Mode, path: &Path) -> Result<Self> {
        let relative = path.strip_prefix(k.root())?;
        if relative.file_name() != Some(mode.name().as_ref()) {
            return crate::err("Unknown target group");
        }
        let owner = control::uid()?;
        if mode.systemd() {
            control::validate_group(&format!("/{}", relative.display()), mode, owner)?;
        } else if relative != Path::new(mode.name()) {
            return crate::err("Unexpected OpenRC group");
        }
        Ok(Self {
            mode,
            relative: Path::new("/").join(relative),
            owner,
            everything: false,
            guess: false,
        })
    }
    pub(super) fn contains(&self, cgroups: &str) -> bool {
        let Some(raw) = group_of(cgroups) else {
            return false;
        };
        let path = Path::new(raw);
        if raw.contains(" (deleted)")
            || !raw.starts_with('/')
            || path
                .components()
                .skip(1)
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            return false;
        }
        if self.everything {
            // System services, containers and login sessions count completely. Inside
            // a user session the same rule applies as for its own service.
            let mut parts = raw.split('/').filter(|part| !part.is_empty());
            let session = parts
                .by_ref()
                .any(|part| part.starts_with("user@") && part.ends_with(".service"));
            return !session || session_app(parts);
        }
        if self.mode == Mode::Apps {
            // The user's session is the level above app.slice. A terminal tab
            // can also sit in session.slice, for example from a shell extension.
            let Some(session) = self.relative.parent() else {
                return false;
            };
            let Ok(sub) = path.strip_prefix(session) else {
                return false;
            };
            return session_app(sub.iter().filter_map(|s| s.to_str()));
        }
        path.strip_prefix(&self.relative).is_ok()
    }
    pub(super) fn allows(&self, uid: u32) -> bool {
        self.everything
            || (uid != 0
                && uid != 65534
                && if self.mode.systemd() {
                    uid == self.owner
                } else {
                    uid >= 1000
                })
    }
}
