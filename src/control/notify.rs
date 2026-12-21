//! Ready message to systemd and notices on the desktop.

use crate::Result;
use std::env;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::{SocketAddr, UnixDatagram};
use std::process::{Command, Stdio};

pub(super) fn notify() -> Result<()> {
    let addr = env::var_os("NOTIFY_SOCKET").ok_or("Not started by systemd")?;
    let sock = UnixDatagram::unbound()?;
    if let Some(bytes) = addr.as_bytes().strip_prefix(b"@") {
        sock.send_to_addr(b"READY=1", &SocketAddr::from_abstract_name(bytes)?)?;
    } else {
        sock.send_to(b"READY=1", addr)?;
    }
    Ok(())
}

/// Short notice on the desktop. Never waits for the reply and may fail.
pub(super) fn desktop_note(text: &str) {
    let child = Command::new("/usr/bin/busctl")
        .args([
            "--user",
            "--timeout=2",
            "call",
            "org.freedesktop.Notifications",
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
            "Notify",
            "susssasa{sv}i",
            "sexy-oom",
            "0",
            "dialog-warning",
            "sexy-oom",
            text,
            "0",
            "0",
            "15000",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if let Ok(mut child) = child {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}
