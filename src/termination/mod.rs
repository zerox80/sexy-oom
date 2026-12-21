//! From the kill line on, end the culprit: as a user service among the user's own
//! apps, as a system service among all processes of the machine. Usually that is one
//! process. If a group is filling RAM very fast, it is all of its processes that are
//! growing right now, and that already just before the line or as soon as the
//! machine stalls on the way there. If the machine hangs for seconds, the line does
//! not have to be reached at all.
//! When in doubt, signal nothing. Never fall back to a bare PID.

mod budget;
mod census;
mod choice;
mod confined;
mod limits;
mod preview;
mod process;
mod protect;
mod scope;
mod services;
mod shared;
mod snapshot;
mod stall;
mod strike;
mod syscall;
#[cfg(test)]
mod tests;
mod trend;
mod verdict;
mod watch;

pub use limits::{critical, high, kill_at, DEFAULT_KILL_AT};
pub use preview::preview;
pub use scope::Scope;
pub use services::{count_running, stop_user_services};
pub use syscall::{check_support, pin_memory};
pub use watch::Watch;
