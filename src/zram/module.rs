//! Loading the kernel module, if zram is not built in or loaded yet.

use crate::metrics::Kernel;
use crate::{err, Result};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

/// zram is there when the kernel shows its control files or at least one device.
fn there(kernel: &Kernel) -> bool {
    kernel.sys.join("class/zram-control").is_dir()
        || fs::read_dir(kernel.sys.join("block")).is_ok_and(|list| {
            list.flatten()
                .any(|e| e.file_name().to_string_lossy().starts_with("zram"))
        })
}

pub(super) fn load(kernel: &Kernel) -> Result<()> {
    if there(kernel) {
        return Ok(());
    }
    let modprobe = ["/sbin", "/usr/sbin", "/usr/bin", "/bin"]
        .iter()
        .map(|d| Path::new(d).join("modprobe"))
        .find(|p| p.is_file())
        .ok_or("The kernel shows no zram, and modprobe is missing to load it")?;
    let done = Command::new(modprobe).arg("zram").output()?;
    if !done.status.success() {
        // modprobe can say a lot. Its last line names the reason.
        let said = String::from_utf8_lossy(&done.stderr);
        let reason = said.lines().rev().find(|l| !l.trim().is_empty());
        return err(format!(
            "modprobe zram failed: {}",
            reason.map_or("no reason given", str::trim)
        ));
    }
    for _ in 0..40 {
        if there(kernel) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    err("The module zram is loaded, but the kernel shows no zram device")
}
