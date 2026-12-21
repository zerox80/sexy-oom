//! The one kernel call of this module: switching the swap on.

use super::PRIORITY;
use std::ffi::{c_char, c_int, CString};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

/// `SWAP_FLAG_PREFER`: the low 15 bits of the flags carry a priority.
const PREFER: c_int = 0x8000;

#[allow(unsafe_code)]
pub(super) fn swapon(device: &Path) -> io::Result<()> {
    extern "C" {
        fn swapon(path: *const c_char, flags: c_int) -> c_int;
    }
    let path = CString::new(device.as_os_str().as_bytes())?;
    // SAFETY: swapon(path, flags) reads a string that ends with a zero byte. The
    // CString lives until after the call, and the kernel keeps no pointer to it.
    if unsafe { swapon(path.as_ptr(), PREFER | c_int::from(PRIORITY)) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
