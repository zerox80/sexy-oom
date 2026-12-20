//! Which processes count as candidates.

use super::{app, Temp, KB, WEB, WORK};
use crate::termination::process::info;
use crate::termination::verdict::{decide, Verdict};
use crate::GIB;
use std::fs;

#[test]
fn only_useful_processes_are_candidates() {
    let t = Temp::new();
    t.item(10101, "editor", 80000, WORK, 1000, 0);
    t.item(10102, "compiler", 200_000, WORK, 1000, 0);
    t.item(10103, "gnome-shell", 300_000, WORK, 1000, 0);
    t.item(10104, "audio", 500_000, WORK, 1000, -100);
    t.item(10105, "root", 500_000, WORK, 0, 0);
    t.item(10106, "another", 500_000, WORK, 1001, 0);
    t.item(10107, "daemon", 500_000, "/system.slice/b.scope", 1000, 0);
    t.item(1, "init-test", 500_000, WORK, 1000, 0);
    let mut groups = t.census();
    assert_eq!(groups.len(), 2);
    let outside = &groups["/system.slice/b.scope"];
    assert_eq!((outside.own, outside.other), (0, 500_000 * KB));
    assert!(outside.best.is_none());
    let work = groups.remove(WORK).unwrap();
    // Ramwache may only end the editor and the compiler. Everything else only counts.
    assert_eq!(work.own, 280_000 * KB);
    assert_eq!(work.other, 2_300_000 * KB);
    assert_eq!(work.lead.unwrap().0, 500_000 * KB);
    let p = work.best.unwrap();
    assert_eq!((p.details.name.as_str(), p.pid), ("compiler", 10102));
    assert!(p.eligible(&app(), 1));
    fs::write(t.0.join("10102/cgroup"), "0::/session.slice").unwrap();
    assert!(!p.eligible(&app(), 1));
}

#[test]
fn small_or_protected_is_skipped() {
    let t = Temp::new();
    for (i, name) in [
        "kwin_wayland",
        "Xorg",
        "systemd",
        "ramwache",
        "plasmashell",
        "pipewire",
        "Hyprland",
        "konsole",
    ]
    .iter()
    .enumerate()
    {
        t.item(
            15000 + u32::try_from(i).unwrap(),
            name,
            500_000,
            WORK,
            1000,
            0,
        );
    }
    t.item(19000, "small", 4096, WORK, 1000, 0);
    let groups = t.census();
    assert!(groups[WORK].best.is_none());
    assert_eq!(groups[WORK].own, 0);
    for urgent in [false, true] {
        assert_eq!(decide(&groups, None, 16 * GIB, urgent), Verdict::Nothing);
    }
}

#[test]
fn changed_uid_or_zombie_not_eligible() {
    let mixed = info("Name: foo\nState: S\nUid: 1000 0 1000 1000\nVmRSS: 512000 kB").unwrap();
    // Counts as usage, but has no unambiguous owner.
    assert_eq!((mixed.uid, mixed.mem), (None, 512_000 * KB));
    assert!(info("Name: foo\nState: Z\nUid: 1000 1000 1000 1000\nVmRSS: 512000 kB").is_none());
    assert!(info("Name: kworker\nState: S\nUid: 0 0 0 0").is_none());
}

#[test]
fn swapped_memory_counts_and_file_pages_do_not() {
    let i = info(
        "Name: a\nState: S\nUid: 5 5 5 5\nVmRSS: 900 kB\nRssAnon: 100 kB\nRssFile: 790 kB\nRssShmem: 10 kB\nVmSwap: 4000 kB",
    )
    .unwrap();
    assert_eq!(i.mem, 4110 * KB);
    let t = Temp::new();
    // The culprit sits almost entirely in zram and has hardly any RSS.
    let leak = "VmRSS: 60000 kB\nRssAnon: 50000 kB\nRssShmem: 0 kB\nVmSwap: 4000000 kB";
    // The other app has a lot of RSS, but almost only mapped files.
    let viewer = "VmRSS: 900000 kB\nRssAnon: 90000 kB\nRssShmem: 0 kB\nVmSwap: 0 kB";
    t.process(20001, "leak", leak, WORK, 1000, 0);
    t.process(20002, "viewer", viewer, WEB, 1000, 0);
    let groups = t.census();
    assert_eq!(groups[WORK].own, 4_050_000 * KB);
    assert_eq!(groups[WEB].own, 90000 * KB);
    assert_eq!(
        decide(&groups, None, 16 * GIB, false),
        Verdict::Largest(WORK.into())
    );
}
