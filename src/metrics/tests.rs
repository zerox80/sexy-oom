//! Tests for reading the measured values.

use super::kernel::Sample;
use super::memory::ram;
use super::psi::Psi;
use super::swap::{swaps, zram_ok, Swap, Zram};
use crate::control::Mode;
use crate::policy::plan;
use crate::testing::Temp;
use crate::{control, GIB, MIB};
use std::path::Path;

#[test]
fn available_instead_of_free() {
    let m =
        "MemTotal: 16777216 kB\nMemFree: 1 kB\nMemAvailable: 2097152 kB\nSwapFree: 33554432 kB\n";
    assert_eq!(ram(m).unwrap(), (16 * GIB, 2 * GIB));
}

#[test]
fn malformed_ram() {
    for s in [
        "",
        "MemTotal: 0 kB\nMemAvailable: 0 kB",
        "MemTotal: 2 kB\nMemAvailable: 3 kB",
        "MemTotal: 4 kB\nMemAvailable: 3 B",
        "MemTotal: 18446744073709551615 kB\nMemAvailable: 0 kB",
    ] {
        assert!(ram(s).is_err());
    }
}

#[test]
fn psi_parser() {
    assert_eq!(
        Psi::parse("some avg10=2.30 avg60=4.2 total=1\nfull avg10=0.25 total=1"),
        Some(Psi {
            some: 2.3,
            full: 0.25
        })
    );
    for s in [
        "some avg10=2.0",
        "full avg10=NaN\nsome avg10=0",
        "some avg10=0\nfull avg10=-1",
    ] {
        assert!(Psi::parse(s).is_none());
    }
}

#[test]
fn kernel_snapshot() {
    let t = Temp::new();
    t.put(
        "proc/meminfo",
        "MemTotal: 16777216 kB\nMemAvailable: 1048576 kB",
    );
    t.put("proc/swaps","Filename Type Size Used Priority\n/dev/zram0 partition 8388608 2097152 100\n/swapfile file 8388608 100 -2");
    t.put(
        "sys/block/zram0/mm_stat",
        "2147483648 734003200 838860800 0 0 0 0 0",
    );
    for file in [
        "proc/pressure/memory",
        "sys/fs/cgroup/sexy-oom.apps/memory.pressure",
    ] {
        t.put(file, "some avg10=0\nfull avg10=0");
    }
    t.put("sys/fs/cgroup/cgroup.controllers", "cpu memory");
    t.put(
        "sys/fs/cgroup/sexy-oom.apps/memory.current",
        &(12 * GIB).to_string(),
    );
    t.put("sys/fs/cgroup/sexy-oom.apps/memory.high", "max");
    let k = t.kernel();
    let g = control::group(&k, Mode::OpenRc).unwrap();
    let s = k.sample(Some(&g)).unwrap();
    assert_eq!(s.avail, GIB);
    let list = s.swaps.as_ref().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].total, 8 * GIB);
    assert_eq!(list[0].stats.unwrap().ram, 800 * MIB);
    assert!(!list[1].zram);
    assert_eq!(plan(&s, 10).reclaim, 64 * MIB);
}

#[test]
fn invalid_swap_data() {
    let dir = Temp::new();
    for s in [
        "",
        "Filename Type Size Used Priority\nbroken",
        "Filename Type Size Used Priority\n/dev/zram0 partition 200 500 1",
    ] {
        assert!(swaps(s, &dir.0).is_none());
    }
    let a = swaps(
        "Filename Type Size Used Priority\n/dev/zram0 partition 200 0 1",
        &dir.0,
    )
    .unwrap();
    assert!(a[0].stats.is_none());
    assert!(zram_ok(Some(&a), MIB).is_err());
    assert!(Zram::parse("1 2 bad 4").is_none());
}

#[test]
fn device_name_must_match() {
    let dir = Temp::new();
    for dev in [
        "/dev/zram",
        "/dev/zram0p1",
        "/swap/zram0",
        "/dev/zram0/../x",
    ] {
        let list = swaps(
            &format!("Filename Type Size Used Priority\n{dev} partition 200 0 1"),
            &dir.0,
        )
        .unwrap();
        assert!(!list[0].zram);
    }
}

#[test]
fn inactive_swap() {
    for list in [None, Some(vec![])] {
        let mut s = Sample::example(8);
        s.swaps = list;
        assert_eq!(plan(&s, 10).reclaim, 0);
        assert_eq!(plan(&s, 10).high, 12 * GIB);
    }
}

#[test]
fn conflicting_priority() {
    let z = Swap::example();
    for priority in [-2, 50, 100, 150] {
        let other = Swap {
            zram: false,
            priority,
            name: "/swap".into(),
            stats: None,
            ..z.clone()
        };
        assert_eq!(
            zram_ok(Some(&[z.clone(), other]), MIB).is_ok(),
            priority < 100
        );
    }
}

#[test]
fn idle_and_multiple_devices() {
    let z = Swap::example();
    let mut idle = Swap {
        name: "/dev/zram1".into(),
        used: 0,
        stats: Some(Zram {
            orig: 0,
            ram: 0,
            limit: 0,
        }),
        ..z
    };
    assert!(zram_ok(Some(&[z.clone(), idle.clone()]), MIB).is_ok());
    idle.used = idle.total;
    assert!(zram_ok(Some(&[z, idle]), MIB).is_err());
}

#[test]
fn poor_compression_or_exhaustion() {
    for i in 0..5 {
        let mut z = Swap::example();
        match i {
            0 => z.stats.as_mut().unwrap().ram = 2 * GIB,
            1 => z.stats.as_mut().unwrap().limit = 900 * MIB,
            2 => z.used = z.total * 9 / 10 + 1,
            3 => z.stats = None,
            _ => {
                z.total = 64 * MIB;
                z.used = 0;
            }
        }
        assert!(zram_ok(Some(&[z]), 64 * MIB).is_err());
    }
}

#[test]
fn parent_swap_cap() {
    let t = Temp::new();
    let k = t.kernel();
    t.put("sys/fs/cgroup/user/apps/memory.swap.max", "max");
    let group = k.root().join("user/apps");
    assert!(!k.swap_room(&group, MIB));
    t.put(
        "sys/fs/cgroup/user/memory.swap.max",
        &(100 * MIB).to_string(),
    );
    t.put(
        "sys/fs/cgroup/user/memory.swap.current",
        &(80 * MIB).to_string(),
    );
    assert!(k.swap_room(&group, 10 * MIB));
    assert!(!k.swap_room(&group, 64 * MIB));
    assert!(!k.swap_room(&k.root(), MIB));
    assert!(!k.swap_room(Path::new("/"), MIB));
}
