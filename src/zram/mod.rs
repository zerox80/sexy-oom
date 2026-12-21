//! zram swap for a machine that has none. With `--zram` at installation the service
//! manager calls this before every start of the service. A zram swap that is already
//! active is left alone, whoever set it up.

mod device;
mod header;
mod module;
mod swapon;
#[cfg(test)]
mod tests;
mod tuning;

use crate::metrics::Kernel;
use crate::{control, err, size, Result};
use std::fmt;
use std::io;
use std::path::Path;

/// The priority of the swap. A swap on disk usually has a negative one, so zram comes first.
pub const PRIORITY: u16 = 100;

/// The line in the service files that calls this module.
pub const COMMAND: &str = "_zram";

pub enum Outcome {
    /// There was a zram swap already. Nothing was touched.
    Present(String),
    Created(Created),
}

pub struct Created {
    pub device: String,
    pub size: u64,
    pub algorithm: String,
    /// The kernel values that were set, like "swappiness 180".
    pub tuned: Vec<String>,
    /// The kernel values that could not be set.
    pub refused: Vec<&'static str>,
    pub zswap_off: bool,
}

impl fmt::Display for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let made = match self {
            Self::Present(device) => {
                return write!(
                    f,
                    "zram swap is already active on {device}. Nothing was changed there."
                )
            }
            Self::Created(made) => made,
        };
        write!(
            f,
            "zram swap set up: {} with {}, {}, priority {PRIORITY}.",
            made.device,
            size(made.size),
            made.algorithm
        )?;
        if !made.tuned.is_empty() {
            write!(f, " Kernel values for it: {}.", made.tuned.join(", "))?;
        }
        if !made.refused.is_empty() {
            write!(f, " Not accepted: {}.", made.refused.join(", "))?;
        }
        if made.zswap_off {
            write!(
                f,
                " zswap switched off, it would compress the same pages a second time."
            )?;
        }
        Ok(())
    }
}

/// Makes sure a zram swap is active. `activate` turns the prepared device into swap.
pub fn ensure(
    kernel: &Kernel,
    dev: &Path,
    page: usize,
    activate: impl Fn(&Path) -> io::Result<()>,
) -> Result<Outcome> {
    let before = kernel.sample(None)?;
    let Some(swaps) = before.swaps else {
        return err("The swap status in /proc/swaps is not readable");
    };
    if let Some(found) = swaps.iter().find(|d| d.zram) {
        return Ok(Outcome::Present(found.name.clone()));
    }
    module::load(kernel)?;
    let number = device::free(kernel)?;
    let node = dev.join(format!("zram{number}"));
    let algorithm = device::prepare(kernel, number, before.total)?;
    let ready = header::write(&node, page, before.total)
        .and_then(|()| activate(&node).map_err(|e| format!("swapon: {e}").into()));
    if let Err(e) = ready {
        // No half prepared device is left behind.
        device::reset(kernel, number);
        return err(format!("{}: {e}", node.display()));
    }
    let (tuned, refused) = tuning::apply(kernel);
    // zswap in front of a swap on disk has its use. In front of zram alone it has none.
    let zswap_off = swaps.is_empty() && tuning::zswap_off(kernel);
    Ok(Outcome::Created(Created {
        device: node.display().to_string(),
        size: before.total,
        algorithm,
        tuned,
        refused,
        zswap_off,
    }))
}

/// The same on the real machine.
pub fn set_up() -> Result<Outcome> {
    ensure(
        &Kernel::default(),
        Path::new("/dev"),
        header::page_size(),
        swapon::swapon,
    )
}

/// The zram swap that sexy-oom set up since the machine started, if it is still in use.
/// Only root can look into the device, and only root sets one up or removes sexy-oom.
pub fn own(kernel: &Kernel, dev: &Path) -> Option<String> {
    let swaps = kernel.sample(None).ok()?.swaps?;
    swaps
        .into_iter()
        .filter(|d| d.zram)
        .find(|d| {
            Path::new(&d.name)
                .file_name()
                .is_some_and(|node| header::named(&dev.join(node)))
        })
        .map(|d| d.name)
}

/// What to tell someone who removes sexy-oom or whose installation was rolled back.
/// A swap in use cannot simply be taken away: its pages would have to fit back into RAM.
pub fn stays() -> Option<String> {
    let device = own(&Kernel::default(), Path::new("/dev"))?;
    Some(format!("The zram swap on {device} stays active until the next restart of the machine. After that sexy-oom no longer sets it up."))
}

/// `_zram`: the service manager calls this before the service starts.
pub fn boot() -> Result<()> {
    if control::uid()? != 0 {
        return err("Setting up zram needs administrator rights");
    }
    println!("{}", set_up()?);
    Ok(())
}
