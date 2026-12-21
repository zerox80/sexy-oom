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

use crate::{zram, Result};

/// Sets up zram swap for an installation with `--zram` and says what happened.
fn swap() -> Result<()> {
    let outcome = zram::set_up()
        .map_err(|e| format!("zram could not be set up: {e}. Nothing was installed."))?;
    println!("{outcome}");
    Ok(())
}

/// After removing, or after an installation that was rolled back.
fn swap_stays() {
    if let Some(note) = zram::stays() {
        println!("{note}");
    }
}
