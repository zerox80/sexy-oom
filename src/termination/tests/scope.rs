//! Which groups belong to the service.

use super::app;
use crate::control::Mode;
use crate::termination::scope::Scope;

#[test]
fn only_application_scopes() {
    let scope = app();
    for path in [
        "/test/app.slice/app-browser.scope",
        "/test/app.slice/app-a.slice/app-a.service",
        "/test/app.slice/run-123.scope",
        // A terminal tab from a shell extension sits in session.slice.
        "/test/session.slice/vte-spawn-1.scope",
        "/test/background.slice/localsearch-3.service",
    ] {
        assert!(scope.contains(&format!("0::{path}")), "{path}");
    }
    for path in [
        "/test/app.slice/session-3.scope",
        "/test/app.slice/pipewire.service",
        "/test/app.slice/app-gnome.slice/gnome-session-manager@gnome.service",
        "/test/session.slice/org.gnome.Shell@wayland.service",
        "/test/init.scope",
        "/test",
        "/system.slice/a.scope",
        "/other/app.slice/app-browser.scope",
        "/test/app.slice/../app-b.scope",
        "/test/app.slice/foo.scope (deleted)",
    ] {
        assert!(!scope.contains(&format!("0::{path}")), "{path}");
    }
    // On machines with an extra cgroup v1 hierarchy the v2 line is not first.
    assert!(scope.contains("1:net_cls:/\n0::/test/app.slice/app-browser.scope"));
    assert!(!scope.allows(0));
    assert!(!scope.allows(1001));
    assert!(scope.allows(1000));
}

#[test]
fn explicit_openrc_only() {
    let s = Scope {
        mode: Mode::OpenRc,
        relative: "/sexy-oom.apps".into(),
        owner: 0,
        everything: false,
        guess: false,
    };
    assert!(s.contains("0::/sexy-oom.apps"));
    assert!(!s.contains("0::/sexy-oom.apps-old"));
    assert!(!s.allows(0));
    assert!(!s.allows(999));
    assert!(!s.allows(65534));
    assert!(s.allows(1001));
}

#[test]
fn system_scope_reaches_everything_but_the_session() {
    let s = Scope::system(false);
    for uid in [0, 250, 1000, 1001, 65534] {
        assert!(s.allows(uid));
    }
    let user = "/user.slice/user-1000.slice/user@1000.service";
    for path in [
        "/system.slice/postgresql.service".to_owned(),
        "/system.slice/docker-abc.scope".to_owned(),
        "/machine.slice/machine-qemu.scope".to_owned(),
        // Login on the text console or via SSH, with everything that runs there.
        "/user.slice/user-1000.slice/session-3.scope".to_owned(),
        format!("{user}/app.slice/app-browser.scope"),
        format!("{user}/session.slice/vte-spawn-1.scope"),
        format!("{user}/background.slice/localsearch-3.service"),
    ] {
        assert!(s.contains(&format!("0::{path}")), "{path}");
    }
    for path in [
        format!("{user}/session.slice/org.gnome.Shell@wayland.service"),
        format!("{user}/session.slice/pipewire.service"),
        format!("{user}/app.slice/dconf.service"),
        format!("{user}/init.scope"),
        "/system.slice/a.service (deleted)".to_owned(),
        "/system.slice/../a.service".to_owned(),
        "relative".to_owned(),
    ] {
        assert!(!s.contains(&format!("0::{path}")), "{path}");
    }
}
