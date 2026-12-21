//! The choice of the group.

use super::{app, Temp, KB, WEB, WORK};
use crate::termination::census::{census, totals, Totals};
use crate::termination::scope::Scope;
use crate::termination::verdict::{blocked_text, decide, grown, Verdict};
use crate::GIB;

#[test]
fn largest_group_wins_not_largest_process() {
    let t = Temp::new();
    // A build of many medium-sized processes against an app with one big one.
    for i in 0..8 {
        t.item(21000 + i, "cc1plus", 400_000, WORK, 1000, 0);
    }
    t.item(21100, "cc1plus", 450_000, WORK, 1000, 0);
    t.item(21200, "browser", 1_500_000, WEB, 1000, 0);
    let mut groups = t.census();
    assert_eq!(
        decide(&groups, None, 16 * GIB, false),
        Verdict::Largest(WORK.into())
    );
    assert_eq!(groups.remove(WORK).unwrap().best.unwrap().pid, 21100);
}

#[test]
fn app_can_rank_its_own_processes() {
    let t = Temp::new();
    // Browser: big main process with 100, smaller tabs with 300. A tab should go.
    t.item(22001, "browser", 900_000, WEB, 1000, 100);
    t.item(22002, "tab", 300_000, WEB, 1000, 300);
    t.item(22003, "tab", 500_000, WEB, 1000, 300);
    t.item(22004, "gpu", 400_000, WEB, 1000, 200);
    let mut groups = t.census();
    assert_eq!(groups.remove(WEB).unwrap().best.unwrap().pid, 22003);
}

#[test]
fn grown_group_beats_bigger_static_one() {
    let t = Temp::new();
    t.item(23001, "browser", 6_000_000, WEB, 1000, 0);
    t.item(23002, "script", 3_000_000, WORK, 1000, 0);
    let groups = t.census();
    // Without history the largest group is hit.
    assert_eq!(
        decide(&groups, None, 16 * GIB, false),
        Verdict::Largest(WEB.into())
    );
    // The browser was already that big, the script is new.
    let mut base = totals(&groups);
    base.insert(WORK.into(), 200_000 * KB);
    assert_eq!(
        decide(&groups, Some(&base), 16 * GIB, false),
        Verdict::Culprit(WORK.into())
    );
    base.remove(WORK);
    assert_eq!(
        decide(&groups, Some(&base), 16 * GIB, false),
        Verdict::Culprit(WORK.into())
    );
    // Small growth below 2% of RAM does not count as the cause.
    base.insert(WORK.into(), 2_900_000 * KB);
    assert_eq!(
        decide(&groups, Some(&base), 16 * GIB, false),
        Verdict::Largest(WEB.into())
    );
}

#[test]
fn foreign_cause_spares_own_apps() {
    let t = Temp::new();
    let tab = "/test/app.slice/vte-spawn-1.scope";
    t.item(24001, "browser", 3_000_000, WEB, 1000, 0);
    t.item(24002, "bash", 5000, tab, 1000, 0);
    t.item(24003, "emerge", 200_000, tab, 0, 0);
    for i in 0..8 {
        t.item(24010 + i, "cc1plus", 900_000, tab, 250, 0);
    }
    let groups = t.census();
    assert_eq!(groups[tab].own, 0);
    let all = groups[tab].all();
    // If the build grows, the browser is spared even at critical RAM.
    let mut base = totals(&groups);
    base.insert(tab.into(), 500_000 * KB);
    for urgent in [false, true] {
        assert_eq!(
            decide(&groups, Some(&base), 16 * GIB, urgent),
            Verdict::Blocked(tab.into(), all)
        );
    }
    // Without visible growth: wait first, at critical RAM the largest own app.
    let other = groups[tab].other;
    assert_eq!(
        decide(&groups, None, 16 * GIB, false),
        Verdict::Blocked(tab.into(), other)
    );
    assert_eq!(
        decide(&groups, None, 16 * GIB, true),
        Verdict::Largest(WEB.into())
    );
    assert!(blocked_text(&groups, tab, other, &app()).contains("cc1plus in vte-spawn-1.scope"));
    // The system service sees the same machine and may end the build.
    let system = census(&t.kernel(), &Scope::system(false), 16 * GIB).unwrap();
    assert_eq!(system[tab].other, 5000 * KB); // only the shell
    for urgent in [false, true] {
        assert_eq!(
            decide(&system, Some(&base), 16 * GIB, urgent),
            Verdict::Culprit(tab.into())
        );
    }
    assert_eq!(system[tab].best.as_ref().unwrap().details.name, "cc1plus");
}

#[test]
fn system_service_ends_root_and_foreign_processes() {
    let t = Temp::new();
    let db = "/system.slice/database.service";
    let vm = "/machine.slice/machine-qemu.scope";
    let shell = "/user.slice/user-1000.slice/user@1000.service/session.slice/org.gnome.Shell@wayland.service";
    t.item(27001, "postgres", 2_000_000, db, 70, 0);
    t.item(27002, "qemu-system-x86", 6_000_000, vm, 0, 0);
    t.item(27003, "gnome-shell", 900_000, shell, 1000, 0);
    t.item(
        27004,
        "dockerd",
        800_000,
        "/system.slice/docker.service",
        0,
        0,
    );
    t.item(
        27005,
        "sshd",
        700_000,
        "/system.slice/sshd.service",
        0,
        -1000,
    );
    t.item(1, "systemd", 500_000, "/init.scope", 0, 0);
    let groups = census(&t.kernel(), &Scope::system(false), 16 * GIB).unwrap();
    assert_eq!((groups[db].own, groups[db].other), (2_000_000 * KB, 0));
    assert_eq!(groups[vm].own, 6_000_000 * KB);
    // Session, protected services, negative oom_score_adj and PID 1 stay off limits.
    for name in [
        shell,
        "/system.slice/docker.service",
        "/system.slice/sshd.service",
        "/init.scope",
    ] {
        assert!(groups[name].best.is_none(), "{name}");
        assert_eq!(groups[name].own, 0, "{name}");
    }
    assert_eq!(
        decide(&groups, None, 16 * GIB, false),
        Verdict::Largest(vm.into())
    );
    // If the database grows, it is hit, even though the VM is larger.
    let mut base = totals(&groups);
    base.insert(db.into(), 300_000 * KB);
    assert_eq!(
        decide(&groups, Some(&base), 16 * GIB, false),
        Verdict::Culprit(db.into())
    );
    // If the protected session itself grows, sexy-oom ends nothing.
    let mut base = totals(&groups);
    base.insert(shell.into(), 100_000 * KB);
    assert_eq!(
        decide(&groups, Some(&base), 16 * GIB, true),
        Verdict::Blocked(shell.into(), 900_000 * KB)
    );
    let text = blocked_text(&groups, shell, 900_000 * KB, &Scope::system(false));
    assert!(text.contains("is protected"), "{text}");
}

#[test]
fn mixed_group_needs_killable_majority() {
    let t = Temp::new();
    // In the same group a small own process runs next to a foreign hog.
    t.item(25001, "helper", 100_000, WORK, 1000, 0);
    t.item(25002, "hog", 4_000_000, WORK, 0, 0);
    let groups = t.census();
    let base = Totals::new();
    assert_eq!(
        decide(&groups, Some(&base), 16 * GIB, true),
        Verdict::Blocked(WORK.into(), 4_100_000 * KB)
    );
}

#[test]
fn strongest_growth_wins() {
    let t = Temp::new();
    let old = "/test/app.slice/app-old.scope";
    t.item(28001, "build", 3_000_000, WORK, 1000, 0);
    t.item(28002, "browser", 2_000_000, WEB, 1000, 0);
    t.item(28003, "game", 4_000_000, old, 1000, 0);
    let groups = t.census();
    let mut base = totals(&groups);
    base.remove(WORK);
    base.insert(WEB.into(), 500_000 * KB);
    // The largest group was already that big. The one that gained the most is hit.
    assert_eq!(
        decide(&groups, Some(&base), 16 * GIB, false),
        Verdict::Culprit(WORK.into())
    );
    assert_eq!(
        grown(&groups, &base, 2 * GIB),
        Some(Verdict::Culprit(WORK.into()))
    );
    assert_eq!(grown(&groups, &base, 4 * GIB), None);
    // If the strongest group stops growing, the next one is up.
    base.insert(WORK.into(), 3_000_000 * KB);
    assert_eq!(
        grown(&groups, &base, GIB),
        Some(Verdict::Culprit(WEB.into()))
    );
}

#[test]
fn the_build_step_of_a_container_can_be_ended() {
    // Rootless podman runs a build step in a group of its own inside app.slice. That
    // group is no unit of systemd, and it has to count as an app like a terminal tab.
    let t = Temp::new();
    let user = "/user.slice/user-1000.slice/user@1000.service";
    let step = format!("{user}/app.slice/buildah-buildah352704749");
    let service = format!("{user}/app.slice/podman.service");
    let browser = format!("{user}/app.slice/app-browser.scope");
    t.item(28001, "sh", 2_000, &step, 1000, 200);
    t.item(28002, "compile", 3_300_000, &step, 1000, 200);
    t.item(28003, "podman", 60_000, &service, 1000, 200);
    t.item(28004, "browser", 4_000_000, &browser, 1000, 200);
    let mut session = app();
    session.relative = format!("{user}/app.slice").into();
    for scope in [Scope::system(false), session] {
        let groups = census(&t.kernel(), &scope, 16 * GIB).unwrap();
        assert_eq!(groups[&step].own, 3_300_000 * KB);
        assert_eq!(groups[&step].other, 2_000 * KB); // only the shell
        assert_eq!(groups[&service].own, 60_000 * KB);
        let mut base = totals(&groups);
        base.insert(step.clone(), 300_000 * KB);
        for urgent in [false, true] {
            assert_eq!(
                decide(&groups, Some(&base), 16 * GIB, urgent),
                Verdict::Culprit(step.clone())
            );
        }
        assert_eq!(groups[&step].best.as_ref().unwrap().details.name, "compile");
    }
}
