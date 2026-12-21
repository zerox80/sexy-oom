//! The one kernel call of this module: taking a program off the terminal.

use std::ffi::c_int;
use std::io;
use std::os::unix::process::CommandExt;
use std::process::Command;

/// Start the program in a session of its own, without the terminal of the caller.
/// If that fails, the program does not start at all.
#[allow(unsafe_code)]
pub(super) fn detach(cmd: &mut Command) {
    extern "C" {
        fn setsid() -> c_int;
    }
    let leave = || {
        // SAFETY: setsid() takes no arguments and touches no memory of the program.
        if unsafe { setsid() } == -1 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    };
    // SAFETY: Between fork and exec only async-signal-safe calls are allowed. setsid
    // is one of them, and reading its error code allocates nothing.
    unsafe { cmd.pre_exec(leave) };
}
