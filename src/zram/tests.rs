//! zram on a rebuilt /proc, /sys and /dev. The kernel call is replaced by a note.

use super::device::{chosen, offers};
use super::header::{from_auxv, page};
use super::{ensure, own, Outcome};
use crate::testing::Temp;
use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const NO_SWAP: &str = "Filename\t\t\t\tType\t\tSize\t\tUsed\t\tPriority\n";
/// The line of /proc/swaps for the swap that sexy-oom sets up on the machine below.
const OWN: &str = "/dev/zram0 partition 6291452 0 100\n";
const METHODS: &str = "lzo-rle lzo lz4 [lz4hc] zstd deflate 842";

/// A machine with 6 GiB of RAM, no swap and one zram device nobody uses.
fn machine() -> Temp {
    let t = Temp::new();
    t.put(
        "proc/meminfo",
        "MemTotal: 6291456 kB\nMemAvailable: 5000000 kB\n",
    );
    t.put("proc/swaps", NO_SWAP);
    for name in [
        "swappiness",
        "page-cluster",
        "watermark_boost_factor",
        "watermark_scale_factor",
    ] {
        t.put(&format!("proc/sys/vm/{name}"), "60");
    }
    t.put("sys/class/zram-control/hot_add", "1");
    device(&t, 0, "0");
    t
}

fn device(t: &Temp, number: u32, disksize: &str) {
    t.put(&format!("sys/block/zram{number}/disksize"), disksize);
    t.put(&format!("sys/block/zram{number}/comp_algorithm"), METHODS);
    t.put(&format!("sys/block/zram{number}/reset"), "");
    t.put(&format!("dev/zram{number}"), "");
}

fn text(t: &Temp, file: &str) -> String {
    fs::read_to_string(t.0.join(file)).unwrap()
}

/// Runs the setup. Returns its outcome and the devices that were switched on.
fn run(t: &Temp, fail: bool) -> (crate::Result<Outcome>, Vec<PathBuf>) {
    let switched = RefCell::new(Vec::new());
    let outcome = ensure(&t.kernel(), &t.0.join("dev"), 4096, |node: &Path| {
        switched.borrow_mut().push(node.to_path_buf());
        if fail {
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        } else {
            Ok(())
        }
    });
    (outcome, switched.into_inner())
}

#[test]
fn a_machine_without_swap_gets_zram_as_large_as_its_ram() {
    let t = machine();
    let (outcome, switched) = run(&t, false);
    let Outcome::Created(made) = outcome.unwrap() else {
        panic!("nothing was set up");
    };
    assert_eq!(switched, [t.0.join("dev/zram0")]);
    assert_eq!(text(&t, "sys/block/zram0/disksize"), "6442450944");
    assert_eq!(text(&t, "sys/block/zram0/comp_algorithm"), "zstd");
    assert_eq!((made.size, made.algorithm.as_str()), (6 << 30, "zstd"));
    // The device starts with one page that the kernel accepts as a swap header.
    let head = fs::read(t.0.join("dev/zram0")).unwrap();
    assert_eq!(head.len(), 4096);
    assert!(head.ends_with(b"SWAPSPACE2"));
    for (name, value) in [
        ("swappiness", "180"),
        ("page-cluster", "0"),
        ("watermark_boost_factor", "0"),
        ("watermark_scale_factor", "125"),
    ] {
        assert_eq!(text(&t, &format!("proc/sys/vm/{name}")), value);
    }
    assert_eq!(made.refused.len(), 0);
    let said = Outcome::Created(made).to_string();
    assert!(said.contains("zram0 with 6.00 GiB, zstd, priority 100"));
    assert!(said.contains("swappiness 180, page-cluster 0"));
    assert!(!said.contains("zswap") && !said.contains("Not accepted"));
    // Once the kernel lists it, sexy-oom knows this swap as its own by its name.
    assert_eq!(own(&t.kernel(), &t.0.join("dev")), None);
    t.put("proc/swaps", &format!("{NO_SWAP}{OWN}"));
    assert_eq!(
        own(&t.kernel(), &t.0.join("dev")).as_deref(),
        Some("/dev/zram0")
    );
}

#[test]
fn an_active_zram_swap_is_left_alone() {
    let t = machine();
    t.put(
        "proc/swaps",
        &format!("{NO_SWAP}/dev/zram0 partition 4194304 1024 5\n"),
    );
    t.put("sys/block/zram0/disksize", "4294967296");
    let (outcome, switched) = run(&t, false);
    let Outcome::Present(found) = outcome.unwrap() else {
        panic!("a second swap was set up");
    };
    assert_eq!(found, "/dev/zram0");
    assert_eq!(switched.len(), 0);
    // Neither the device nor the kernel values of whoever set it up are touched.
    assert_eq!(text(&t, "sys/block/zram0/comp_algorithm"), METHODS);
    assert_eq!(text(&t, "proc/sys/vm/swappiness"), "60");
    assert_eq!(text(&t, "dev/zram0"), "");
    assert!(Outcome::Present(found)
        .to_string()
        .contains("already active on /dev/zram0"));
    // A swap of someone else carries another name or none, also on a device that
    // sexy-oom had used before.
    assert_eq!(own(&t.kernel(), &t.0.join("dev")), None);
    let mut foreign = page(4096, 4 << 30).unwrap();
    foreign[1052..1068].copy_from_slice(b"swap-of-somebody");
    fs::write(t.0.join("dev/zram0"), foreign).unwrap();
    assert_eq!(own(&t.kernel(), &t.0.join("dev")), None);
    // A device that cannot be read is not an own one either.
    fs::remove_file(t.0.join("dev/zram0")).unwrap();
    assert_eq!(own(&t.kernel(), &t.0.join("dev")), None);
}

#[test]
fn a_device_in_use_for_something_else_is_not_taken() {
    let t = machine();
    t.put("sys/block/zram0/disksize", "1073741824");
    device(&t, 1, "0");
    let (outcome, switched) = run(&t, false);
    assert!(matches!(outcome.unwrap(), Outcome::Created(_)));
    assert_eq!(switched, [t.0.join("dev/zram1")]);
    assert_eq!(text(&t, "sys/block/zram0/disksize"), "1073741824");
    // With no idle device the kernel is asked for a new one. Here it answers with 1.
    let asked = machine();
    asked.put("sys/block/zram0/disksize", "1073741824");
    asked.put("dev/zram1", "");
    asked.put("sys/block/zram1/reset", "");
    let (outcome, switched) = run(&asked, false);
    // The files of the new device are missing in this tree, so its size cannot be set.
    assert!(outcome.is_err());
    assert_eq!(switched.len(), 0);
}

#[test]
fn a_failed_start_leaves_no_half_prepared_device() {
    let t = machine();
    let (outcome, switched) = run(&t, true);
    let failure = outcome.err().unwrap().to_string();
    assert!(
        failure.contains("zram0") && failure.contains("swapon"),
        "{failure}"
    );
    assert_eq!(switched.len(), 1);
    assert_eq!(text(&t, "sys/block/zram0/reset"), "1");
    // Without a swap there is no reason to change how the kernel swaps.
    assert_eq!(text(&t, "proc/sys/vm/swappiness"), "60");
}

#[test]
fn zswap_is_switched_off_in_front_of_zram_only() {
    let t = machine();
    t.put("sys/module/zswap/parameters/enabled", "Y");
    let (outcome, _) = run(&t, false);
    let Outcome::Created(made) = outcome.unwrap() else {
        panic!("nothing was set up");
    };
    assert!(made.zswap_off);
    assert_eq!(text(&t, "sys/module/zswap/parameters/enabled"), "N");
    assert!(Outcome::Created(made)
        .to_string()
        .contains("zswap switched off"));
    // With a swap on disk zswap keeps its use and stays as it is.
    let disk = machine();
    disk.put("sys/module/zswap/parameters/enabled", "Y");
    disk.put(
        "proc/swaps",
        &format!("{NO_SWAP}/dev/sda2 partition 8388608 0 -2\n"),
    );
    let (outcome, switched) = run(&disk, false);
    let Outcome::Created(made) = outcome.unwrap() else {
        panic!("nothing was set up");
    };
    assert_eq!(switched.len(), 1);
    assert!(!made.zswap_off);
    assert_eq!(text(&disk, "sys/module/zswap/parameters/enabled"), "Y");
}

#[test]
fn kernel_values_that_are_missing_are_named() {
    let t = machine();
    fs::remove_file(t.0.join("proc/sys/vm/watermark_boost_factor")).unwrap();
    let (outcome, _) = run(&t, false);
    let Outcome::Created(made) = outcome.unwrap() else {
        panic!("nothing was set up");
    };
    assert_eq!(made.refused, ["watermark_boost_factor"]);
    assert_eq!(made.tuned.len(), 3);
    // Nothing is created in place of a file the kernel does not have.
    assert!(!t.0.join("proc/sys/vm/watermark_boost_factor").exists());
    assert!(Outcome::Created(made)
        .to_string()
        .contains("Not accepted: watermark_boost_factor."));
}

#[test]
fn without_readable_swaps_nothing_is_set_up() {
    let t = machine();
    t.put("proc/swaps", "nonsense");
    let (outcome, switched) = run(&t, false);
    assert!(outcome.is_err());
    assert_eq!(switched.len(), 0);
    assert_eq!(text(&t, "sys/block/zram0/disksize"), "0");
}

#[test]
fn the_compression_method() {
    assert!(offers(METHODS, "zstd"));
    assert!(offers("lzo [zstd]", "zstd"));
    assert!(!offers("lzo-rle [lzo]", "zstd"));
    // A name that only contains the wanted one is another method.
    assert!(!offers("lzo zstdx", "zstd"));
    assert_eq!(chosen(METHODS), Some("lz4hc"));
    assert_eq!(chosen("lzo zstd"), None);
}

#[test]
fn the_swap_header() {
    let head = page(4096, 6 << 30).unwrap();
    assert_eq!(head.len(), 4096);
    assert!(head[..1024].iter().all(|b| *b == 0));
    assert_eq!(head[1024..1028], 1_u32.to_ne_bytes());
    // The last page of 6 GiB in pages of 4 KiB.
    assert_eq!(head[1028..1032], 1_572_863_u32.to_ne_bytes());
    assert_eq!(head[1032..1036], [0; 4]);
    // No id, and the name that tools show for this swap.
    assert_eq!(head[1036..1052], [0; 16]);
    assert_eq!(&head[1052..1068], b"sexy-oom\0\0\0\0\0\0\0\0");
    assert!(head[1068..4086].iter().all(|b| *b == 0));
    assert_eq!(&head[4086..], b"SWAPSPACE2");
    // Larger pages move the mark to their own end.
    let large = page(65536, 6 << 30).unwrap();
    assert_eq!(&large[65526..], b"SWAPSPACE2");
    assert_eq!(large[1028..1032], 98_303_u32.to_ne_bytes());
    // More pages than the field can count: the kernel takes the size of the device then.
    let huge = page(4096, 1 << 50).unwrap();
    assert_eq!(huge[1028..1032], u32::MAX.to_ne_bytes());
    for (size, bytes) in [
        (4096, 4096 * 9),
        (1000, 6 << 30),
        (2048, 6 << 30),
        (0, 6 << 30),
    ] {
        assert!(page(size, bytes).is_none(), "{size} {bytes}");
    }
}

#[test]
fn the_page_size_of_the_kernel() {
    let word = |n: usize| n.to_ne_bytes();
    let auxv = [word(33), word(77), word(6), word(16384), word(0), word(0)].concat();
    assert_eq!(from_auxv(&auxv), Some(16384));
    assert_eq!(from_auxv(&[word(33), word(6)].concat()), None);
    assert_eq!(from_auxv(&[]), None);
    // The running kernel has one, and it is a size a header can be built for.
    assert!(page(super::header::page_size(), 6 << 30).is_some());
}
