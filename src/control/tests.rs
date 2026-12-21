//! Tests for the limit, the journal and the handover to the system service.

use super::guard::Guard;
use super::mode::Mode;
use super::reclaim::Reclaimer;
use super::relay::Relay;
use super::state::State;
use super::systemctl::as_user;
use super::target::Target;
use crate::testing::Temp;
use crate::{control, read, GIB, MIB};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::process::Stdio;

/// An empty target group in the test directory, still without a limit.
fn target(t: &Temp) -> Target {
    t.put("apps/memory.high", "max");
    Target {
        mode: Mode::OpenRc,
        path: t.0.join("apps"),
        state: t.0.join("state"),
        kill_at: 90,
    }
}

#[test]
fn accepts_only_this_users_group() {
    let check = |p| control::validate_group(p, Mode::Apps, 1000).is_ok();
    assert!(check(
        "/user.slice/user-1000.slice/user@1000.service/app.slice"
    ));
    for p in [
        "/system.slice",
        "/user@1.service/app.slice",
        "/user@1000.service/sexyoom.slice",
        "app.slice",
        "/../user@1000.service/app.slice",
    ] {
        assert!(!check(p));
    }
}

#[test]
fn existing_limit_untouched() {
    let t = Temp::new();
    let target = target(&t);
    t.put("apps/memory.high", "128000");
    assert!(target.adjust(None, Some(GIB), 10).is_err());
    assert!(!target.state.exists());
    assert_eq!(read(&target.path.join("memory.high")).unwrap(), "128000");
}

#[test]
fn change_and_stop() {
    let t = Temp::new();
    let target = target(&t);
    target.adjust(None, Some(10 * GIB), 10).unwrap();
    target.adjust(Some(10 * GIB), Some(11 * GIB), 10).unwrap();
    let s = State::load(&target.state).unwrap().unwrap();
    assert_eq!(s.high, 11 * GIB);
    assert_eq!(s.reserve, 10);
    assert_eq!(s.kill_at, 90);
    assert!(read(&target.state).unwrap().ends_with(" 90"));
    target.restore().unwrap();
    target.restore().unwrap();
    assert_eq!(read(&target.path.join("memory.high")).unwrap(), "max");
    assert!(!target.state.exists());
}

#[test]
fn foreign_change_kept() {
    let t = Temp::new();
    let target = target(&t);
    target.adjust(None, Some(10 * GIB), 10).unwrap();
    t.put("apps/memory.high", "64000");
    assert!(target.adjust(Some(10 * GIB), None, 10).is_err());
    target.restore().unwrap();
    assert_eq!(read(&target.path.join("memory.high")).unwrap(), "64000");
}

#[test]
fn recovery_during_change() {
    for v in ["100", "200"] {
        let t = Temp::new();
        let target = target(&t);
        t.put("state", "sexy-oom.apps 10 5 200 100 90");
        t.put("apps/memory.high", v);
        target.restore().unwrap();
        assert_eq!(read(&target.path.join("memory.high")).unwrap(), "max");
    }
}

#[test]
fn reject_corrupt_state() {
    let t = Temp::new();
    let target = target(&t);
    for text in [
        "",
        "other 10 3 100 max 90",
        "sexy-oom.apps 110 3 100 max 90",
        "sexy-oom.apps 10 0 100 max 90",
        "sexy-oom.apps 10 1 4 broken 90",
        "sexy-oom.apps 10 3 100 max",
        "sexy-oom.apps 10 3 100 max 50",
        "sexy-oom.apps 10 3 100 max 90 extra",
    ] {
        t.put("state", text);
        assert!(State::load(&target.state).is_err(), "{text}");
    }
    t.put("state", "sexy-oom.apps 20 3 100 max 85");
    assert_eq!(State::load(&target.state).unwrap().unwrap().kill_at, 85);
}

#[test]
fn user_service_is_recognised_only_while_it_runs() {
    let t = Temp::new();
    let k = t.kernel();
    let target = target(&t);
    t.put("state", "sexy-oom.apps 10 4242 100 max 90");
    let s = State::load(&target.state).unwrap().unwrap();
    // The file belongs to the user who wrote it, and so must the process.
    assert_eq!(s.owner, control::uid().unwrap());
    assert!(!control::alive(&k, &s));
    // A reused process ID: another program has it now.
    t.put("proc/4242/comm", "bash\n");
    assert!(!control::alive(&k, &s));
    t.put("proc/4242/comm", "sexy-oom\n");
    assert!(control::alive(&k, &s));
    // The same name, but not the user of the file.
    let foreign = State {
        owner: s.owner + 1,
        ..s
    };
    assert!(!control::alive(&k, &foreign));
}

#[test]
fn needs_systemd_247_or_newer() {
    for recent in ["247", "255.4-1-arch", "256~rc1", "257 (257.1-1)"] {
        assert!(control::check_version(recent).is_ok(), "{recent}");
    }
    for old in ["246", "246.13", "", "unknown"] {
        assert!(control::check_version(old).is_err(), "{old}");
    }
}

#[test]
fn program_for_a_user_keeps_nothing_of_root() {
    let me = fs::metadata("/proc/self").unwrap();
    let child = as_user("/bin/sh", me.uid(), me.gid())
        .args(["-c", "readlink /proc/$$/cwd; cat /proc/$$/stat"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let pid = child.id().to_string();
    let out = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
    let (cwd, stat) = out.split_once('\n').unwrap();
    assert_eq!(cwd, "/");
    // After the name in brackets: state, parent, process group, session, terminal.
    let fields: Vec<_> = stat
        .rsplit_once(')')
        .unwrap()
        .1
        .split_whitespace()
        .collect();
    assert_eq!(fields[2..5], [pid.as_str(), pid.as_str(), "0"]);
}

#[test]
fn request_is_scoped_and_failure_stops() {
    let t = Temp::new();
    t.put("apps/memory.reclaim", "");
    let mut r = Reclaimer::default();
    let p = t.0.join("apps/memory.reclaim");
    assert!(r.request(&p, 64 * MIB));
    assert_eq!(read(&p).unwrap(), "67108864 swappiness=133");
    assert!(!r.request(&t.0.join("missing"), 64 * MIB));
    assert!(!r.request(&p, 64 * MIB));
}

#[test]
fn system_service_is_recognised_only_while_it_runs() {
    let t = Temp::new();
    let k = t.kernel();
    assert_eq!(Guard::alive(&k), None);
    let guard = Guard {
        pid: 4242,
        kill_at: 85,
    };
    guard.save(&k).unwrap();
    assert_eq!(
        fs::read_to_string(t.0.join("run/sexy-oom/system.state")).unwrap(),
        "system 4242 85\n"
    );
    // File there, process not: counts as not active.
    assert_eq!(Guard::alive(&k), None);
    t.put("proc/4242/comm", "bash\n");
    assert_eq!(Guard::alive(&k), None);
    t.put("proc/4242/comm", "sexy-oom\n");
    assert_eq!(Guard::alive(&k), Some(guard));
    for broken in [
        "",
        "system",
        "system 4242",
        "system 0 85",
        "system 4242 50",
        "system 4242 85 x",
        "app.slice 4242 85",
    ] {
        t.put("run/sexy-oom/system.state", broken);
        assert_eq!(Guard::alive(&k), None, "{broken}");
    }
}

#[test]
fn desktop_gets_each_system_notice_once() {
    let t = Temp::new();
    let k = t.kernel();
    let mut early = Relay::new(&k);
    assert_eq!(early.poll(&k), None);
    Guard::publish(&k, "Low on RAM. Ended: cc1plus").unwrap();
    assert_eq!(
        early.poll(&k).as_deref(),
        Some("Low on RAM. Ended: cc1plus")
    );
    assert_eq!(early.poll(&k), None);
    // Whoever logs in later does not get the old notice any more.
    let mut late = Relay::new(&k);
    assert_eq!(late.poll(&k), None);
    // The same text again is a new notice.
    std::thread::sleep(std::time::Duration::from_millis(3));
    Guard::publish(&k, "Low on RAM. Ended: cc1plus").unwrap();
    assert!(early.poll(&k).is_some() && late.poll(&k).is_some());
    assert_eq!(late.poll(&k), None);
    // Control characters and overlong texts do not reach the desktop.
    t.put(
        "run/sexy-oom/notice",
        &format!("7 a\u{1b}[31mb{}\n", "x".repeat(500)),
    );
    let shown = late.poll(&k).unwrap();
    assert!(shown.starts_with("a[31mb") && shown.chars().count() == 300);
    fs::remove_file(t.0.join("run/sexy-oom/notice")).unwrap();
    assert_eq!(late.poll(&k), None);
}
