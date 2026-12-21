//! Command line: dispatches the commands to their modules.

mod demo;
mod options;
mod run;
mod status;
#[cfg(test)]
mod tests;

use crate::control::{current_state, systemd, Mode};
use crate::metrics::Kernel;
use crate::policy::{reserve, DEFAULT_RESERVE};
use crate::termination::DEFAULT_KILL_AT;
use crate::{control, err, setup, termination, zram, Result};
use demo::demo;
use options::options;
pub use options::Options;
use run::run;
use status::status;
use std::ffi::OsString;

fn help() {
    println!(
        "sexy-oom for Linux | default target {DEFAULT_RESERVE}% available RAM
  At {DEFAULT_KILL_AT}% RAM in use the service automatically ends a suitable process.
  status                           check RAM, zram, PSI and services
  preview                          show groups and candidates, no signal
  demo                             simulate the regulation without changes
  install-system [OPTIONS]         whole machine with sudo: all users and root
  uninstall-system                 remove this installation
  install [OPTIONS] [--only-run]   your own apps only, no sudo
  uninstall                        remove this installation
  install-openrc [OPTIONS] [--system]  OpenRC service, with --system for all processes
  uninstall-openrc                 remove the OpenRC installation
  run [--sudo|--doas] -- PROGRAM [ARGUMENTS...]
  Options:  --kill-at 70..97   end a process at this percentage of RAM in use
            --reserve 5..40    reserve in percent, must be above the kill line
            --zram             set up zram swap at every start if none is active,
                               for install-system and install-openrc
  With OpenRC, --sudo and --doas are only used to switch the group."
    );
}

pub fn dispatch() -> Result<()> {
    let given: Vec<OsString> = std::env::args_os().skip(1).collect();
    let Some((action, args)) = given.split_first() else {
        return status();
    };
    let arg = |i: usize| {
        args.get(i)
            .and_then(|a| a.to_str())
            .ok_or("Argument missing")
    };
    match action.to_str() {
        Some("status") if args.is_empty() => status(),
        Some("preview") if args.is_empty() => {
            let kernel = Kernel::default();
            let root = control::uid()? == 0;
            let guard = control::Guard::alive(&kernel);
            if guard.is_some() || (root && systemd()) {
                // This is how the system service decides: across all processes on the machine.
                let kill_at = guard.map_or(DEFAULT_KILL_AT, |g| g.kill_at);
                termination::preview(&kernel, &termination::Scope::system(!root), kill_at)?;
                if !root {
                    println!("Estimated without root: the program path of other users' processes is not readable from here. Use sudo for an exact result.");
                }
                if guard.is_none() {
                    println!("The system service is not set up. This is how it would decide.");
                }
                return Ok(());
            }
            let state = current_state()?;
            let mode = state.as_ref().map_or_else(
                || if systemd() { Mode::Apps } else { Mode::OpenRc },
                |s| s.mode,
            );
            let kill_at = state.map_or(DEFAULT_KILL_AT, |s| s.kill_at);
            let group = control::group(&kernel, mode)?;
            let scope = termination::Scope::new(&kernel, mode, &group)?;
            termination::preview(&kernel, &scope, kill_at)
        }
        Some("demo") if args.is_empty() => {
            demo();
            Ok(())
        }
        Some("run") => run(args),
        Some(name @ ("install" | "install-openrc" | "install-system")) => {
            // The OpenRC service already runs as root. With --system it ends any process on the
            // machine at the kill line, not just those in its group.
            let wide = name == "install-openrc" && args.iter().any(|a| a == "--system");
            let rest: Vec<OsString> = args
                .iter()
                .filter(|a| !(wide && *a == "--system"))
                .cloned()
                .collect();
            let chosen = options(name, &rest)?;
            if name == "install-system" {
                return setup::install_system(chosen.reserve, chosen.kill_at, chosen.zram);
            }
            if name == "install" && systemd() && control::uid()? == 0 {
                return err("With sudo, install-system sets up protection for the whole machine, root included. Without sudo, install only protects your own apps.");
            }
            setup::install(chosen, wide)
        }
        Some("uninstall" | "uninstall-openrc") if args.is_empty() => {
            setup::uninstall(action == "uninstall")
        }
        Some("uninstall-system") if args.is_empty() => setup::uninstall_system(),
        Some("_serve") if args.len() == 2 && args.first().is_some_and(|a| a == "system") => {
            control::serve_system(termination::kill_at(arg(1)?)?)
        }
        Some("_serve") if (2..=4).contains(&args.len()) => {
            // Units from sexy-oom 2.1 do not pass a kill line.
            let kill_at = match args.get(2) {
                Some(_) => termination::kill_at(arg(2)?)?,
                None => DEFAULT_KILL_AT,
            };
            let wide = match args.get(3).and_then(|a| a.to_str()) {
                None | Some("group") => false,
                Some("system") => true,
                Some(_) => return err("Unknown scope, allowed are group and system"),
            };
            control::serve(Mode::parse(arg(0)?)?, reserve(arg(1)?)?, kill_at, wide)
        }
        Some("_reset") if args.len() == 1 => control::reset(Mode::parse(arg(0)?)?),
        Some(zram::COMMAND) if args.is_empty() => zram::boot(),
        Some("-V" | "--version") => {
            println!("sexy-oom {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("-h" | "--help" | "help") => {
            help();
            Ok(())
        }
        _ => err("Invalid usage. See sexy-oom --help"),
    }
}
