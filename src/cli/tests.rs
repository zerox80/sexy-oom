//! Tests for options and display.

use super::options::options;
use super::status::{distribution, zram_hint};
use crate::control::Mode;
use crate::policy;
use crate::policy::{reserve, DEFAULT_RESERVE};
use crate::termination::DEFAULT_KILL_AT;
use std::ffi::OsString;

#[test]
fn installs_keep_buffer_above_kill_line() {
    assert_eq!((DEFAULT_RESERVE, DEFAULT_KILL_AT), (15, 90));
    assert!(DEFAULT_RESERVE >= policy::least_reserve(DEFAULT_KILL_AT));
    for action in ["install", "install-openrc", "install-system"] {
        let (_, reserve, kill_at) = options(action, &[]).unwrap();
        assert_eq!((reserve, kill_at), (15, 90));
    }
    let rc = include_str!("../../openrc/ramwache");
    assert!(rc.contains("ramwache_reserve:-15") && rc.contains("ramwache_kill_at:-90"));
}

#[test]
fn kill_line_option() {
    let parse = |args: &[&str]| {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        options("install", &args).map(|(_, reserve, kill_at)| (reserve, kill_at))
    };
    assert_eq!(parse(&["--kill-at", "95"]).unwrap(), (15, 95));
    assert_eq!(
        parse(&["--kill-at", "95", "--reserve", "6"]).unwrap(),
        (6, 95)
    );
    // Without an explicit value the reserve moves along, instead of sitting on the kill line.
    assert_eq!(parse(&["--kill-at", "80"]).unwrap(), (21, 80));
    for bad in [
        &["--kill-at"][..],
        &["--kill-at", "60"],
        &["--kill-at", "99"],
        &["--reserve", "10"],
        &["--kill-at", "95", "--reserve", "5"],
        &["--kill-at", "80", "--reserve", "20"],
    ] {
        assert!(parse(bad).is_err(), "{bad:?}");
    }
    assert_eq!(policy::least_reserve(90), 11);
    assert_eq!(policy::least_reserve(97), 4);
}

#[test]
fn check_options() {
    for s in ["0", "4", "41", "-1", "hundert"] {
        assert!(reserve(s).is_err());
    }
    assert_eq!(
        options(
            "install",
            &["--only-run".into(), "--reserve".into(), "20".into()]
        )
        .unwrap(),
        (Mode::Private, 20, 90)
    );
    assert!(options("install-openrc", &["--only-run".into()]).is_err());
    // The system service covers the whole machine, not selected programs.
    assert!(options("install-system", &["--only-run".into()]).is_err());
    assert_eq!(
        options("install-system", &["--kill-at".into(), "85".into()]).unwrap(),
        (Mode::Apps, 16, 85)
    );
    assert!(options("install", &["--reserve".into()]).is_err());
}

#[test]
fn distro_specific_zram_help() {
    assert_eq!(distribution("VERSION_ID=42\nID=\"fedora\"\n"), "fedora");
    assert_eq!(distribution("ID='arch'"), "arch");
    assert_eq!(distribution("ID=gentoo"), "gentoo");
    assert!(zram_hint("fedora", "systemd").unwrap().contains("defaults"));
    assert!(zram_hint("arch", "systemd").unwrap().contains(".conf"));
    assert!(zram_hint("gentoo", "OpenRC").unwrap().contains("zram-init"));
    assert!(zram_hint("gentoo", "systemd").is_none());
}
