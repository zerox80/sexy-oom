//! The first page of a swap area, as `mkswap` writes it. The kernel checks it at swapon.

use crate::{err, Result};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

/// The kernel looks for these ten bytes at the very end of the first page.
const MAGIC: &[u8; 10] = b"SWAPSPACE2";
/// Where the three numbers of the header start: 1024 bytes are left free for a boot loader.
const VERSION_AT: usize = 1024;
const LAST_PAGE_AT: usize = 1028;
const VERSION: u32 = 1;
/// After the number of bad pages and an id comes a name of up to 16 bytes. Tools like
/// `swaplabel` and `lsblk` show it, and sexy-oom knows its own swap by it.
const NAME_AT: usize = 1052;
const NAME: &[u8; 16] = b"sexy-oom\0\0\0\0\0\0\0\0";

/// The header for an area of that many bytes. None if no swap fits in there.
pub(super) fn page(page: usize, bytes: u64) -> Option<Vec<u8>> {
    if !page.is_power_of_two() || page < 4096 {
        return None;
    }
    let pages = bytes / u64::try_from(page).ok()?;
    // The first page is the header itself. A swap needs at least a few more.
    if pages < 10 {
        return None;
    }
    let last = u32::try_from(pages - 1).unwrap_or(u32::MAX);
    let mut header = vec![0_u8; page];
    header
        .get_mut(VERSION_AT..VERSION_AT + 4)?
        .copy_from_slice(&VERSION.to_ne_bytes());
    header
        .get_mut(LAST_PAGE_AT..LAST_PAGE_AT + 4)?
        .copy_from_slice(&last.to_ne_bytes());
    header
        .get_mut(NAME_AT..NAME_AT + NAME.len())?
        .copy_from_slice(NAME);
    header.get_mut(page - MAGIC.len()..)?.copy_from_slice(MAGIC);
    Some(header)
}

/// Whether the swap on this device carries the name sexy-oom gives to its own. What is
/// in zram is gone with a restart, so such a swap was set up since the machine started.
pub(super) fn named(node: &Path) -> bool {
    let mut start = [0_u8; NAME_AT + NAME.len()];
    File::open(node)
        .and_then(|mut device| device.read_exact(&mut start))
        .is_ok()
        && start.get(NAME_AT..) == Some(NAME.as_slice())
}

/// The page size of the running kernel from a copy of /proc/self/auxv: pairs of
/// machine words, key and value. Key 6 is the page size.
pub(super) fn from_auxv(raw: &[u8]) -> Option<usize> {
    const WORD: usize = size_of::<usize>();
    const PAGE_SIZE: usize = 6;
    raw.chunks_exact(2 * WORD).find_map(|pair| {
        let (key, value) = pair.split_at(WORD);
        let key = usize::from_ne_bytes(key.try_into().ok()?);
        let value = usize::from_ne_bytes(value.try_into().ok()?);
        (key == PAGE_SIZE).then_some(value)
    })
}

pub(super) fn page_size() -> usize {
    fs::read("/proc/self/auxv")
        .ok()
        .and_then(|raw| from_auxv(&raw))
        .unwrap_or(4096)
}

/// Writes the header to the device. Its node in /dev can take a moment to appear.
pub(super) fn write(node: &Path, page_size: usize, bytes: u64) -> Result<()> {
    let Some(header) = page(page_size, bytes) else {
        return err("too small for a swap, or an unknown page size");
    };
    for _ in 0..40 {
        if node.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let mut device = OpenOptions::new().write(true).open(node)?;
    device.write_all(&header)?;
    device.sync_all()?;
    Ok(())
}
