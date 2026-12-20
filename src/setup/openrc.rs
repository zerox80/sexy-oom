//! Calls to `OpenRC`.

use crate::{err, Result};
use std::path::Path;
use std::process::Command;

pub(super) fn rc(action: &str) -> Result<()> {
    let (binary, args) = match action {
        "add" | "del" => ("rc-update", vec![action, "ramwache", "default"]),
        _ => ("rc-service", vec!["ramwache", action]),
    };
    let bin = ["/sbin", "/usr/sbin", "/usr/bin"]
        .iter()
        .map(|d| Path::new(d).join(binary))
        .find(|p| p.is_file())
        .ok_or("OpenRC tools are missing")?;
    if !Command::new(bin).args(args).status()?.success() {
        return err(format!("{binary} {action} failed"));
    }
    Ok(())
}
