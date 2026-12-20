# Ramwache 3.2.0 for Linux

Ramwache is a RAM guard for Linux desktops and servers with zram. It is a single Rust program without external crates and replaces tools like earlyoom.

**From 90% RAM in use, Ramwache automatically ends processes from the group that caused the shortage: as many as needed. If a group is filling RAM very fast, all of its processes that are growing are ended in one action, and that already up to one second before the line or as soon as the machine starts to stall. With the installation for the whole machine this applies to all users and to root. Unsaved data can be lost.** The installation starts the service right away, even if 90% are already reached. Save your work first. With 16 GiB of usable RAM the threshold means 1.6 GiB or less of available RAM. The line can be moved at installation with `--kill-at`.

Under systemd Ramwache consists of two parts that work together:

| Part | Runs as | Job |
| --- | --- | --- |
| System service | root | Ends processes from the line on, no matter who owns them: your own apps, other users, root, builds like `emerge`, containers, VMs. |
| User service | every logged in user | Slows the user's own apps down before that with a soft limit and brings the notices of the system service to the desktop. |

As long as the system service is running, the user service ends nothing itself. If the system service is gone, the user service takes over the ending again, but then only for the user's own apps. If you have no sudo or do not want it, you can install the user service alone.

## What happens at the kill line

1. Ramwache checks the actual values in `/proc/meminfo`. As soon as `MemAvailable × 10 ≤ MemTotal` holds, so 90% are in use, it counts all processes. Exactly 90% already counts. Nothing is rounded before the comparison. Free zram and low stall times do not prevent the action.
2. Counting is done per cgroup. On the desktop that is usually exactly one app or one terminal tab, otherwise a system service, a container or a VM. The memory of a process is `RssAnon + RssShmem + VmSwap`. Mapped files do not count, pages swapped out to zram do. That way a memory hog stays the largest one even if the kernel has already swapped most of it out.
3. First Ramwache looks for the group that has grown the most in the last three minutes or so, by at least 2% of RAM or 64 MiB. It caused the shortage. If nothing grows noticeably, it takes the largest group with processes it may end.
4. If RAM is falling so fast that what is left will not last two more seconds, or if half of the reserve is already gone, what decides first is which group is growing at this very moment. For that the service already counts all groups every half second while RAM is falling fast towards the line, keeps the censuses of the last three seconds and compares with the newest one at the line. If there is none, it counts twice, 150 milliseconds apart. If no group is growing noticeably right now, the result of step 3 stands.
5. Within the chosen group the order follows the highest score from memory and `oom_score_adj`, the way the kernel calculates it too. A browser thereby ranks its tabs before its main process by itself. The minimum size is the smaller of 32 MiB and 1% of RAM. How many processes are hit:
   - If no culprit can be made out and it is just the largest group, exactly one.
   - With a culprit, as many as it takes to cover the shortfall to the line, 1% of RAM and the growth of the next three seconds, or of the next five if RAM is falling fast.
   - If the group is growing at this moment and filling RAM that fast, all of its processes that have grown since the oldest census kept, as long as they grew at least a quarter as much as the fastest one. A new process counts in full. A hog made of many processes is gone in one action that way. In a browser with one runaway tab the rest stays. Beyond that only what is still missing to get back below the line plus 1% of RAM.
   - If the same group is back at the line within 30 seconds, the minimum number doubles. No action hits more than 128 processes.
6. Before the first signal Ramwache checks RAM and the processes again. It sends `SIGTERM` to all chosen processes and then looks 40 times per second. After two seconds `SIGKILL` follows for everything that is still running, if the line is still reached. If available RAM falls to half of the reserve before that, so 5% with the default line, `SIGKILL` comes at once. To protect against reused process IDs both signals refer to the same opened process directory.
7. After a `SIGKILL` Ramwache asks the kernel to free the memory of the process right away (`process_mrelease`, Linux 5.15 or newer). On older kernels that step is skipped without harm.
8. After an action the service measures again. At least three seconds pass between two actions, half a second at half of the reserve. For a recognized culprit there is no further limit. Only if none can be made out, there are at most eight actions within a sliding window of 60 seconds. After that Ramwache waits and says so in the log and on the desktop.

## What happens before the kill line

At the line it can be too late for a smooth desktop. Once free memory is used up, the kernel has to free pages for every allocation. A hog that takes several GiB per second outruns that, and everything that needs memory waits. On my machine this starts at around 7 GiB of available RAM, long before the line at 3 GiB, and it is where the lag in a load test comes from. That is why Ramwache does not wait for the line when it is sure about the culprit.

While RAM has been falling by at least 1% per second and the line is at most three seconds away at the highest pace of the last three seconds, Ramwache keeps a close watch: it measures at least ten times per second and counts all groups every half second.

It acts before the line in two cases. In both the fall has to be very fast: at that pace the reserve below the line would not last the two seconds of the grace period. With the default line that is 5% of RAM per second, so 1.54 GiB per second on a machine with 30.84 GiB.

| Case | Condition |
| --- | --- |
| Racing | At the pace of this very moment the line is less than one second away. |
| Stalling | RAM was falling that fast within the last three seconds, at that pace the line is at most three seconds away, and tasks had to wait for memory for at least half of the last moments. Ramwache reads that from the `some` line in `/proc/pressure/memory` over 150 milliseconds or a bit more. |

On top of that, the comparison of two censuses at least 80 milliseconds apart has to name the culprit: a group that is growing right now, by at least a quarter of the current fall and at least 32 MiB, and that Ramwache may end. In a stall the same group also has to stand for at least a quarter of the fall since the oldest census kept, so that it does not hit something that merely grows a little while the machine is busy. There is no guess before the line. If nothing is growing, or the growing group is protected, Ramwache waits for the line.

Then all processes of that group that have grown since the oldest census are ended, the same way as in step 5 above. Between two actions before the line at least three seconds pass. They never delay an action at the line.

The price: a program that allocates very fast and would have stopped by itself above the line is ended anyway. When racing, that concerns programs that would have stopped within one second of the line. In a stall it can be up to three seconds, but only while the machine is in fact stalling because of that program. Without PSI in the kernel the second case never applies.

In the log the three kinds of action start with `At 90% RAM`, `Just before 90% RAM` and `Stalling before 90% RAM`.

### Who can be hit

The system service counts every group of the machine. Within the session of a user only that user's apps count: all scopes except the login session itself, `app-*.service` and everything in `background.slice`. The desktop and the services of the session are left out.

The user service alone only sees the processes of its own user, by the same rule. With `--only-run` it is just the group `ramwache.slice`. Under OpenRC the group created for it applies, for user IDs from 1000 except 65534, and with `--system` the whole machine.

Never ended are PID 1, the guard itself, processes with changing user IDs, processes with a negative `oom_score_adj` and known desktop, audio, terminal, login and system programs like `gnome-shell`, `pipewire`, `sshd`, `systemd-*`, `dbus-*`, `NetworkManager` or `dockerd`. The list of names in `src/termination/protect.rs` cannot know every setup. The main program of an app may close windows and child processes when it ends.

### If the cause cannot be ended

The system service cannot end everything either: protected programs stay, and memory in the kernel, in tmpfs files or on the graphics card belongs to no process that could be ended. The OOM killer of the kernel therefore remains the last resort.

So that no uninvolved program has to pay for that:

- If the group that has grown the most cannot be ended, or mostly cannot, Ramwache ends nothing. That also holds at half of the reserve.
- If nothing grows noticeably, but one group holds more memory that cannot be ended than the largest group that can be ended holds in total, Ramwache waits until half of the reserve. Only then it ends one process from the largest group that can be ended, as a last resort.

In both cases there is a line in the log and a desktop notice with the name of the consumer, once per shortage. The notice goes through `busctl` and the session bus. The system service stores its notices in `/run/ramwache/notice`, the user services show them. Under OpenRC there is only the log.

**Important:** Ramwache is meant to be the only guard. `systemd-oomd`, earlyoom and the kernel can act independently of it. If earlyoom runs next to it with an earlier threshold, earlyoom always acts first and picks by its own rules. The reserve is a target. A freeze cannot be ruled out.

## 1. Try it

You need Linux, Rust 1.80 or newer with Cargo and a native linker. There are no external crates to download.

```bash
cargo build --release --locked
```

```bash
cp target/release/ramwache .
```

The release archive already contains `ramwache` as a statically linked file for Linux on x86-64. With it you need neither Rust nor anything else to run it. The commands below use `./ramwache` in both cases.

```bash
./ramwache status
```

```bash
./ramwache demo
```

```bash
./ramwache preview
```

None of the three sends a signal. Before the installation the message "not set up" is normal. The simulation creates no artificial memory load. `preview` shows the largest groups, how much of each can be ended and which process would be hit now. If the system service is running, it shows that service's view of the whole machine. Without root this is an estimate, because the program path of other users' processes cannot be read from there. `sudo ramwache preview` is exact. The preview has no history, so it knows no growth.

The service needs cgroup v2 with the memory controller under `/sys/fs/cgroup` and the Linux call `pidfd_send_signal` (Linux 5.1 or newer). The installation checks both.

If an older Ramwache is installed, remove it first, with `~/.local/bin/ramwache uninstall` under systemd or `sudo /usr/local/bin/ramwache uninstall-openrc` under OpenRC. An existing installation is not overwritten. Versions before 3.0 do not know the system service and would end processes a second time next to it. From an installation for the whole machine you switch with `sudo /usr/local/bin/ramwache uninstall-system` and then `sudo ./ramwache install-system`.

## 2. Choose the right service

| System | Installation in the project folder | What is covered? |
| --- | --- | --- |
| systemd, whole machine | `sudo ./ramwache install-system` | All processes of all users and of root. A soft limit for the apps of every user. |
| systemd, just me | `./ramwache install` | Your programs and user services in `app.slice` |
| OpenRC | `sudo ./ramwache install-openrc` | Only programs started with `ramwache run`, in `ramwache.apps` |
| OpenRC, whole machine | `sudo ./ramwache install-openrc --system` | Soft limit as above, ending applies to all processes |

All installations know two options.

| Option | Meaning | Default |
| --- | --- | --- |
| `--kill-at 70..97` | Processes are ended from this percentage of RAM in use | 90 |
| `--reserve 5..40` | Reserve of available RAM that the soft limit is meant to keep | 15 |

The reserve has to be above the kill line, so at least 11 with `--kill-at 90`. Otherwise the soft limit would only take effect when processes are already being ended. If you only give `--kill-at`, the reserve moves up by itself where needed.

### systemd, whole machine

This requires systemd 247 or newer.

```bash
sudo ./ramwache install-system
```

```bash
ramwache status
```

```bash
sudo ramwache preview
```

The installation creates three files and starts everything right away:

| File | Purpose |
| --- | --- |
| `/usr/local/bin/ramwache` | the program |
| `/etc/systemd/system/ramwache.service` | the system service, starts at boot |
| `/etc/systemd/user/ramwache.service` | the user service for everybody, starts at every login |

Whoever is logged in at that moment gets the user service right away. System accounts like the login screen and root get none, the system service is enough for them. If the start fails, the installation takes everything back.

`status` then shows both parts:

```
System-wide active | also ends processes of root and other users
User       active | soft limit and desktop notices
```

| Task | Command |
| --- | --- |
| Log of the system service | `journalctl -u ramwache -n 30` |
| Log of the user service | `journalctl --user -u ramwache -n 30` |
| Pause the system service | `sudo systemctl stop ramwache` |
| Pause the user service | `systemctl --user stop ramwache` |
| Remove | `sudo /usr/local/bin/ramwache uninstall-system` |

If you pause only the system service, the user services take over the ending for their own apps. To change the line you remove the installation and set it up again with the new options. Removing stops running user services and takes their soft limits back.

The system service keeps its runtime data readable for everybody under `/run/ramwache`. That is how the user services see that it is running. It runs with `OOMScoreAdjust=-900` and a higher priority, so that under pressure it is the last one in line.

### systemd, just your own user

This requires systemd 247 or newer, an active user manager and a memory controller delegated to the session. Start the installation without sudo in a terminal of your session.

```bash
./ramwache install
```

```bash
~/.local/bin/ramwache status
```

```bash
systemctl --user status app.slice
```

The service starts right away and at login. The last command shows which apps your desktop actually puts into that group. The soft limit applies to these apps together. Terminals and editors can be among them. The session and the guard run in `session.slice` and stay outside. **In this form Ramwache only ends your own apps.** A build through `sudo`, a container of root or another user are not touched, that is what the system service is for.

If you only want to control certain programs, choose `./ramwache install --only-run` instead. That also makes sense if the app group already has a limit of its own. The following test shows the change of group.

```bash
~/.local/bin/ramwache run -- cat /proc/self/cgroup
```

With `--only-run` the output should contain `ramwache.slice`, otherwise `app.slice`. After that replace `cat /proc/self/cgroup` with your program. `run` uses `systemd-run`. For arguments with a dollar sign it needs systemd 254 or newer.

| Task | Command |
| --- | --- |
| Read the log | `journalctl --user -u ramwache.service -n 30` |
| Pause | `systemctl --user stop ramwache.service` |
| Continue | `systemctl --user start ramwache.service` |
| Remove | `~/.local/bin/ramwache uninstall` |

Program and unit are in `~/.local/bin` and `$XDG_CONFIG_HOME/systemd/user`, by default `~/.config/systemd/user`. A unit of your own there takes precedence over the unit for everybody from the installation for the whole machine.

### What holds for both systemd forms

All changes to `MemoryHigh` are made with `systemctl --user --runtime`. On stop the service resets its own limit to `infinity`. This runtime setting can stay until the end of the session or the next reboot.

If a service ends with an error, systemd restarts it, the user service after five and the system service after two seconds, without giving up after a few attempts. Only if it already fails while setting up it stays off, because a restart would not change that. The guard keeps its own pages in RAM with `mlockall`, so that it is not swapped out itself under pressure. If the limit for that is too low, there is a note in the log and it runs without.

### OpenRC

The OpenRC service runs with administrator rights. Its soft limit only controls the group meant for it, `/sys/fs/cgroup/ramwache.apps`. All programs on the machine that were started this way share its budget. The service needs `openrc-run` and `supervise-daemon`. Check these two lines first.

```bash
cat /sys/fs/cgroup/cgroup.controllers
```

```bash
cat /sys/fs/cgroup/cgroup.subtree_control
```

If the first output does not contain `memory`, check the kernel configuration and the cgroup v2 setup. If `memory` is only missing in the second output, you can add the line `ramwache_enable_memory=yes` to `/etc/conf.d/ramwache`. That explicitly allows the service to enable the memory controller for subgroups of the root. This change affects the whole hierarchy. On stop the controller stays enabled for other groups. Without that permission the installation aborts in this case.

```bash
sudo ./ramwache install-openrc
```

```bash
/usr/local/bin/ramwache status
```

```bash
/usr/local/bin/ramwache run --sudo -- cat /proc/self/cgroup
```

The test should print `0::/ramwache.apps`. The installation sets up the autostart in the runlevel `default`. The group is empty at first. Start large programs on purpose, for example with `/usr/local/bin/ramwache run --sudo -- make -j4` in the project directory.

With `sudo ./ramwache install-openrc --system` the service ends processes from all of the machine instead of just the group. Without a group per app that comes down to the largest unprotected process. Later you switch this on with `ramwache_scope=system` in `/etc/conf.d/ramwache`.

The program itself is started as a normal user. `--sudo`, or `--doas` as an alternative, only serves to write its own process ID into the fixed group through `/usr/bin/tee`. The helper may ask for your password in the terminal. Do not grant blanket passwordless rights for `tee`. With enough cgroup delegation you can also use `run -- PROGRAM`. Programs that are already running are not moved. A new window of an app that is already running can stay outside the group.

| Task | Command |
| --- | --- |
| Status | `sudo rc-service ramwache status` |
| Pause | `sudo rc-service ramwache stop` |
| Continue | `sudo rc-service ramwache start` |
| Remove | `sudo /usr/local/bin/ramwache uninstall-openrc` |

The program is at `/usr/local/bin/ramwache`, the init script at `/etc/init.d/ramwache`. Your own settings under `/etc/conf.d` are kept. There `ramwache_reserve=15`, `ramwache_kill_at=90` and `ramwache_scope=group` override the defaults of the installation. If the reserve is not above the kill line, the service raises it to the smallest fitting value at start and writes that to the log. A group that is still in use stays in place on stop, without the Ramwache limit. Before installing again the programs have to leave that group and the empty group has to be removed.

## 3. Check zram and the regulation

Ramwache works with zram swap that is already active. It creates no swap devices, runs no `swapoff` and changes neither the global swappiness nor the compression method. Check `swapon --show` and `zramctl` if needed. Without zram the kill line stays active too.

| System | Where to look for zram |
| --- | --- |
| Fedora | [zram-generator-defaults](https://packages.fedoraproject.org/pkgs/zram-generator/zram-generator-defaults/) |
| Arch | [zram-generator](https://archlinux.org/packages/extra/x86_64/zram-generator/) and its [configuration file](https://man.archlinux.org/man/zram-generator.conf.5) |
| Gentoo with OpenRC | [sys-block/zram-init](https://packages.gentoo.org/packages/sys-block/zram-init) and its [configuration](https://github.com/vaeth/zram-init/blob/main/openrc/conf.d/zram-init) |
| Gentoo with systemd | Check existing swap units or the configuration of the [zram-generator](https://github.com/systemd/zram-generator) |

`ramwache status` shows the available RAM, the target, the kill line, the group, its soft limit, PSI and the swap usage. For zram it tells the logical size from the RAM actually used.

- Ramwache reads `MemAvailable` and `MemTotal` every 50 to 1000 milliseconds, depending on the distance to the kill line, and every 20 while RAM is falling clearly. The interval assumes a good 1 GiB of growth per second and core, at least 6 GiB per second, and twice the pace it has just measured. While RAM is falling, it aims at the point one second before the line, and within three seconds of the line it measures at least ten times per second. As long as the system service does the ending, the user service stays at ten measurements per second at most. The zram capacity is not added to the physical RAM.
- Above the target the group may grow by about the available difference. The first soft limit is at least at the current usage. When memory is short it is not raised along with a growing program all the time. It does not follow a group downwards either that the kernel is squeezing right now, but stays where it was when the reserve was undercut. It tightens every three seconds at the earliest, it may open after one.
- With the default reserve of 15% the soft limit takes effect from 85% in use, so before processes are ended from 90%. The kernel then slows the group down and swaps its pages out to zram. In the load test that throttled a hog from a good 3 to around 0.5 GiB per second.
- If the reserve is undercut, Ramwache can additionally reclaim memory after two seconds when the zram is suitable. At the kill line the choice of processes comes first. A single step is limited to the shortfall to the reserve, 0.5% of RAM and 64 MiB. At least two seconds pass between requests. After three attempts with little effect the extra function pauses for 30 seconds.
- This extra function needs a writable `memory.reclaim` and usable PSI values of the system and the group. From 10% `some` or 2% `full` in the ten second average the request is skipped. The soft limit stays active.
- All swap devices with the highest priority have to be zram devices. Each needs less than 90% usage and room for two steps, also with a zram RAM limit set. From 32 MiB of original data on, the ratio of original data to RAM used has to be at least 1.2. The readable swap limits of the group and its parents are checked as well.
- For single requests Ramwache uses `swappiness=133` where possible. Older kernels can fall back to their own weighting. The kernel decides which pages are freed and what is actually swapped. A request is no guaranteed gain of memory.

Try not to change the limit of the group in parallel while the service is running. Ramwache does not take over an existing finite limit and leaves changes by others in place once it sees them. The service keeps running in that case: only the soft regulation pauses, the ending at the line stays active, and every 30 seconds it checks whether the limit is free again. `status` then shows "active, soft limit paused". Ramwache remembers its last own setting in `ramwache-rs.state` in the personal runtime directory, or under `/run` for OpenRC.

## Source code and tests

You need Rust 1.80 or newer, Cargo and a native linker. The project uses no external Rust packages. I built the x86-64 file in the release archive on Gentoo with Rust 1.100.1 for `x86_64-unknown-linux-gnu`, statically linked against glibc.

```bash
cargo test --locked --offline
```

```bash
cargo clippy --locked --offline --all-targets
```

The lints are in `Cargo.toml` under `[lints]` and all set to `warn`: they report, but never fail a build. Active are the Clippy groups `all`, `pedantic`, `nursery` and `cargo`, plus `unwrap_used`, `expect_used`, `panic` and `indexing_slicing`, because a guard must not crash. In the tests these four are allowed, that is in `clippy.toml`. The code passes without a single warning.

### Layout

The source is split into folders by task. Every file has one topic and stays below 230 lines or so.

| Folder or file | Content |
| --- | --- |
| `src/main.rs` | entry point and exit codes |
| `src/base.rs` | errors, reading files, showing sizes |
| `src/cli/` | command line: dispatching the commands, options, `status`, `demo`, `run` |
| `src/metrics/` | readings from `/proc` and `/sys`: RAM, PSI, swap and zram |
| `src/policy/` | pure calculation without system calls: reserve, measuring interval, plan, regulator |
| `src/control/` | the two services and everything on the running system: soft limit, change journal, calls to systemd, runtime data of the system service, notices |
| `src/termination/` | choosing and ending: limits, protection list, scope, census, pace of the fall, stall, verdict, extent of an action, signals, the watch, preview |
| `src/setup/` | installation: service files, checks, user and system installation |
| `openrc/ramwache` | init script for OpenRC |

The tests are next to the code, in `tests.rs` or a folder `tests/`. Direct kernel calls exist only in `src/termination/syscall.rs`: signals through the process directory, `mlockall` and `process_mrelease`. Everywhere else unsafe code is forbidden. The defaults of 15% reserve and 90% kill line are in `src/policy/buffer.rs` and `src/termination/limits.rs`.

The 95 tests use simulated readings, temporary files and test processes started for them. Among other things they check the exact threshold, the choice by group and growth, the number of processes per action, a group of several real processes that ends in one action, the actions before the line when racing and when stalling and the cases in which they must not happen, the measuring interval, sparing others when the cause is somebody else's, the scope of the system service including root and other users, the real signals including the immediate `SIGKILL` at critical RAM, the handover between user and system service, several swap devices, the service files and the OpenRC init script. Run them as a normal user. On machines with systemctl, creating and removing the autostart links is checked too, in an isolated directory.

### Load test

I tested 3.0.0 under real load on Gentoo with systemd 261, GNOME on Wayland, 30 GiB of RAM and 30 GiB of zram. The kill line was at 70% and the reserve at 35%, so that the running desktop keeps enough air. The user service was limited to its own group `ramwache.slice`. The hogs were Python processes.

| Case | Result |
| --- | --- |
| System and user service together, hog in the group of the user | The user service throttled from 35% available on and ended nothing itself. The system service sent `SIGTERM` at 30%, counted with 9.95 GiB. 0.3 seconds later 13.7 GiB were available again. The notice arrived on the desktop through the user service. |
| Two fast hogs outside the group of the user, both ignore `SIGTERM`, together just under 3 GiB per second | `SIGTERM` at 30%. 1.6 seconds later half of the reserve was reached, followed by `SIGKILL` at once, without waiting for the grace period. Lowest point 14.5% available. The second one got `SIGTERM` 0.2 seconds later and `SIGKILL` after two seconds. |
| User service alone, soft limit paused, hog without a pause ignores `SIGTERM` | `SIGTERM` at 30%, `SIGKILL` exactly two seconds later, lowest point 16.1%. |
| System service stopped and started again | The user service took over the ending within one second and handed it back afterwards. |
| Installing and removing for the whole machine | Files and calls are right. A failed start takes everything back. A second installation is refused. Removing stopped a running user service and took its limit back. |

In the second case earlyoom was still running next to it, with its threshold at 20% available. It ended six small processes of two desktop apps that had nothing to do with the shortage, and neither of the two hogs. That is exactly what the choice by group and growth is for.

What these tests do not show: for this table I checked the system service and the installation without real root rights, in a sealed-off environment in which the service takes itself for root, and with a stand-in for the `systemctl` of the system level. There the service may only end processes from its own environment. That it ends processes of real root and of other users is therefore only covered by the tests with rebuilt process data. Starting the user service for other users who are logged in did not run against a real system either. I did not test OpenRC under load, not `--system` there either, and not the shared group `app.slice`. Fedora and Arch are untested.

### Load test with many processes

What triggered 3.1.0 was a test that 3.0.0 did not pass. A Python script starts one process per core, 14 on my machine, and each fills RAM with random data as fast as it can, together a good 3 GiB per second. 3.0.0 ended one process per action and after eight actions did nothing for a minute, without saying so. The remaining six processes filled the RAM, the machine hung, and in the end the kernel ended two desktop apps. On the side the soft limit throttled apps that had nothing to do with the shortage.

For 3.1.0 I rebuilt the test: the same machine, a service of its own without root as above, 14 processes in a group of their own outside `app.slice`. The kill line was at 70 or 80%, which is 9.25 or 6.17 GiB available. The hogs had a safety stop of their own at 17.5% available, and a second program ran along that would have killed the group hard at 16%.

| Case | Result |
| --- | --- |
| 14 processes, together around 3.5 GiB per second, line at 80% | One action: `SIGTERM` to all 14, counted with 16.3 GiB. Lowest point 6.12 GiB available, so 50 MiB below the line. 0.2 seconds later 11.7 GiB were available again. |
| 14 processes, together around 17 GiB per second, line at 70% | One action: all 14, counted with 14.0 GiB. Lowest point 8.52 GiB, so 0.7 GiB below the line. |
| 14 processes with pauses, together around 1 GiB per second, line at 70% | Two actions: first 5 processes with 4.8 GiB, seven seconds later the other 9. Lowest point 9.07 GiB, so 0.2 GiB below the line. |

I needed the second case twice. On the first attempt the service slept too long between two measurements and only acted at 5.3 GiB, by then the safety stop of the hogs had already kicked in. The interval assumed 6 GiB per second at most. Since then it follows the measured pace and the number of cores.

After that the original script ran once more against the real installation, with root and the default line of 90%, started from a terminal tab. It stayed at one action: `SIGTERM` to all 14 processes, counted with 21.3 GiB, at a fall of 3.5 GiB per second. The lowest point measured was 3.00 GiB available, the line is at 3.08 GiB. 0.2 seconds later 8.3 GiB were available again. The kernel ended nothing, and the soft limit of the apps stayed where it was. On the way down the kernel swapped around 3 GiB of other apps out to zram. That already happens before the line through its normal memory reclaim, on this machine with `vm.swappiness` 180.

What these runs do not show: in the sealed-off environment the service can only end the test processes, other apps cannot be chosen by it at all. That others are spared is therefore only checked by the tests with rebuilt process data here. With the default line of 90% and real root there is only the one run with the original script. I did not run the cases with 17 and with 1 GiB per second there. The changed soft limit is only checked with simulated readings too.

### Load test of the actions before the line

That one run of 3.1.0 against the real installation ended well, but the desktop lagged for about a second. The kernel confirms it: during that run tasks waited for memory for 1.28 seconds in total, according to `/proc/pressure/memory`. That is what 3.2.0 is about.

I repeated the test with 3.2.0 on the same machine, again with a service of its own without root and 14 processes in their own group, this time with the default line of 90%, which is 3.08 GiB available. The safety stops were at 17.5 and 16% available, above the reserve of the real installation, which kept running next to it with 3.1.0.

| Case | Result |
| --- | --- |
| 14 processes, at first around 16 GiB per second | `Just before 90% RAM`: `SIGTERM` to all 14 at 7.37 GiB available, counted with 14.29 GiB. That was the lowest point. Tasks waited for memory for 0.09 seconds in total. |
| 14 processes, together just under 4 GiB per second, about the pace of the original script | `Just before 90% RAM`: `SIGTERM` to all 14 at 6.83 GiB available, counted with 15.07 GiB, at a fall of 3.92 GiB per second. That was the lowest point, half a second later 19.4 GiB were available again. Tasks waited for memory for 0.001 seconds in total. |
| The same once more, with 10 GiB of page cache instead of 7 | `Just before 90% RAM`: `SIGTERM` to all 14 at 6.40 GiB available, counted with 15.86 GiB, at a fall of 3.74 GiB per second. Tasks waited for memory for 0.15 seconds in total. |
| 14 processes at around 4 GiB per second that stop by themselves at 9.1 GiB available | No action. When they stopped, the line was still more than a second away. |
| 14 processes at around 2.3 GiB per second, next to 4 GiB of random data in tmpfs | No action down to the safety stop of the hogs at 5.4 GiB. RAM fell evenly and tasks waited for memory for 0.13 seconds in total, so there was no stall to react to. At that pace the racing case is only due at about 5.4 GiB, right where the safety stop was. |

In between there was a run that went wrong, and it is the reason for the second case in the table further up. With a first version that only knew the racing case, the same 14 processes at 3.3 GiB per second were not ended before the line at all. At 7.4 GiB available free memory was used up, RAM stood almost still for 0.75 seconds while the kernel was freeing pages, and with the fall slowed down like that it did not look very fast any more. The hogs ran into their own safety stop at 5.4 GiB, and tasks had waited for memory for 0.71 seconds. Whether free memory runs out before the line depends on how much of RAM the page cache holds at that moment. In the run from the table it held less, so the fall was never slowed.

What these runs do not show: the stalling case has only been checked with simulated readings so far, not under real load. I tried to provoke that stall again with the last two rows of the table, but in those runs the kernel kept up. 3.2.0 has not run against the real installation with root yet. And as before, in the sealed-off environment the service can only end the test processes.

## Changes in 3.2.0

- Ramwache acts before the kill line when a group provably fills RAM very fast: up to one second before the line at the pace of that moment, or as soon as the machine stalls on memory with the line at most three seconds away.
- When a group is filling RAM very fast, the processes that are growing are ended, not all of its large ones. What merely is large next to them stays.
- While RAM is falling fast towards the line, the service keeps the censuses of the last three seconds and measures at least ten times per second.
- While RAM is falling, the measuring interval aims at the point one second before the line.
- All messages, the help, the comments and this file are in English now.

## Changes in 3.1.0

- At the line it is no longer stubbornly one process per action, but as many as the shortage calls for. If a group fills RAM very fast, all of its large processes end in one action.
- On a fast fall what decides is which group is growing right now, not the history of the last minutes.
- The brake of eight actions per minute only applies when no culprit can be made out. If it applies, that is in the log and comes to the desktop as a notice.
- The measuring interval follows the measured pace and the number of cores, with up to 50 measurements per second. After `SIGTERM` the service looks 40 times per second instead of ten times.
- The soft limit no longer follows a group downwards that the kernel is squeezing, and it opens faster than it closes.
- For several processes the log gives number, names, total size and all PIDs.
- Lints in warn mode in `Cargo.toml`. The code passes without a warning.

## Changes in 3.0.0

- New system service: Ramwache ends processes from the line on for all users and for root, set up with `sudo ramwache install-system`.
- The user service leaves the ending to the system service, keeps the soft limit and shows its notices on the desktop. Without a system service it works as before.
- The apps of a user now include all scopes of the session, for example a terminal tab outside `app.slice` too.
- After `SIGKILL` the memory is freed at once through `process_mrelease`.
- If a service already fails while setting up, systemd no longer restarts it endlessly.
- OpenRC: `--system` for ending from all processes.
- `status` shows system and user service separately. The protection list knows more system programs.
- The source code is split into folders and small modules.

## License

MIT, see `LICENSE`.

More technical background is in the Linux documentation on [cgroup v2](https://docs.kernel.org/admin-guide/cgroup-v2.html), [PSI](https://docs.kernel.org/accounting/psi.html), [zram](https://docs.kernel.org/admin-guide/blockdev/zram.html) and [MemAvailable](https://docs.kernel.org/filesystems/proc.html).
