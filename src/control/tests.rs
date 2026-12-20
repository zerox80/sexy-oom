//! Tests for the limit, the journal and the handover to the system service.

use super::guard::Guard;
use super::mode::Mode;
use super::reclaim::Reclaimer;
use super::relay::Relay;
use super::state::State;
use super::target::Target;
use crate::testing::Temp;
use crate::{control, read, GIB, MIB};
use std::fs;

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
        "/user@1000.service/ramwache.slice",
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
        t.put("state", "ramwache.apps 10 5 200 100");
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
        "other 10 3 100 max",
        "ramwache.apps 110 3 100 max",
        "ramwache.apps 10 0 100 max",
        "ramwache.apps 10 1 4 broken",
        "ramwache.apps 10 3 100 max 50",
        "ramwache.apps 10 3 100 max 90 extra",
    ] {
        t.put("state", text);
        assert!(State::load(&target.state).is_err());
    }
    // Runtime data of Ramwache 2.1 without a kill line stays readable.
    t.put("state", "ramwache.apps 10 3 100 max");
    assert_eq!(State::load(&target.state).unwrap().unwrap().kill_at, 90);
    t.put("state", "ramwache.apps 20 3 100 max 85");
    assert_eq!(State::load(&target.state).unwrap().unwrap().kill_at, 85);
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
        fs::read_to_string(t.0.join("run/ramwache/system.state")).unwrap(),
        "system 4242 85\n"
    );
    // File there, process not: counts as not active.
    assert_eq!(Guard::alive(&k), None);
    t.put("proc/4242/comm", "bash\n");
    assert_eq!(Guard::alive(&k), None);
    t.put("proc/4242/comm", "ramwache\n");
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
        t.put("run/ramwache/system.state", broken);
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
        "run/ramwache/notice",
        &format!("7 a\u{1b}[31mb{}\n", "x".repeat(500)),
    );
    let shown = late.poll(&k).unwrap();
    assert!(shown.starts_with("a[31mb") && shown.chars().count() == 300);
    fs::remove_file(t.0.join("run/ramwache/notice")).unwrap();
    assert_eq!(late.poll(&k), None);
}
