//! The service files that are created during installation.

use crate::control::Mode;

pub const SERVICE: &str = "sexy-oom.service";

pub(super) const MARKER: &str = "# Managed by sexy-oom";

pub(super) const PRIVATE_UNIT:&str="# Managed by sexy-oom\n[Unit]\nDescription=Selected programs for sexy-oom\n\n[Slice]\nMemoryAccounting=yes\n";

pub(super) const RC_UNIT: &str = include_str!("../../openrc/sexy-oom");

/// Call used in the unit of an own installation in the user directory.
pub const USER_PROGRAM: &str = "\"%h/.local/bin/sexy-oom\"";

pub const SYSTEM_BIN: &str = "/usr/local/bin/sexy-oom";

pub(super) const SYSTEM_UNIT: &str = "/etc/systemd/system/sexy-oom.service";

/// Applies to all users of the machine and starts at every login.
pub(super) const GLOBAL_UNIT: &str = "/etc/systemd/user/sexy-oom.service";

/// Unit for the user service: soft limit and desktop notices. If no system service
/// is running, it also ends processes itself at the kill line, but only its own apps.
pub fn systemd_unit(mode: Mode, reserve: u8, kill_at: u8, program: &str) -> String {
    let group = mode.name();
    format!(
        r"{MARKER}
[Unit]
Description=sexy-oom ({reserve}%% RAM reserve, ends processes from {kill_at}%%)
Wants={group}
After={group}
ConditionUser=!@system
StartLimitIntervalSec=0

[Service]
Type=notify
Slice=session.slice
MemoryAccounting=yes
ExecStart={program} _serve {group} {reserve} {kill_at}
ExecStopPost={program} _reset {group}
Restart=on-failure
RestartSec=5
RestartPreventExitStatus=2
TimeoutStartSec=40
TimeoutStopSec=30
NoNewPrivileges=yes
UMask=0077

[Install]
WantedBy=default.target
"
    )
}

/// Unit for the system service. It runs as root and ends processes of all users
/// from the kill line. Its runtime data is readable by everyone under /run/sexy-oom.
pub fn system_unit(kill_at: u8) -> String {
    format!(
        r"{MARKER}
[Unit]
Description=sexy-oom system service (ends processes from {kill_at}%% RAM in use, all users)
StartLimitIntervalSec=0

[Service]
Type=notify
ExecStart={SYSTEM_BIN} _serve system {kill_at}
RuntimeDirectory=sexy-oom
RuntimeDirectoryMode=0755
Restart=on-failure
RestartSec=2
RestartPreventExitStatus=2
TimeoutStartSec=40
TimeoutStopSec=10
OOMScoreAdjust=-900
Nice=-10
LimitMEMLOCK=infinity
NoNewPrivileges=yes
UMask=0022

[Install]
WantedBy=multi-user.target
"
    )
}
