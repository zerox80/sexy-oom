//! Recognize running user services.

use super::{Temp, WORK};
use crate::metrics::Kernel;
use crate::termination::services::{count_running, same_program, stop_user_services, user_service};
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

#[test]
fn finds_services_started_from_one_program() {
    // This is how the command line looks in /proc: each argument ends with a null byte.
    let line = |args: &[&str]| {
        args.iter()
            .flat_map(|arg| arg.bytes().chain([0]))
            .collect::<Vec<u8>>()
    };
    let bin = "/usr/local/bin/sexy-oom";
    assert!(user_service(&line(&[
        bin,
        "_serve",
        "app.slice",
        "15",
        "90"
    ])));
    assert!(user_service(&line(&[
        "sexy-oom",
        "_serve",
        "sexyoom.slice",
        "15"
    ])));
    assert!(!user_service(&line(&[bin, "_serve", "system", "90"])));
    assert!(!user_service(&line(&[bin, "_reset", "app.slice"])));
    assert!(!user_service(&line(&[bin, "status"])));
    assert!(!user_service(b""));
    let t = Temp::new();
    t.item(28001, "sexy-oom", 3000, WORK, 1000, 0);
    t.item(28002, "sexy-oom", 3000, WORK, 1001, 0);
    t.item(28003, "editor", 3000, WORK, 1000, 0);
    let k = Kernel {
        proc: t.0.clone(),
        sys: t.0.join("sys"),
        run: t.0.join("run"),
    };
    assert_eq!(count_running(&k, Path::new("/usr/bin/sexy-oom")), 2);
    assert_eq!(count_running(&k, Path::new("/usr/local/bin/sexy-oom")), 0);
    // Without real processes behind it, nothing is signaled.
    assert_eq!(stop_user_services(&k, Path::new("/usr/bin/sexy-oom")), 0);
}

#[test]
fn a_deleted_program_file_still_counts_as_the_same() {
    let bin = Path::new("/usr/local/bin/sexy-oom");
    assert!(same_program(bin, bin));
    assert!(same_program(
        Path::new("/usr/local/bin/sexy-oom (deleted)"),
        bin
    ));
    assert!(!same_program(Path::new("/usr/bin/sexy-oom"), bin));
    assert!(!same_program(Path::new("/usr/bin/sexy-oom (deleted)"), bin));
    // A path that is not UTF-8 only matches itself, never another such path.
    let odd = Path::new(OsStr::from_bytes(b"/opt/\xff/sexy-oom"));
    let other = Path::new(OsStr::from_bytes(b"/opt/\xfe/sexy-oom"));
    assert!(same_program(odd, odd));
    assert!(!same_program(other, odd));
    assert!(!same_program(Path::new("/usr/bin/editor"), odd));
}
