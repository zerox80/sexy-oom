//! sexy-oom throttles applications and ends a suitable process at the kill line.
#![deny(unsafe_code)]
mod base;
mod cli;
mod control;
mod metrics;
mod policy;
mod setup;
mod termination;
#[cfg(test)]
mod testing;
mod zram;

use base::{err, read, size, Result, GIB, MIB};
use std::process;
use std::sync::atomic::Ordering;

fn main() {
    // `sexy-oom status | head -3` closes the output early. That is not a crash.
    // The service keeps the usual behavior, so systemd restarts it in that case.
    // The text is the panic message of `print!` in the standard library, not a stable
    // interface. Should a new Rust word it differently, a closed pipe shows a panic
    // with exit code 101 again. Nothing else changes.
    if !matches!(std::env::args_os().nth(1), Some(a) if a == "_serve") {
        let usual = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if info.to_string().contains("failed printing to std") {
                process::exit(0)
            }
            usual(info);
        }));
    }
    if let Err(e) = cli::dispatch() {
        eprintln!("sexy-oom: {e}");
        // If a service fails already during setup, systemd should not restart it forever.
        // The units interpret exit code 2 that way.
        let service = std::env::args_os().nth(1).is_some_and(|a| a == "_serve");
        let setup = service && !control::STARTED.load(Ordering::Relaxed);
        process::exit(if setup { 2 } else { 1 })
    }
}
