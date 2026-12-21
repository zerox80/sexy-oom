//! Installation under systemd or `OpenRC`. No dependency on a package manager.

mod checks;
mod files;
mod openrc;
mod predecessor;
mod system;
#[cfg(test)]
mod tests;
mod units;
mod user;

pub use system::{install_system, uninstall_system};
pub use user::{install, uninstall};
