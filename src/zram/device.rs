//! Choosing a zram device and giving it a compression method and a size.

use crate::metrics::Kernel;
use crate::{read, Result};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// The method sexy-oom asks for. It packs clearly better than the default of the kernel.
const WANTED: &str = "zstd";

/// Write a value into a file of the kernel. Nothing is created if the file is missing.
pub(super) fn put(path: &Path, value: &str) -> io::Result<()> {
    OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(path)?
        .write_all(value.as_bytes())
}

fn files(kernel: &Kernel, number: u32) -> PathBuf {
    kernel.sys.join(format!("block/zram{number}"))
}

/// The number of a device nobody uses: an existing one without a size, or a new one.
pub(super) fn free(kernel: &Kernel) -> Result<u32> {
    let mut idle: Vec<u32> = fs::read_dir(kernel.sys.join("block"))?
        .flatten()
        .filter_map(|e| {
            e.file_name()
                .to_str()?
                .strip_prefix("zram")?
                .parse::<u32>()
                .ok()
        })
        .filter(|n| read(&files(kernel, *n).join("disksize")).is_ok_and(|s| s == "0"))
        .collect();
    idle.sort_unstable();
    if let Some(first) = idle.first() {
        return Ok(*first);
    }
    // Reading this file makes the kernel create a device and answer with its number.
    let add = kernel.sys.join("class/zram-control/hot_add");
    read(&add)?.parse().map_err(|_| {
        format!(
            "Every zram device is in use and {} gave no new one",
            add.display()
        )
        .into()
    })
}

/// The method the kernel marks as chosen, like `lzo [zstd] lz4`.
pub(super) fn chosen(list: &str) -> Option<&str> {
    list.split_whitespace()
        .find_map(|name| name.strip_prefix('[')?.strip_suffix(']'))
}

pub(super) fn offers(list: &str, wanted: &str) -> bool {
    list.split_whitespace()
        .any(|name| name.trim_matches(['[', ']']) == wanted)
}

/// Sets the compression method and the size. Returns the method that is in effect.
/// The order matters: the kernel takes a method only as long as there is no size.
pub(super) fn prepare(kernel: &Kernel, number: u32, bytes: u64) -> Result<String> {
    let dir = files(kernel, number);
    let method = dir.join("comp_algorithm");
    let list = read(&method).unwrap_or_default();
    let algorithm = if offers(&list, WANTED) && put(&method, WANTED).is_ok() {
        WANTED.to_owned()
    } else {
        chosen(&list)
            .unwrap_or("the method of the kernel")
            .to_owned()
    };
    let size = dir.join("disksize");
    put(&size, &bytes.to_string()).map_err(|e| format!("{}: {e}", size.display()))?;
    Ok(algorithm)
}

/// Gives the device back: without a size it holds no memory.
pub(super) fn reset(kernel: &Kernel, number: u32) {
    let _ = put(&files(kernel, number).join("reset"), "1");
}
