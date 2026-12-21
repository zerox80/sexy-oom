//! Options of the install commands.

use crate::control::Mode;
use crate::policy::{reserve, DEFAULT_RESERVE};
use crate::termination::DEFAULT_KILL_AT;
use crate::{err, policy, termination, Result};
use std::ffi::OsString;

/// What an install command was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub mode: Mode,
    pub reserve: u8,
    pub kill_at: u8,
    /// Set up zram swap at every start of the service, if none is active.
    pub zram: bool,
}

pub fn options(action: &str, args: &[OsString]) -> Result<Options> {
    let openrc = action == "install-openrc";
    let mut mode = if openrc { Mode::OpenRc } else { Mode::Apps };
    let mut pct = None;
    let mut kill_at = DEFAULT_KILL_AT;
    let mut zram = false;
    let mut a = args.iter();
    while let Some(opt) = a.next() {
        let mut value = || {
            a.next()
                .and_then(|x| x.to_str())
                .ok_or("Percentage missing")
        };
        match opt.to_str() {
            Some("--only-run") if action == "install" => mode = Mode::Private,
            Some("--reserve") => pct = Some(reserve(value()?)?),
            Some("--kill-at") => kill_at = termination::kill_at(value()?)?,
            // A swap device is a matter of the whole machine and needs root.
            Some("--zram") if action == "install" => {
                return err("--zram needs the whole machine: sudo sexy-oom install-system --zram")
            }
            Some("--zram") => zram = true,
            _ => return err("Unknown install option, see --help"),
        }
    }
    // The reserve must be above the kill line, otherwise the soft limit only takes effect
    // once processes are already being ended.
    let least = policy::least_reserve(kill_at);
    let reserve = match pct {
        Some(pct) if pct < least => {
            return err(format!(
                "With --kill-at {kill_at}, --reserve must be at least {least}"
            ))
        }
        Some(pct) => pct,
        None => DEFAULT_RESERVE.max(least),
    };
    Ok(Options {
        mode,
        reserve,
        kill_at,
        zram,
    })
}
