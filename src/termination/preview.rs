//! The preview command: show what would happen now, without sending a signal.

use super::census::census;
use super::process::leaf;
use super::scope::Scope;
use super::verdict::{blocked_text, decide, nothing_text, Verdict};
use crate::metrics::{ram, Kernel};
use crate::{read, size, Result};

pub fn preview(k: &Kernel, scope: &Scope, kill_at: u8) -> Result<()> {
    let (total, available) = ram(&read(&k.proc.join("meminfo"))?)?;
    println!(
        "Preview only | {:.2}% RAM in use | kill line {kill_at}%",
        100.0 * (total - available) as f64 / total as f64
    );
    let mut groups = census(&k.proc, scope, total)?;
    let mut order: Vec<_> = groups
        .iter()
        .map(|(name, group)| (group.all(), group.own, name.clone()))
        .collect();
    order.sort_by(|a, b| b.cmp(a));
    println!("  {:>10} {:>10}  largest groups", "total", "endable");
    for (all, own, name) in order.iter().take(5) {
        println!("  {:>10} {:>10}  {}", size(*all), size(*own), leaf(name));
    }
    match decide(&groups, None, total, false) {
        // Without a history the preview knows no culprit.
        Verdict::Culprit(_) => {}
        Verdict::Largest(name) => {
            if let Some(p) = groups.remove(&name).and_then(|group| group.best) {
                println!("Would end now: {}", p.summary());
            }
        }
        Verdict::Blocked(name, bytes) => println!(
            "Would end nothing. {}",
            blocked_text(&groups, &name, bytes, scope)
        ),
        Verdict::Nothing => println!("{}", nothing_text(scope)),
    }
    println!("The running service first looks at which group has grown a lot lately.");
    println!("If it is filling RAM very fast, all of its processes that are growing are ended,");
    println!("and that up to one second before the kill line, or as soon as the machine stalls.");
    Ok(())
}
