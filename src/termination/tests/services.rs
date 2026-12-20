//! Recognize running user services.

use super::{Temp, WORK};
use crate::metrics::Kernel;
use crate::termination::services::{count_running, stop_user_services, user_service};
use std::path::Path;

#[test]
fn finds_services_started_from_one_program() {
    // This is how the command line looks in /proc: each argument ends with a null byte.
    let line = |args: &[&str]| {
        args.iter()
            .flat_map(|arg| arg.bytes().chain([0]))
            .collect::<Vec<u8>>()
    };
    let bin = "/usr/local/bin/ramwache";
    assert!(user_service(&line(&[
        bin,
        "_serve",
        "app.slice",
        "15",
        "90"
    ])));
    assert!(user_service(&line(&[
        "ramwache",
        "_serve",
        "ramwache.slice",
        "15"
    ])));
    assert!(!user_service(&line(&[bin, "_serve", "system", "90"])));
    assert!(!user_service(&line(&[bin, "_reset", "app.slice"])));
    assert!(!user_service(&line(&[bin, "status"])));
    assert!(!user_service(b""));
    let t = Temp::new();
    t.item(28001, "ramwache", 3000, WORK, 1000, 0);
    t.item(28002, "ramwache", 3000, WORK, 1001, 0);
    t.item(28003, "editor", 3000, WORK, 1000, 0);
    let k = Kernel {
        proc: t.0.clone(),
        sys: t.0.join("sys"),
        run: t.0.join("run"),
    };
    assert_eq!(count_running(&k, Path::new("/usr/bin/ramwache")), 2);
    assert_eq!(count_running(&k, Path::new("/usr/local/bin/ramwache")), 0);
    // Without real processes behind it, nothing is signaled.
    assert_eq!(stop_user_services(&k, Path::new("/usr/bin/ramwache")), 0);
}
