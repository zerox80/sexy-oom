//! Decisions without system calls. Available swap never enlarges the RAM budget.

mod buffer;
mod pace;
mod plan;
mod regulator;
#[cfg(test)]
mod tests;

pub use buffer::{least_reserve, percent, reserve, DEFAULT_RESERVE};
pub use pace::{fill_rate, pause_ms, step_limit, LEAD, WATCH};
pub use plan::{plan, Plan};
pub use regulator::Regulator;
