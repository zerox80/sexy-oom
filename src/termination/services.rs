//! Find running user services and ask them to end.

use super::process::opened;
use super::syscall::{signal, Signal};
use crate::metrics::Kernel;
use std::fs::File;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::{fs, process};

/// Is this the command line of a user service? The system service does not count.
pub(super) fn user_service(cmdline: &[u8]) -> bool {
    let mut args = cmdline.split(|b| *b == 0).skip(1);
    args.next() == Some(b"_serve".as_slice()) && args.next().is_some_and(|group| group != b"system")
}

/// The program file of a process is `program`, also after it was replaced or deleted.
/// Compared as bytes, so a path that is not UTF-8 counts the same way.
pub(super) fn same_program(exe: &Path, program: &Path) -> bool {
    let program = program.as_os_str().as_bytes();
    let exe = exe.as_os_str().as_bytes();
    exe == program || exe.strip_suffix(b" (deleted)") == Some(program)
}

/// All processes except this one that run from exactly this program file.
fn running(k: &Kernel, program: &Path) -> Vec<File> {
    let mut found = Vec::new();
    let Ok(entries) = fs::read_dir(&k.proc) else {
        return found;
    };
    for entry in entries.flatten() {
        let pid = entry
            .file_name()
            .to_str()
            .and_then(|v| v.parse::<u32>().ok());
        if pid.is_none() || pid == Some(process::id()) {
            continue;
        }
        let Ok(dir) = File::open(entry.path()) else {
            continue;
        };
        if fs::read_link(opened(&dir).join("exe")).is_ok_and(|exe| same_program(&exe, program)) {
            found.push(dir);
        }
    }
    found
}

pub fn count_running(k: &Kernel, program: &Path) -> usize {
    running(k, program).len()
}

/// Before the system service is removed: ask running user services from this
/// program file to end. Their unit then takes back the soft limit and does not
/// restart them after a SIGTERM.
pub fn stop_user_services(k: &Kernel, program: &Path) -> usize {
    running(k, program)
        .iter()
        .filter(|dir| {
            fs::read(opened(dir).join("cmdline")).is_ok_and(|cmdline| user_service(&cmdline))
                && signal(dir, Signal::Term).is_ok()
        })
        .count()
}
