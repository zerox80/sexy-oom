//! Waiting for memory because of a limit that a group has of its own.

use super::{Temp, WORK};
use crate::termination::confined::confined;
use crate::MIB;
use std::fs;

/// A group in which everything stood still for this share of the last ten seconds.
fn group(t: &Temp, path: &str, used: u64, high: &str, max: &str, still: &str) {
    let dir = t.kernel().root().join(path.trim_start_matches('/'));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("memory.current"), (used * MIB).to_string()).unwrap();
    fs::write(dir.join("memory.high"), high).unwrap();
    fs::write(dir.join("memory.max"), max).unwrap();
    fs::write(dir.join("memory.pressure"), pressure(still)).unwrap();
}

fn pressure(still: &str) -> String {
    format!("some avg10=90.00 total=9\nfull avg10={still} total=9\n")
}

fn machine(still: &str) -> Temp {
    let t = Temp::new();
    fs::create_dir(t.0.join("pressure")).unwrap();
    fs::write(t.0.join("pressure/memory"), pressure(still)).unwrap();
    t.item(38001, "work", 480_000, WORK, 1000, 0);
    t
}

const LIMIT: &str = "524288000"; // 500 MiB

#[test]
fn group_at_its_own_limit_explains_the_waiting() {
    let t = machine("30.00");
    let check = || confined(&t.kernel(), &t.census());
    // Without anything known about the group nothing is explained.
    assert!(!check());
    group(&t, WORK, 495, LIMIT, "max", "35.00");
    assert!(check());
    group(&t, WORK, 495, "max", LIMIT, "15.00");
    assert!(check());
    // The group hardly waits itself, or it is not at its limit, or it has none.
    group(&t, WORK, 495, LIMIT, "max", "14.00");
    assert!(!check());
    group(&t, WORK, 300, LIMIT, "max", "35.00");
    assert!(!check());
    group(&t, WORK, 495, "max", "max", "35.00");
    assert!(!check());
}

#[test]
fn limit_further_up_counts_but_not_the_one_of_sexy_oom() {
    let t = machine("30.00");
    group(&t, WORK, 495, "max", "max", "35.00");
    // The soft limit on app.slice follows the RAM of the machine.
    group(&t, "/test/app.slice", 495, LIMIT, "max", "35.00");
    assert!(!confined(&t.kernel(), &t.census()));
    // This one does not.
    group(&t, "/test", 495, LIMIT, "max", "35.00");
    assert!(confined(&t.kernel(), &t.census()));
}
