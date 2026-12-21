//! The action itself: SIGTERM to the chosen processes, SIGKILL if needed.

use super::census::Candidate;
use super::limits::{critical, high, GRACE};
use super::process::leaf;
use super::scope::Scope;
use super::syscall::{release, signal, Signal};
use crate::{size, Result};
use std::io;
use std::thread::sleep;
use std::time::{Duration, Instant};

fn listed(items: Vec<&str>) -> String {
    let mut unique: Vec<&str> = Vec::new();
    for item in items {
        if !unique.contains(&item) {
            unique.push(item);
        }
    }
    let more = unique.len() > 3;
    unique.truncate(3);
    let mut text = unique.join(", ");
    if more {
        text.push_str(" and others");
    }
    text
}

/// One process with PID and size, several as a count with names, sum and group.
/// In the sum memory that the processes share counts once.
pub(super) fn describe(victims: &[Candidate]) -> String {
    if let [one] = victims {
        return one.summary();
    }
    let sum = victims
        .iter()
        .fold(0u64, |sum, p| sum.saturating_add(p.part));
    format!(
        "{} processes ({}, {} total in {})",
        victims.len(),
        listed(victims.iter().map(|p| p.details.name.as_str()).collect()),
        size(sum),
        listed(victims.iter().map(|p| leaf(&p.group)).collect())
    )
}

/// SIGTERM to all. Returns the ones the signal reached. If some vanish between the
/// census and the signal, that is not an error.
pub(super) fn term(victims: Vec<Candidate>) -> io::Result<Vec<Candidate>> {
    let mut reached = Vec::new();
    let mut failure = None;
    for p in victims {
        match signal(&p.dir, Signal::Term) {
            Ok(()) => reached.push(p),
            Err(e) => failure = Some(e),
        }
    }
    match failure {
        Some(e) if reached.is_empty() => Err(e),
        _ => Ok(reached),
    }
}

/// After the SIGTERM look 40 times per second. Whoever is still running after the
/// grace period while the line is still reached, or while the machine still hangs,
/// gets SIGKILL. At critical RAM at once.
pub(super) fn follow(
    mut victims: Vec<Candidate>,
    scope: &Scope,
    min: u64,
    kill_at: u8,
    level: impl Fn() -> Result<(u64, u64)>,
    hanging: impl Fn() -> bool,
) {
    let start = Instant::now();
    loop {
        sleep(Duration::from_millis(25));
        victims.retain(|p| p.eligible(scope, min));
        if victims.is_empty() {
            return;
        }
        // A failed measurement is no reason for a hard signal.
        let measured = level().ok();
        let waited = start.elapsed() >= GRACE;
        // If RAM keeps falling, do not wait for the full grace period.
        let urgent = measured.is_some_and(|(t, a)| critical(t, a, kill_at));
        let still = measured.is_some_and(|(t, a)| high(t, a, kill_at));
        if urgent || (waited && (still || hanging())) {
            victims.retain(|p| signal(&p.dir, Signal::Kill).is_ok());
            for p in &victims {
                release(p.pid, &p.dir);
            }
            if !victims.is_empty() {
                let why = if urgent {
                    "RAM critical"
                } else {
                    "Grace period over"
                };
                eprintln!("{why} | SIGKILL to {}", describe(&victims));
            }
            return;
        }
        if waited {
            return;
        }
    }
}
