//! Data from procfs and sysfs. All memory sizes are in bytes internally.

mod kernel;
mod memory;
mod psi;
mod swap;
#[cfg(test)]
mod tests;

pub use kernel::{Kernel, Sample};
pub use memory::ram;
pub use psi::Psi;
pub use swap::zram_ok;

/// The number of cores this process may use.
pub fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZero::get)
}
