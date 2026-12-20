//! The few direct kernel calls: signals via the process directory, mlockall, `process_mrelease`.

use crate::Result;
use std::ffi::c_long;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;

/// Numbers of the kernel calls. They are the same on all targets named below.
const PIDFD_SEND_SIGNAL: c_long = 424;
const PIDFD_OPEN: c_long = 434;
const PROCESS_MRELEASE: c_long = 448;
/// No flags, or an argument the respective call does not use.
const NONE: c_long = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Signal {
    Check,
    Term,
    Kill,
}

// The Linux ABIs of these targets use number 424 for pidfd_send_signal.
// The arguments are only whole register values or a null pointer. The opened
// /proc/PID directory is a valid descriptor bound to exactly this process.
// The kernel gets neither a PID string nor a process group.
#[cfg(not(all(
    target_os = "linux",
    any(
        target_arch = "x86_64",
        target_arch = "x86",
        target_arch = "aarch64",
        target_arch = "arm",
        target_arch = "riscv64",
        target_arch = "powerpc64",
        target_arch = "s390x"
    )
)))]
compile_error!("For this target the Linux syscall number must be checked first.");
#[allow(unsafe_code)]
pub(super) fn signal(directory: &File, kind: Signal) -> io::Result<()> {
    extern "C" {
        fn syscall(number: c_long, ...) -> c_long;
    }
    let signo: c_long = match kind {
        Signal::Check => 0,
        Signal::Term => 15,
        Signal::Kill => 9,
    };
    // SAFETY: Linux pidfd_send_signal(fd, sig, NULL, 0). The File lives until
    // after the call. No memory regions of the program are passed.
    let result = unsafe {
        syscall(
            PIDFD_SEND_SIGNAL,
            c_long::from(directory.as_raw_fd()),
            signo,
            std::ptr::null::<std::ffi::c_void>(),
            NONE,
            NONE,
            NONE,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

pub fn check_support() -> Result<()> {
    signal(&File::open("/proc/self")?, Signal::Check).map_err(|e| {
        format!("Safe process signals via pidfd_send_signal are not available: {e}")
    })?;
    Ok(())
}

/// Keep the guard's currently loaded pages in RAM. Otherwise the kernel can swap
/// out exactly the program that is supposed to act under pressure.
#[allow(unsafe_code)]
pub fn pin_memory() -> io::Result<()> {
    use std::ffi::c_int;
    extern "C" {
        fn mlockall(flags: c_int) -> c_int;
    }
    // MCL_CURRENT. Memory allocated later stays unlocked, so a tight
    // RLIMIT_MEMLOCK never makes a memory request of the guard fail.
    #[cfg(target_arch = "powerpc64")]
    const CURRENT: c_int = 0x2000;
    #[cfg(not(target_arch = "powerpc64"))]
    const CURRENT: c_int = 1;
    // SAFETY: mlockall only gets a flag and does not change any memory contents.
    if unsafe { mlockall(CURRENT) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// After SIGKILL, ask the kernel to reclaim the memory right away, even if the
/// process cannot get to it itself, for example because it waits for I/O.
/// That is `process_mrelease`, Linux 5.15 and later. May fail.
#[allow(unsafe_code)]
pub(super) fn release(pid: u32, directory: &File) {
    use std::os::fd::{FromRawFd, OwnedFd};
    extern "C" {
        fn syscall(number: c_long, ...) -> c_long;
    }
    // SAFETY: pidfd_open(pid, 0) only gets numbers and returns a new descriptor or -1.
    let raw = unsafe { syscall(PIDFD_OPEN, c_long::from(pid), NONE, NONE, NONE, NONE, NONE) };
    // An error is -1 and fits into an i32 like any descriptor.
    let Some(raw) = i32::try_from(raw).ok().filter(|fd| *fd >= 0) else {
        return;
    };
    // SAFETY: The kernel just opened this descriptor for us, nobody else owns it.
    let handle = unsafe { OwnedFd::from_raw_fd(raw) };
    // As long as the opened directory still knows the process, its number has not
    // been reassigned. Then the new descriptor also means exactly that process.
    if signal(directory, Signal::Check).is_err() {
        return;
    }
    // SAFETY: process_mrelease(pidfd, 0) only gets numbers. The call acts
    // only on a process that has already received SIGKILL.
    let _ = unsafe {
        syscall(
            PROCESS_MRELEASE,
            c_long::from(handle.as_raw_fd()),
            NONE,
            NONE,
            NONE,
            NONE,
            NONE,
        )
    };
}
