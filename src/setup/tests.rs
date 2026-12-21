//! Tests for the service files and the `OpenRC` script.

use super::predecessor::trace;
use super::units::{system_unit, systemd_unit, SYSTEM_BIN, USER_PROGRAM};
use crate::control;
use crate::control::Mode;
use crate::policy::DEFAULT_RESERVE;
use crate::termination::DEFAULT_KILL_AT;
use crate::testing::Temp;
use std::path::Path;
use std::process::Command;

#[test]
fn private_unit_carries_the_defaults() {
    let text = systemd_unit(Mode::Apps, DEFAULT_RESERVE, DEFAULT_KILL_AT, USER_PROGRAM);
    assert!(text.contains("ExecStart=\"%h/.local/bin/sexy-oom\" _serve app.slice 15 90\n"));
}

#[test]
fn systemd_service_is_outside_target() {
    for mode in [Mode::Apps, Mode::Private] {
        let text = systemd_unit(mode, 15, 90, USER_PROGRAM);
        // Not in the target group and not in background.slice with the smallest CPU share.
        assert!(text.contains("Slice=session.slice"));
        assert!(text.contains(&format!("Wants={}", mode.name())));
        assert!(text.contains(&format!("_reset {}", mode.name())));
        assert!(!text.contains("MemoryMax="));
        // An exit with an error code also restarts the service, without giving up.
        assert!(text.contains("Restart=on-failure"));
        assert!(text.contains("StartLimitIntervalSec=0"));
        assert!(text.contains("ends processes from 90%%"));
        // An error during setup already does not lead to a restart loop.
        assert!(text.contains("RestartPreventExitStatus=2"));
        // Not for root or the login screen when the unit applies to everyone.
        assert!(text.contains("ConditionUser=!@system"));
    }
}

#[test]
fn system_service_unit() {
    let text = system_unit(85);
    assert!(text.contains("ExecStart=/usr/local/bin/sexy-oom _serve system 85\n"));
    assert!(text.contains("WantedBy=multi-user.target"));
    // Runtime data readable by everyone so the user services can see it.
    assert!(text.contains("RuntimeDirectory=sexy-oom\nRuntimeDirectoryMode=0755"));
    assert!(text.contains("UMask=0022"));
    assert!(text.contains("Restart=on-failure") && text.contains("RestartPreventExitStatus=2"));
    // The guard itself is the last thing the kernel should end.
    assert!(text.contains("OOMScoreAdjust=-900"));
    assert!(!text.contains("Slice=") && !text.contains("%h"));
    // The user service for everyone starts the same program without a path into the user directory.
    let shared = systemd_unit(Mode::Apps, 16, 85, SYSTEM_BIN);
    assert!(shared.contains("ExecStart=/usr/local/bin/sexy-oom _serve app.slice 16 85\n"));
    assert!(shared.contains("ExecStopPost=/usr/local/bin/sexy-oom _reset app.slice\n"));
}

#[test]
fn openrc_service_defaults() {
    let text = include_str!("../../openrc/sexy-oom");
    assert!(text.contains("supervisor=\"supervise-daemon\""));
    assert!(text.contains("sexy_oom_enable_memory:-no"));
    assert!(text.contains("_reset sexy-oom.apps"));
    // OpenRC keeps no log of its own, so the service names a file for it.
    assert!(text.contains("output_log=\"/var/log/sexy-oom.log\""));
    assert!(text.contains("error_log=\"/var/log/sexy-oom.log\""));
}

#[test]
fn offline_unit_enable_and_disable() {
    // --root and --global only work on the temporary directory structure.
    // On OpenRC hosts the systemd CLI may be missing.
    if !Path::new("/usr/bin/systemctl").is_file() {
        return;
    }
    let t = Temp::new();
    t.put(
        "etc/systemd/user/default.target",
        "[Unit]\nDescription=Test\n",
    );
    for mode in [Mode::Apps, Mode::Private] {
        t.put(
            "etc/systemd/user/sexy-oom.service",
            &systemd_unit(mode, DEFAULT_RESERVE, DEFAULT_KILL_AT, SYSTEM_BIN),
        );
        for op in ["enable", "is-enabled", "disable"] {
            let output = Command::new("/usr/bin/systemctl")
                .arg("--root")
                .arg(&t.0)
                .args(["--global", "--no-reload", op, "sexy-oom.service"])
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(
                t.0.join("etc/systemd/user/default.target.wants/sexy-oom.service")
                    .is_symlink(),
                op != "disable"
            );
        }
    }
    // The system service can be enabled and disabled the same way.
    t.put(
        "etc/systemd/system/multi-user.target",
        "[Unit]\nDescription=Test\n",
    );
    t.put(
        "etc/systemd/system/sexy-oom.service",
        &system_unit(DEFAULT_KILL_AT),
    );
    for op in ["enable", "is-enabled", "disable"] {
        let output = Command::new("/usr/bin/systemctl")
            .arg("--root")
            .arg(&t.0)
            .args(["--no-reload", op, "sexy-oom.service"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            t.0.join("etc/systemd/system/multi-user.target.wants/sexy-oom.service")
                .is_symlink(),
            op != "disable"
        );
    }
}

#[test]
fn openrc_hook_does_not_change_parent_without_opt_in() {
    let t = Temp::new();
    t.put("init", include_str!("../../openrc/sexy-oom"));
    t.put("group/cgroup.controllers", "memory pids");
    t.put("group/cgroup.subtree_control", "pids");
    t.put("group/sexy-oom.apps/memory.high", "max");
    let script = r#"
    . ./init
    eerror() { echo "$*" >&2; }
    rwroot="$PWD/group"
    rwgroup="$rwroot/sexy-oom.apps"
    sexy_oom_enable_memory=no
    if start_pre; then exit 1; fi
    [ "$(cat "$rwroot/cgroup.subtree_control")" = pids ] || exit 2
    sexy_oom_enable_memory=yes
    start_pre || exit 3
    [ "$(cat "$rwroot/cgroup.subtree_control")" = +memory ] || exit 4
    [ "$command_args" = "_serve sexy-oom.apps 15 90 group" ] || exit 5
    sexy_oom_reserve=25 sexy_oom_kill_at=80 sexy_oom_scope=system
    . ./init
    [ "$command_args" = "_serve sexy-oom.apps 25 80 system" ] || exit 6
    "#;
    let out = Command::new("/bin/sh")
        .current_dir(&t.0)
        .env_remove("sexy_oom_reserve")
        .env_remove("sexy_oom_kill_at")
        .env_remove("sexy_oom_scope")
        .args(["-c", script])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
}

#[test]
fn openrc_missing_memory_controller() {
    let t = Temp::new();
    t.put("sys/fs/cgroup/cgroup.controllers", "pids");
    assert!(control::group(&t.kernel(), Mode::OpenRc).is_err());
}

#[test]
fn an_installation_under_the_old_name_is_found() {
    let t = Temp::new();
    let home = t.0.join("home");
    let config = home.join(".config");
    assert!(trace(&t.0, Some(&home), Some(&config)).is_none());
    t.put("home/.local/bin/ramwache", "");
    let (path, remove) = trace(&t.0, Some(&home), Some(&config)).unwrap();
    assert!(path.ends_with(".local/bin/ramwache"));
    assert_eq!(remove, "~/.local/bin/ramwache uninstall");
    // The installation for the whole machine comes first: it needs sudo to remove.
    t.put("etc/systemd/user/ramwache.service", "");
    let (_, remove) = trace(&t.0, Some(&home), Some(&config)).unwrap();
    assert_eq!(remove, "sudo /usr/local/bin/ramwache uninstall-system");
    let rc = Temp::new();
    rc.put("etc/init.d/ramwache", "");
    let (_, remove) = trace(&rc.0, None, None).unwrap();
    assert_eq!(remove, "sudo /usr/local/bin/ramwache uninstall-openrc");
}
