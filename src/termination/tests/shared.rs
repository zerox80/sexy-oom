//! Memory that several processes of a group share.

use super::{Temp, KB, WORK};
use crate::termination::census::{census, totals, Candidate, Census};
use crate::termination::choice::{choose, Demand};
use crate::termination::process::info;
use crate::termination::scope::Scope;
use crate::termination::strike::describe;
use crate::termination::verdict::{decide, grown, Verdict};
use crate::{GIB, MIB};

const DB: &str = "/system.slice/database.service";

/// A process with this much of its own and this much of a shared block, in kB.
fn status(anon: u64, shared: u64) -> String {
    format!("RssAnon: {anon} kB\nRssShmem: {shared} kB\nVmSwap: 0 kB")
}

fn system(t: &Temp) -> Census {
    census(&t.kernel(), &Scope::system(false), 16 * GIB).unwrap()
}

/// A database: one process has filled a block of about 1 GiB, and `mapped` of the
/// eleven next to it map all of it too.
fn database(t: &Temp, mapped: u32) {
    for i in 0..12 {
        let shared = if i <= mapped { 1_000_000 } else { 0 };
        t.process(41000 + i, "postgres", &status(8000, shared), DB, 26, 0);
    }
}

#[test]
fn the_shared_part_of_a_process_is_read() {
    let text = "Name: a\nState: S\nUid: 5 5 5 5\nRssAnon: 100 kB\nRssShmem: 50 kB\nVmSwap: 10 kB";
    let seen = info(text).unwrap();
    assert_eq!((seen.mem, seen.shared), (160 * KB, 50 * KB));
    // An old kernel shows neither part. Then nothing is known to be shared.
    let old = info("Name: a\nState: S\nUid: 5 5 5 5\nVmRSS: 900 kB").unwrap();
    assert_eq!((old.mem, old.shared), (900 * KB, 0));
}

#[test]
fn a_shared_block_counts_once_for_the_group() {
    let t = Temp::new();
    // Four processes map the same 64 MiB. Process by process that is 256 MiB.
    for pid in 40001..=40004 {
        t.process(pid, "worker", &status(3500, 65536), DB, 26, 0);
    }
    // Without a count of the kernel the shared part counts once.
    assert_eq!(system(&t)[DB].all(), (4 * 3500 + 65536) * KB);
    // With one the kernel decides. After the fork they share some of the rest too.
    t.charge(DB, 4500, 65536, 0);
    let groups = system(&t);
    assert_eq!(groups[DB].all(), (4500 + 65536) * KB);
    assert_eq!(groups[DB].other, 0);
    // What is swapped out belongs to it.
    t.charge(DB, 2500, 60000, 7536);
    assert_eq!(system(&t)[DB].all(), 70036 * KB);
}

#[test]
fn the_count_of_the_kernel_only_decides_within_what_the_processes_show() {
    let t = Temp::new();
    for pid in 40101..=40104 {
        t.process(pid, "worker", &status(3500, 65536), DB, 26, 0);
    }
    // Charged to another group, for example because the processes were moved here
    // later: the group still holds at least its largest process.
    t.charge(DB, 100, 0, 0);
    assert_eq!(system(&t)[DB].all(), 69036 * KB);
    // Files in a tmpfs or groups below it are charged here as well. That says
    // nothing about these processes, so every one of them counts in full.
    t.charge(DB, 4500, 9_000_000, 0);
    assert_eq!(system(&t)[DB].all(), 4 * 69036 * KB);
    // The numbers of the root group are those of the whole machine.
    for pid in 40111..=40114 {
        t.process(pid, "worker", &status(3500, 65536), "/", 26, 0);
    }
    t.charge("/", 1000, 1000, 0);
    assert_eq!(system(&t)["/"].all(), (4 * 3500 + 65536) * KB);
}

#[test]
fn a_group_that_can_hardly_be_off_is_left_as_it_is() {
    let t = Temp::new();
    // Two small processes: at most 20 MiB could be counted twice here.
    t.process(40201, "worker", &status(500, 20000), DB, 26, 0);
    t.process(40202, "worker", &status(500, 20000), DB, 26, 0);
    t.charge(DB, 600, 20000, 0);
    assert_eq!(system(&t)[DB].all(), 41000 * KB);
    // One process alone is never counted twice.
    t.process(40301, "editor", &status(900_000, 300_000), WORK, 1000, 0);
    t.charge(WORK, 1000, 1000, 0);
    assert_eq!(system(&t)[WORK].all(), 1_200_000 * KB);
}

#[test]
fn both_sums_of_a_group_shrink_alike() {
    let t = Temp::new();
    // Three processes sexy-oom may end and one it may not, all on the same block.
    for pid in 40401..=40403 {
        t.process(pid, "worker", &status(10000, 90000), WORK, 1000, 0);
    }
    t.process(40404, "worker", &status(10000, 90000), WORK, 1000, -500);
    t.charge(WORK, 40000, 90000, 0);
    let groups = t.census();
    let work = &groups[WORK];
    assert_eq!(work.all(), 130_000 * KB);
    assert_eq!((work.own, work.other), (97500 * KB, 32500 * KB));
    assert_eq!(work.part(100_000 * KB), 32500 * KB);
}

#[test]
fn the_database_does_not_look_larger_than_the_largest_app() {
    let t = Temp::new();
    database(&t, 11);
    t.charge(DB, 40000, 1_000_000, 0);
    t.item(42000, "editor", 2_000_000, WORK, 1000, 0);
    let groups = system(&t);
    // Process by process the database would come to 11.5 GiB.
    assert_eq!(groups[DB].all(), 1_040_000 * KB);
    assert_eq!(
        decide(&groups, None, 16 * GIB, false),
        Verdict::Largest(WORK.into())
    );
}

#[test]
fn a_database_of_the_system_does_not_stand_in_the_way_of_a_user() {
    let t = Temp::new();
    database(&t, 11);
    t.item(42200, "editor", 2_000_000, WORK, 1000, 0);
    // The service of a user cannot end the database. Process by process it would
    // look larger than everything the user runs, and then nobody would be hit.
    assert_eq!(
        decide(&t.census(), None, 16 * GIB, false),
        Verdict::Largest(WORK.into())
    );
}

#[test]
fn mapping_a_block_that_is_already_there_is_no_growth() {
    for counted_by_the_kernel in [true, false] {
        let t = Temp::new();
        // Only the process that filled the block maps it so far.
        database(&t, 0);
        if counted_by_the_kernel {
            t.charge(DB, 40000, 1_000_000, 0);
        }
        t.item(42100, "python3", 500_000, WORK, 1000, 0);
        let base = totals(&system(&t));
        // Now the other eleven map it too, and next to them a hog has grown by 600 MiB.
        database_maps_it(&t);
        t.status(42100, "python3", "VmRSS: 1100000 kB", 1000);
        let groups = system(&t);
        assert_eq!(groups[DB].all(), base[DB]);
        assert_eq!(
            grown(&groups, &base, 64 * MIB),
            Some(Verdict::Culprit(WORK.into()))
        );
    }
}

fn database_maps_it(t: &Temp) {
    for i in 1..12 {
        t.status(41000 + i, "postgres", &status(8000, 1_000_000), 26);
    }
}

#[test]
fn a_process_covers_only_its_part_of_shared_memory() {
    let t = Temp::new();
    database(&t, 11);
    t.charge(DB, 40000, 1_000_000, 0);
    let groups = system(&t);
    let group = &groups[DB];
    // 512 MiB are needed. Each process shows 984 MiB, but with it only a twelfth of
    // what the group holds becomes free, 85 MiB. So it takes seven of them.
    let demand = Demand {
        need: 512 * MIB,
        least: 1,
        before: None,
        earlier: None,
    };
    let chosen = choose(group, &demand);
    assert_eq!(chosen.len(), 7);
    // The message names what they hold together, not twelve times the block.
    let all = Demand {
        need: 2 * GIB,
        ..demand
    };
    let victims: Vec<Candidate> = choose(group, &all)
        .into_iter()
        .filter_map(|entry| {
            Candidate::reopen(&t.0, entry, (DB, group), &Scope::system(false), 16 * GIB)
        })
        .collect();
    assert_eq!(
        describe(&victims),
        "12 processes (postgres, 1015.6 MiB total in database.service)"
    );
}
