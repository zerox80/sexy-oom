//! Runtime: the services and everything they touch on the running system.

mod detach;
mod group;
mod guard;
mod mode;
mod notify;
mod reclaim;
mod relay;
mod state;
mod system_service;
mod systemctl;
mod target;
#[cfg(test)]
mod tests;
mod user_service;

pub use group::{group, state_path, validate_group};
pub use guard::Guard;
pub use mode::{systemd, uid, user_only, Mode};
pub use state::{active, alive, current_state, State};
pub use system_service::serve_system;
pub use systemctl::{check_version, ctl, ctl_as, sessions, sys};
pub use target::reset;
pub use user_service::serve;

use std::sync::atomic::AtomicBool;

/// The service has reported its start. If it fails before that, the cause is the
/// setup. A restart would not change that.
pub static STARTED: AtomicBool = AtomicBool::new(false);
