# sexy-oom for Linux

sexy-oom is a RAM guard for Linux desktops and servers with zram. It is a single Rust program without external crates and replaces tools like earlyoom.

**From 90% RAM in use, sexy-oom automatically ends processes from the group that caused the shortage: as many as needed. If a group is filling RAM very fast, all of its processes that are growing are ended in one action, and that already up to one second before the line or as soon as the machine starts to stall. If the whole machine hangs for eight seconds because everything waits for memory, sexy-oom ends something above the line too. With the installation for the whole machine this applies to all users and to root. Unsaved data can be lost.** The installation starts the service right away, even if 90% are already reached. Save your work first. With 16 GiB of usable RAM the threshold means 1.6 GiB or less of available RAM. The line can be moved at installation with `--kill-at`.

Under systemd sexy-oom consists of two parts that work together:

| Part | Runs as | Job |
| --- | --- | --- |
| System service | root | Ends processes from the line on, no matter who owns them: your own apps, other users, root, builds like `emerge`, containers, VMs. |
| User service | every logged in user | Slows the user's own apps down before that with a soft limit and brings the notices of the system service to the desktop. |

As long as the system service is running, the user service ends nothing itself. If the system service is gone, the user service takes over the ending again, but then only for the user's own apps. If you have no sudo or do not want it, you can install the user service alone.

## What happens at the kill line

1. sexy-oom checks the actual values in `/proc/meminfo`. As soon as `MemAvailable × 10 ≤ MemTotal` holds, so 90% are in use, it counts all processes. Exactly 90% already counts. Nothing is rounded before the comparison. Free zram and low stall times do not prevent the action.
2. Counting is done per cgroup. On the desktop that is usually exactly one app or one terminal tab, otherwise a system service, a container or a VM. The memory of a process is `RssAnon + RssShmem + VmSwap`. Mapped files do not count, pages swapped out to zram do. That way a memory hog stays the largest one even if the kernel has already swapped most of it out. Memory that several processes of a group map together counts once for the group, not once per process. For that sexy-oom takes what the kernel charges to the cgroup, `anon` and `shmem` from `memory.stat` plus `memory.swap.current`, and keeps that between the largest process of the group and the sum of all of them. Where the kernel keeps no such count for a group, `RssShmem` counts once per group. A database with twelve processes on one buffer of 1 GiB is about 1 GiB large that way, not 12.
3. First sexy-oom looks for the group that has grown the most in the last three minutes or so, by at least 2% of RAM or 64 MiB. It caused the shortage. If nothing grows noticeably, it takes the largest group with processes it may end.
4. If RAM is falling so fast that what is left will not last two more seconds, or if half of the reserve is already gone, what decides first is which group is growing at this very moment. For that the service already counts all groups every half second while RAM is falling fast towards the line, keeps the censuses of the last three seconds and compares with the newest one at the line. If there is none, it counts twice, 150 milliseconds apart. If no group is growing noticeably right now, the result of step 3 stands.
5. Within the chosen group the order follows the highest score from memory and `oom_score_adj`, the way the kernel calculates it too. A browser thereby ranks its tabs before its main process by itself. The minimum size is the smaller of 32 MiB and 1% of RAM. How many processes are hit:
   - If no culprit can be made out and it is just the largest group, exactly one.
   - With a culprit, as many as it takes to cover the shortfall to the line, 1% of RAM and the growth of the next three seconds, or of the next five if RAM is falling fast. A process that shares memory with others of its group counts here with its share of what the group really holds, because the shared part does not become free with it.
   - If the group is growing at this moment and filling RAM that fast, all of its processes that have grown since the oldest census kept, as long as they grew at least a quarter as much as the fastest one. A new process counts in full. A hog made of many processes is gone in one action that way. In a browser with one runaway tab the rest stays. Beyond that only what is still missing to get back below the line plus 1% of RAM.
   - At the line and in a stall the same comparison is also made with the last regular census, the one the service takes every 30 seconds anyway, as long as that one is between 5 and 60 seconds old. A hog that the kernel is holding back grows in jerks, and the last moments alone miss some of its processes. In the first seconds after the start of the service there is no census that old yet, then its first one counts.
   - If the same group is back at the line within 30 seconds, the minimum number doubles. No action hits more than 128 processes.
6. Before the first signal sexy-oom checks RAM and the processes again. It sends `SIGTERM` to all chosen processes and then looks 40 times per second. After two seconds `SIGKILL` follows for everything that is still running, if the line is still reached. If available RAM falls to half of the reserve before that, so 5% with the default line, `SIGKILL` comes at once. To protect against reused process IDs both signals refer to the same opened process directory.
7. After a `SIGKILL` sexy-oom asks the kernel to free the memory of the process right away (`process_mrelease`, Linux 5.15 or newer). On older kernels that step is skipped without harm.
8. After an action the service measures again. At least three seconds pass between two actions, half a second at half of the reserve. For a recognized culprit there is no further limit. Only if none can be made out, there are at most eight actions within a sliding window of 60 seconds. After that sexy-oom waits and says so in the log and on the desktop.

## What happens before the kill line

At the line it can be too late for a smooth desktop. Once free memory is used up, the kernel has to free pages for every allocation. A hog that takes several GiB per second outruns that, and everything that needs memory waits. On my machine this starts at around 7 GiB of available RAM, long before the line at 3 GiB, and it is where the lag in a load test comes from. That is why sexy-oom does not wait for the line when it is sure about the culprit.

While RAM has been falling by at least 1% per second and the line is at most three seconds away at the highest pace of the last three seconds, sexy-oom keeps a close watch: it measures at least ten times per second and counts all groups every half second.

It acts before the line in two cases. In both the fall has to be very fast: at that pace the reserve below the line would not last the two seconds of the grace period. With the default line that is 5% of RAM per second, so 1.54 GiB per second on a machine with 30.84 GiB.

| Case | Condition |
| --- | --- |
| Racing | At the pace of this very moment the line is less than one second away. |
| Stalling | RAM was falling that fast within the last three seconds, at that pace the line is at most three seconds away, and tasks had to wait for memory for at least half of the last moments. sexy-oom reads that from the `some` line in `/proc/pressure/memory` over 150 milliseconds or a bit more. |

On top of that, the comparison of two censuses at least 80 milliseconds apart has to name the culprit: a group that is growing right now, by at least a quarter of the current fall and at least 32 MiB, and that sexy-oom may end. In a stall the same group also has to stand for at least a quarter of the fall since the oldest census kept, so that it does not hit something that merely grows a little while the machine is busy. There is no guess before the line. If nothing is growing, or the growing group is protected, sexy-oom waits for the line.

Then all processes of that group that have grown since the oldest census are ended, the same way as in step 5 above. In a stall the last regular census counts too. Between two actions before the line at least three seconds pass. They never delay an action at the line.

The price: a program that allocates very fast and would have stopped by itself above the line is ended anyway. When racing, that concerns programs that would have stopped within one second of the line. In a stall it can be up to three seconds, but only while the machine is in fact stalling because of that program. Without PSI in the kernel the second case never applies.

In the log the three kinds of action start with `At 90% RAM`, `Just before 90% RAM` and `Stalling before 90% RAM`.

### When the machine hangs above the line

Both cases above need RAM to fall fast. A machine can also hang without that. If the programs in use need more memory than they get, the kernel moves the same pages to zram and back all the time. Then hardly anything gets done, available RAM stays where it is, and the line may never be reached.

sexy-oom reads the `full` line in `/proc/pressure/memory` for that. It counts the time in which every task that had something to do was waiting for memory. The machine counts as hanging as long as that was at least half of the last five seconds.

| The hang has lasted for | What happens |
| --- | --- |
| less than 8 seconds | Nothing. Moving a lot to zram or fetching a large program back can stop everything for a few seconds too. |
| 8 seconds | `SIGTERM` to processes of the group that has grown the most in the last three minutes or so, the same way as in step 3 above. The ones with the highest score go first, until they add up to 5% of RAM. |
| 15 seconds | If no group has grown noticeably, one process of the largest group is ended. |

After two seconds `SIGKILL` follows if the process is still running and the machine is still hanging. Then the count starts again from zero, so the machine has at least eight seconds to recover. If the same group is hit again within 30 seconds, the minimum number of processes doubles.

In these cases sexy-oom leaves a hang alone:

- At least half of RAM is available. Then the waiting has another reason.
- A group has reached at least 90% of a limit of its own, `memory.high` or `memory.max`, and accounts for at least half of the waiting. A container that needs more than it may have waits all the time, but nobody else notices. The soft limit of sexy-oom itself does not count as such a limit.
- The group that has grown the most cannot be ended. Then there is a line in the log and a notice, once per hang.

The action starts with `Hanging for 8 s at 78% RAM` in the log. Without PSI in the kernel it does not exist.

### Who can be hit

The system service counts every group of the machine. Within the session of a user everything in `app.slice` and `background.slice` counts: started programs, terminal tabs, services of that user and groups that a program makes there itself, like the build steps of rootless podman. Outside of these two only scopes and `app-*.service` count, for example a terminal tab that a shell extension puts into `session.slice`. The session itself is left out: the desktop in `session.slice`, the login scope and the service manager of the user.

The user service alone only sees the processes of its own user, by the same rule. With `--only-run` it is just the group `sexyoom.slice`. Under OpenRC the group created for it applies, for user IDs from 1000 except 65534, and with `--system` the whole machine.

Never ended are PID 1, the guard itself, processes with changing user IDs, processes with a negative `oom_score_adj` and known desktop, audio, terminal, login and system programs like `gnome-shell`, `pipewire`, `sshd`, `systemd-*`, `dbus-*`, `NetworkManager` or `dockerd`. The list of names in `src/termination/protect.rs` cannot know every setup. The main program of an app may close windows and child processes when it ends.

### If the cause cannot be ended

The system service cannot end everything either: protected programs stay, and memory in the kernel, in tmpfs files or on the graphics card belongs to no process that could be ended. The OOM killer of the kernel therefore remains the last resort.

So that no uninvolved program has to pay for that:

- If the group that has grown the most cannot be ended, or mostly cannot, sexy-oom ends nothing. That also holds at half of the reserve.
- If nothing grows noticeably, but one group holds more memory that cannot be ended than the largest group that can be ended holds in total, sexy-oom waits until half of the reserve. Only then it ends one process from the largest group that can be ended, as a last resort.

In both cases there is a line in the log and a desktop notice with the name of the consumer, once per shortage. The notice goes through `busctl` and the session bus. The system service stores its notices in `/run/sexy-oom/notice`, the user services show them. Under OpenRC there is only the log file `/var/log/sexy-oom.log`.

**Important:** sexy-oom is meant to be the only guard. `systemd-oomd`, earlyoom and the kernel can act independently of it. If earlyoom runs next to it with an earlier threshold, earlyoom always acts first and picks by its own rules. The reserve is a target. A freeze cannot be ruled out, and against a hang above the line sexy-oom only acts after eight seconds.

## 1. Try it

You need Linux, Rust 1.80 or newer with Cargo and a native linker. There are no external crates to download.

```bash
cargo build --release --locked
```

```bash
cp target/release/sexy-oom .
```

The release archive already contains `sexy-oom` as a statically linked file for Linux on x86-64. With it you need neither Rust nor anything else to run it. The commands below use `./sexy-oom` in both cases.

```bash
./sexy-oom status
```

```bash
./sexy-oom demo
```

```bash
./sexy-oom preview
```

None of the three sends a signal. Before the installation the message "not set up" is normal. The simulation creates no artificial memory load. `preview` shows the largest groups, how much of each can be ended and which process would be hit now. If the system service is running, it shows that service's view of the whole machine. Without root this is an estimate, because the program path of other users' processes cannot be read from there. `sudo sexy-oom preview` is exact. The preview has no history, so it knows no growth.

The service needs cgroup v2 with the memory controller under `/sys/fs/cgroup` and the Linux call `pidfd_send_signal` (Linux 5.1 or newer). The installation checks both.

An existing installation is not overwritten. To update, remove it with the installed program and install the new one, for the whole machine with `sudo /usr/local/bin/sexy-oom uninstall-system` and then `sudo ./sexy-oom install-system`.

## 2. Choose the right service

The easiest way is the installer. Start it as your normal user in the source folder or next to the `sexy-oom` file of a release archive. It asks for `sudo` or `doas` itself where it needs it.

```bash
./install.sh
```

It asks step by step which of the forms below you want and with which options. It also updates an existing installation, changes its settings, pauses, removes and shows status, preview and log. In the source folder it builds the program first. An update keeps your settings, and if the new version cannot be installed, the old one is put back. The commands behind it are described below.

| System | Installation in the project folder | What is covered? |
| --- | --- | --- |
| systemd, whole machine | `sudo ./sexy-oom install-system` | All processes of all users and of root. A soft limit for the apps of every user. |
| systemd, just me | `./sexy-oom install` | Your programs and user services in `app.slice` |
| OpenRC | `sudo ./sexy-oom install-openrc` | Only programs started with `sexy-oom run`, in `sexy-oom.apps` |
| OpenRC, whole machine | `sudo ./sexy-oom install-openrc --system` | Soft limit as above, ending applies to all processes |

All installations know these options.

| Option | Meaning | Default |
| --- | --- | --- |
| `--kill-at 70..97` | Processes are ended from this percentage of RAM in use | 90 |
| `--reserve 5..40` | Reserve of available RAM that the soft limit is meant to keep | 15 |
| `--zram` | Set up zram swap if the machine has none, see section 3. Only for `install-system` and `install-openrc`, because a swap device needs root. | off |

The reserve has to be above the kill line, so at least 11 with `--kill-at 90`. Otherwise the soft limit would only take effect when processes are already being ended. If you only give `--kill-at`, the reserve moves up by itself where needed.

### systemd, whole machine

This requires systemd 247 or newer.

```bash
sudo ./sexy-oom install-system
```

```bash
sexy-oom status
```

```bash
sudo sexy-oom preview
```

If the machine has no zram swap yet, `sudo ./sexy-oom install-system --zram` sets one up as well. Section 3 says what exactly that does.

The installation creates three files and starts everything right away:

| File | Purpose |
| --- | --- |
| `/usr/local/bin/sexy-oom` | the program |
| `/etc/systemd/system/sexy-oom.service` | the system service, starts at boot |
| `/etc/systemd/user/sexy-oom.service` | the user service for everybody, starts at every login |

Whoever is logged in at that moment gets the user service right away. System accounts like the login screen and root get none, the system service is enough for them. If the start fails, the installation takes everything back.

`status` then shows both parts:

```
System-wide active | also ends processes of root and other users
User       active | soft limit and desktop notices
```

| Task | Command |
| --- | --- |
| Log of the system service | `journalctl -u sexy-oom -n 30` |
| Log of the user service | `journalctl --user -u sexy-oom -n 30` |
| Pause the system service | `sudo systemctl stop sexy-oom` |
| Pause the user service | `systemctl --user stop sexy-oom` |
| Remove | `sudo /usr/local/bin/sexy-oom uninstall-system` |

If you pause only the system service, the user services take over the ending for their own apps. To change the line you remove the installation and set it up again with the new options. Removing stops running user services and takes their soft limits back.

The system service keeps its runtime data readable for everybody under `/run/sexy-oom`. That is how the user services see that it is running. It runs with `OOMScoreAdjust=-900` and a higher priority, so that under pressure it is the last one in line.

### systemd, just your own user

This requires systemd 247 or newer, an active user manager and a memory controller delegated to the session. Start the installation without sudo in a terminal of your session.

```bash
./sexy-oom install
```

```bash
~/.local/bin/sexy-oom status
```

```bash
systemctl --user status app.slice
```

The service starts right away and at login. The last command shows which apps your desktop actually puts into that group. The soft limit applies to these apps together. Terminals and editors can be among them, and so are your own services and the build steps of rootless podman. The session and the guard run in `session.slice` and stay outside. **In this form sexy-oom only ends your own apps.** A build through `sudo`, a container of root or another user are not touched, that is what the system service is for.

If you only want to control certain programs, choose `./sexy-oom install --only-run` instead. That also makes sense if the app group already has a limit of its own. The following test shows the change of group.

```bash
~/.local/bin/sexy-oom run -- cat /proc/self/cgroup
```

With `--only-run` the output should contain `sexyoom.slice`, otherwise `app.slice`. After that replace `cat /proc/self/cgroup` with your program. `run` uses `systemd-run`. For arguments with a dollar sign it needs systemd 254 or newer.

| Task | Command |
| --- | --- |
| Read the log | `journalctl --user -u sexy-oom.service -n 30` |
| Pause | `systemctl --user stop sexy-oom.service` |
| Continue | `systemctl --user start sexy-oom.service` |
| Remove | `~/.local/bin/sexy-oom uninstall` |

Program and unit are in `~/.local/bin` and `$XDG_CONFIG_HOME/systemd/user`, by default `~/.config/systemd/user`. A unit of your own there takes precedence over the unit for everybody from the installation for the whole machine.

### What holds for both systemd forms

All changes to `MemoryHigh` are made with `systemctl --user --runtime`. On stop the service resets its own limit to `infinity`. This runtime setting can stay until the end of the session or the next reboot.

If a service ends with an error, systemd restarts it, the user service after five and the system service after two seconds, without giving up after a few attempts. Only if it already fails while setting up it stays off, because a restart would not change that. The guard keeps its own pages in RAM with `mlockall`, so that it is not swapped out itself under pressure. If the limit for that is too low, there is a note in the log and it runs without.

### OpenRC

The OpenRC service runs with administrator rights. Its soft limit only controls the group meant for it, `/sys/fs/cgroup/sexy-oom.apps`. All programs on the machine that were started this way share its budget. The service needs `openrc-run` and `supervise-daemon`. Check these two lines first.

```bash
cat /sys/fs/cgroup/cgroup.controllers
```

```bash
cat /sys/fs/cgroup/cgroup.subtree_control
```

If the first output does not contain `memory`, check the kernel configuration and the cgroup v2 setup. If `memory` is only missing in the second output, you can add the line `sexy_oom_enable_memory=yes` to `/etc/conf.d/sexy-oom`. That explicitly allows the service to enable the memory controller for subgroups of the root. This change affects the whole hierarchy. On stop the controller stays enabled for other groups. Without that permission the installation aborts in this case.

```bash
sudo ./sexy-oom install-openrc
```

```bash
/usr/local/bin/sexy-oom status
```

```bash
/usr/local/bin/sexy-oom run --sudo -- cat /proc/self/cgroup
```

The test should print `0::/sexy-oom.apps`. The installation sets up the autostart in the runlevel `default`. The group is empty at first. Start large programs on purpose, for example with `/usr/local/bin/sexy-oom run --sudo -- make -j4` in the project directory.

With `sudo ./sexy-oom install-openrc --system` the service ends processes from all of the machine instead of just the group. Without a group per app that comes down to the largest unprotected process. Later you switch this on with `sexy_oom_scope=system` in `/etc/conf.d/sexy-oom`.

With `--zram` the init script sets up zram swap before the service starts, if the machine has none. Later you switch that on or off with `sexy_oom_zram=yes` or `no` in the same file. Section 3 says what exactly it does.

The program itself is started as a normal user. `--sudo`, or `--doas` as an alternative, only serves to write its own process ID into the fixed group through `/usr/bin/tee`. The helper may ask for your password in the terminal. Do not grant blanket passwordless rights for `tee`. With enough cgroup delegation you can also use `run -- PROGRAM`. Programs that are already running are not moved. A new window of an app that is already running can stay outside the group.

| Task | Command |
| --- | --- |
| Status | `sudo rc-service sexy-oom status` |
| Read the log | `tail -n 30 /var/log/sexy-oom.log` |
| Pause | `sudo rc-service sexy-oom stop` |
| Continue | `sudo rc-service sexy-oom start` |
| Remove | `sudo /usr/local/bin/sexy-oom uninstall-openrc` |

The program is at `/usr/local/bin/sexy-oom`, the init script at `/etc/init.d/sexy-oom`. Your own settings under `/etc/conf.d` are kept. There `sexy_oom_reserve=15`, `sexy_oom_kill_at=90` and `sexy_oom_scope=group` override the defaults of the installation. If the reserve is not above the kill line, the service raises it to the smallest fitting value at start and writes that to the log. A group that is still in use stays in place on stop, without the sexy-oom limit. Before installing again the programs have to leave that group and the empty group has to be removed.

## 3. zram and the regulation

sexy-oom works with zram swap that is already active, and on a machine without one it can set it up itself. Without zram the kill line stays active too.

### A zram that is already there

sexy-oom leaves it as it is. It creates no second device, runs no `swapoff` and changes neither the global swappiness nor the compression method. That also holds with `--zram`. Check `swapon --show` and `zramctl` if needed.

| System | Where to look for zram |
| --- | --- |
| Fedora | [zram-generator-defaults](https://packages.fedoraproject.org/pkgs/zram-generator/zram-generator-defaults/) |
| Arch | [zram-generator](https://archlinux.org/packages/extra/x86_64/zram-generator/) and its [configuration file](https://man.archlinux.org/man/zram-generator.conf.5) |
| Gentoo with OpenRC | [sys-block/zram-init](https://packages.gentoo.org/packages/sys-block/zram-init) and its [configuration](https://github.com/vaeth/zram-init/blob/main/openrc/conf.d/zram-init) |
| Gentoo with systemd | Check existing swap units or the configuration of the [zram-generator](https://github.com/systemd/zram-generator) |

### Let sexy-oom set up zram

```bash
sudo ./sexy-oom install-system --zram
```

Under OpenRC it is `sudo ./sexy-oom install-openrc --zram`. The installation for just your own user refuses the option, because a swap device needs root.

With the option the service looks before every start whether a zram swap is active. If one is, no matter who set it up, nothing happens. If none is, sexy-oom sets up this:

| What | Value |
| --- | --- |
| Device | The first zram device nobody uses, or a new one. If the kernel shows no zram yet, the module is loaded with `modprobe zram`. |
| Size | As large as the RAM. That is the size of the data before compression. zram only takes RAM for what is actually stored in it. |
| Compression | `zstd` if the kernel offers it, otherwise the method the kernel has chosen itself |
| Swap | Priority 100, so it is used before a swap on disk. The swap carries the name `sexy-oom`: `swapon --show=NAME,PRIO,LABEL` and `lsblk -o NAME,FSTYPE,LABEL` show it. |
| `vm.swappiness` | 180. Kernels that take 100 at most get 100. |
| `vm.page-cluster` | 0, no read-ahead from swap |
| `vm.watermark_boost_factor` | 0 |
| `vm.watermark_scale_factor` | 125, so the kernel starts to make room earlier and in smaller steps |
| zswap | Switched off if zram is the only swap, otherwise the same pages would be compressed twice. With a swap on disk next to it zswap stays as it is. |

These are the values of my desktop, the ones all load tests in this file ran with. The kernel values are only set together with the swap, never on their own.

sexy-oom writes no file for this: no swap unit, nothing in `/etc/fstab` or `/etc/sysctl.d`. What it sets up lives until the next restart of the machine, and then the service sets it up again when it starts. The only thing on disk is one line in the service file, `ExecStartPre=-/usr/local/bin/sexy-oom _zram`, or the default `sexy_oom_zram=yes` in the init script.

- At installation the swap comes first. If it cannot be set up, for example because the kernel has no zram, nothing is installed and the reason is printed.
- At a later start the service starts either way. If the swap could not be set up, the reason is in its log, under OpenRC on the console.
- If another tool sets up zram at boot, that one wins. A swap from `zram-generator` belongs to `swap.target` and is active before any service starts. The system service also orders itself after `zramswap.service` from zram-tools, `zram-config.service`, `zram-init.service` and `zramd.service`. Under OpenRC the init script starts after `swap` and `zram-init`. If your tool sets up zram later than that under another name, leave `--zram` out.
- Removing sexy-oom does not switch the swap off, because everything in it would have to fit back into RAM at that moment. `uninstall-system` and `uninstall-openrc` say so. After the next restart of the machine the swap and the kernel values are gone.

### What status shows

`sexy-oom status` shows the available RAM, the target, the kill line, the group, its soft limit, PSI and the swap usage. Without a zram swap it names the option above. For zram it tells the logical size from the RAM actually used.

- sexy-oom reads `MemAvailable` and `MemTotal` every 50 to 1000 milliseconds, depending on the distance to the kill line, and every 20 while RAM is falling clearly. The interval assumes a good 1 GiB of growth per second and core, at least 6 GiB per second, and twice the pace it has just measured. While RAM is falling, it aims at the point one second before the line, and within three seconds of the line it measures at least ten times per second. As long as the system service does the ending, the user service stays at ten measurements per second at most. The zram capacity is not added to the physical RAM.
- Above the target the group may grow by the room that is left above the reserve: the soft limit is the current use of the group plus that room. Page cache of the group is part of its use and of available RAM at the same time, so on a machine with a lot of cache the sum reaches all of RAM. The limit is then set to all of RAM and does nothing until the reserve comes close. There is no cap at RAM minus the reserve: with one, a group full of page cache is throttled far above the reserve. The first soft limit is at least at the current usage. When memory is short it is not raised along with a growing program all the time. It does not follow a group downwards either that the kernel is squeezing right now, but stays where it was when the reserve was undercut. It tightens every three seconds at the earliest, it may open after one.
- With the default reserve of 15% the soft limit takes effect from 85% in use, so before processes are ended from 90%. The kernel then slows the group down and swaps its pages out to zram. In the load test that throttled a hog from a good 3 to around 0.5 GiB per second.
- If the reserve is undercut, sexy-oom can additionally reclaim memory after two seconds when the zram is suitable. At the kill line the choice of processes comes first. A single step is limited to the shortfall to the reserve, 0.5% of RAM and 64 MiB. At least two seconds pass between requests. After three attempts with little effect the extra function pauses for 30 seconds.
- This extra function needs a writable `memory.reclaim` and usable PSI values of the system and the group. From 10% `some` or 2% `full` in the ten second average the request is skipped. The soft limit stays active.
- All swap devices with the highest priority have to be zram devices. Each needs less than 90% usage and room for two steps, also with a zram RAM limit set. From 32 MiB of original data on, the ratio of original data to RAM used has to be at least 1.2. The readable swap limits of the group and its parents are checked as well.
- For single requests sexy-oom uses `swappiness=133` where possible. Older kernels can fall back to their own weighting. The kernel decides which pages are freed and what is actually swapped. A request is no guaranteed gain of memory.

Try not to change the limit of the group in parallel while the service is running. sexy-oom does not take over an existing finite limit and leaves changes by others in place once it sees them. The service keeps running in that case: only the soft regulation pauses, the ending at the line stays active, and every 30 seconds it checks whether the limit is free again. `status` then shows "active, soft limit paused". sexy-oom remembers its last own setting in `sexy-oom.state` in the personal runtime directory, or under `/run` for OpenRC.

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
| `src/termination/` | choosing and ending: limits, protection list, scope, census, shared memory, pace of the fall, stall and hang, groups at a limit of their own, verdict, extent of an action, signals, the watch, preview |
| `src/setup/` | installation: service files, checks, user and system installation |
| `src/zram/` | zram swap for a machine without one: choosing and sizing the device, the swap header, switching it on, kernel values |
| `openrc/sexy-oom` | init script for OpenRC |
| `vmtest/` | tests in a virtual machine with real root: building the images, the runner, the scenarios |

The unit tests are next to the code, in `tests.rs` or a folder `tests/`. Direct kernel calls exist only in `src/termination/syscall.rs`, for signals through the process directory, `mlockall` and `process_mrelease`, in `src/zram/swapon.rs` for `swapon` and in `src/control/detach.rs` for `setsid`. Everywhere else unsafe code is forbidden. The defaults of 15% reserve and 90% kill line are in `src/policy/buffer.rs` and `src/termination/limits.rs`.

The 143 tests use simulated readings, temporary files and test processes started for them. Among other things they check the exact threshold, the choice by group and growth, the number of processes per action, memory that several processes of a group share, with and without the count of the kernel, a group of several real processes that ends in one action, a hog the kernel is holding back whose processes still all go at once, which regular census that comparison goes back to, the actions before the line when racing and when stalling and the cases in which they must not happen, the action against a hang above the line and what must not be taken for one, the measuring interval, the soft limit of a group that is full of page cache, sparing others when the cause is somebody else's, the scope of the system service including root and other users, the real signals including the immediate `SIGKILL` at critical RAM, the handover between user and system service, several swap devices, the service files and the OpenRC init script. For zram they rebuild `/proc`, `/sys` and `/dev` in a temporary folder and check the size, the compression method, the swap header byte by byte, the kernel values, a device that is in use for something else, a failed start that leaves nothing behind, and that a zram swap of someone else stays exactly as it was. Run them as a normal user. On machines with systemctl, creating and removing the autostart links is checked too, in an isolated directory.

### Load test of both services

The following sections are in the order in which the tests happened, each with the build of that moment. What a test found was changed before the next one. The widest ones come last: the tests in a virtual machine, with real root on three distributions. Which of them I ran with 1.0.0 itself is said there.

I tested both services under real load on Gentoo with systemd 261, GNOME on Wayland, 30 GiB of RAM and 30 GiB of zram. The kill line was at 70% and the reserve at 35%, so that the running desktop keeps enough air. The user service was limited to a group of its own with `--only-run`. The hogs were Python processes.

| Case | Result |
| --- | --- |
| System and user service together, hog in the group of the user | The user service throttled from 35% available on and ended nothing itself. The system service sent `SIGTERM` at 30%, counted with 9.95 GiB. 0.3 seconds later 13.7 GiB were available again. The notice arrived on the desktop through the user service. |
| Two fast hogs outside the group of the user, both ignore `SIGTERM`, together just under 3 GiB per second | `SIGTERM` at 30%. 1.6 seconds later half of the reserve was reached, followed by `SIGKILL` at once, without waiting for the grace period. Lowest point 14.5% available. The second one got `SIGTERM` 0.2 seconds later and `SIGKILL` after two seconds. |
| User service alone, soft limit paused, hog without a pause ignores `SIGTERM` | `SIGTERM` at 30%, `SIGKILL` exactly two seconds later, lowest point 16.1%. |
| System service stopped and started again | The user service took over the ending within one second and handed it back afterwards. |
| Installing and removing for the whole machine | Files and calls are right. A failed start takes everything back. A second installation is refused. Removing stopped a running user service and took its limit back. |

In the second case earlyoom was still running next to it, with its threshold at 20% available. It ended six small processes of two desktop apps that had nothing to do with the shortage, and neither of the two hogs. That is exactly what the choice by group and growth is for.

What these tests did not show: for this table I checked the system service and the installation without real root rights, in a sealed-off environment in which the service takes itself for root, and with a stand-in for the `systemctl` of the system level. There the service may only end processes from its own environment. That left open whether it ends processes of real root and of other users, whether the user service starts for other users who are logged in, how the shared group `app.slice` behaves, OpenRC under load with and without `--system`, and Fedora and Arch. The tests in a virtual machine at the end cover these points.

### Load test with many processes

The next test was one that this build did not pass. A Python script starts one process per core, 14 on my machine, and each fills RAM with random data as fast as it can, together a good 3 GiB per second. The build ended one process per action and after eight actions did nothing for a minute, without saying so. The remaining six processes filled the RAM, the machine hung, and in the end the kernel ended two desktop apps. On the side the soft limit throttled apps that had nothing to do with the shortage.

Since then an action takes as many processes as the shortage calls for, and the brake of eight actions per minute only applies when no culprit can be made out. With that in I rebuilt the test: the same machine, a service of its own without root as above, 14 processes in a group of their own outside `app.slice`. The kill line was at 70 or 80%, which is 9.25 or 6.17 GiB available. The hogs had a safety stop of their own at 17.5% available, and a second program ran along that would have killed the group hard at 16%.

| Case | Result |
| --- | --- |
| 14 processes, together around 3.5 GiB per second, line at 80% | One action: `SIGTERM` to all 14, counted with 16.3 GiB. Lowest point 6.12 GiB available, so 50 MiB below the line. 0.2 seconds later 11.7 GiB were available again. |
| 14 processes, together around 17 GiB per second, line at 70% | One action: all 14, counted with 14.0 GiB. Lowest point 8.52 GiB, so 0.7 GiB below the line. |
| 14 processes with pauses, together around 1 GiB per second, line at 70% | Two actions: first 5 processes with 4.8 GiB, seven seconds later the other 9. Lowest point 9.07 GiB, so 0.2 GiB below the line. |

I needed the second case twice. On the first attempt the service slept too long between two measurements and only acted at 5.3 GiB, by then the safety stop of the hogs had already kicked in. The interval assumed 6 GiB per second at most. Since then it follows the measured pace and the number of cores.

After that the original script ran once more against the real installation, with root and the default line of 90%, started from a terminal tab. It stayed at one action: `SIGTERM` to all 14 processes, counted with 21.3 GiB, at a fall of 3.5 GiB per second. The lowest point measured was 3.00 GiB available, the line is at 3.08 GiB. 0.2 seconds later 8.3 GiB were available again. The kernel ended nothing, and the soft limit of the apps stayed where it was. On the way down the kernel swapped around 3 GiB of other apps out to zram. That already happens before the line through its normal memory reclaim, on this machine with `vm.swappiness` 180.

What these runs did not show: in the sealed-off environment the service can only end the test processes, other apps cannot be chosen by it at all. That others are spared was therefore only checked by the tests with rebuilt process data. With the default line of 90% and real root there was only the one run with the original script. I did not run the cases with 17 and with 1 GiB per second there. The changed soft limit was only checked with simulated readings too.

### Load test of the actions before the line

That one run against the real installation ended well, but the desktop lagged for about a second. The kernel confirms it: during that run tasks waited for memory for 1.28 seconds in total, according to `/proc/pressure/memory`. That is what the actions before the line are for.

I repeated the test with them on the same machine, again with a service of its own without root and 14 processes in their own group, this time with the default line of 90%, which is 3.08 GiB available. The safety stops were at 17.5 and 16% available, above the reserve of the real installation, which kept running next to it with the build from before.

| Case | Result |
| --- | --- |
| 14 processes, at first around 16 GiB per second | `Just before 90% RAM`: `SIGTERM` to all 14 at 7.37 GiB available, counted with 14.29 GiB. That was the lowest point. Tasks waited for memory for 0.09 seconds in total. |
| 14 processes, together just under 4 GiB per second, about the pace of the original script | `Just before 90% RAM`: `SIGTERM` to all 14 at 6.83 GiB available, counted with 15.07 GiB, at a fall of 3.92 GiB per second. That was the lowest point, half a second later 19.4 GiB were available again. Tasks waited for memory for 0.001 seconds in total. |
| The same once more, with 10 GiB of page cache instead of 7 | `Just before 90% RAM`: `SIGTERM` to all 14 at 6.40 GiB available, counted with 15.86 GiB, at a fall of 3.74 GiB per second. Tasks waited for memory for 0.15 seconds in total. |
| 14 processes at around 4 GiB per second that stop by themselves at 9.1 GiB available | No action. When they stopped, the line was still more than a second away. |
| 14 processes at around 2.3 GiB per second, next to 4 GiB of random data in tmpfs | No action down to the safety stop of the hogs at 5.4 GiB. RAM fell evenly and tasks waited for memory for 0.13 seconds in total, so there was no stall to react to. At that pace the racing case is only due at about 5.4 GiB, right where the safety stop was. |

In between there was a run that went wrong, and it is the reason for the second case in the table further up. With a first version that only knew the racing case, the same 14 processes at 3.3 GiB per second were not ended before the line at all. At 7.4 GiB available free memory was used up, RAM stood almost still for 0.75 seconds while the kernel was freeing pages, and with the fall slowed down like that it did not look very fast any more. The hogs ran into their own safety stop at 5.4 GiB, and tasks had waited for memory for 0.71 seconds. Whether free memory runs out before the line depends on how much of RAM the page cache holds at that moment. In the run from the table it held less, so the fall was never slowed.

What these runs did not show: the stalling case had only been checked with simulated readings, not under real load. I tried to provoke that stall again with the last two rows of the table, but in those runs the kernel kept up. And as before, in the sealed-off environment the service can only end the test processes. The run against the real installation follows now.

### The original script against the installed service

Then the original script ran against the installed service with the actions before the line, with root, the default line of 90% and the default reserve, started from a terminal tab: 14 processes that each take 512 MiB of random data at a time, as fast as they can. Next to it a small recorder wrote down available RAM and the stall counters of the kernel several times per second. Before the start 17.54 GiB were available.

| Moment | What happened |
| --- | --- |
| after about 2.9 GiB of growth | Available RAM stands still at about 14.6 GiB for 1.8 seconds. During that time tasks wait for memory nearly all the time, `some` and `full` are close to 100%. |
| the four seconds after that | RAM falls slowly, at first by 0.75 and in the end by 2.5 GiB per second, down to 9.0 GiB. Tasks wait for memory 60 to 80% of the time. |
| 5.9 seconds after the standstill began | `Stalling before 90% RAM, 8.61 GiB available, was falling by 2.49 GiB/s`: `SIGTERM` to 11 of the 14 processes, counted with 12.91 GiB. After that 19.48 GiB are available. |
| 3.3 seconds later | The three processes that were left have filled RAM at about 5 GiB per second, this time without a stall. `Just before 90% RAM, 7.49 GiB available, falling by 4.50 GiB/s`: `SIGTERM` to these 3, counted with 16.62 GiB. After that 23.95 GiB are available. |

The kernel ended nothing, and the lowest point was 7.49 GiB, far above the line at 3.08 GiB. But tasks waited for memory for 4.68 seconds in total, and for 3.98 of them everything waited at once. That is a desktop that hangs for seconds, and it is worse than the 1.28 seconds of the run before. Two things went wrong, and both are fixed.

**The standstill was the soft limit, not a lack of memory.** Before the start the group `app.slice` held about 23.3 GiB, and at least 10 GiB of that were page cache: files the apps had read, which the kernel can drop at any time. Such pages count as use of the group and as available RAM at the same time. The soft limit was the use of the group plus the room above the reserve, but never more than RAM minus the reserve, which is 26.22 GiB here. With that much cache in the group this cap was only 2.9 GiB away, while 47% of RAM were still available. The hog ran into it at full speed. From there on the kernel held back the whole group, the desktop apps in it included, and swapped their pages out: 3.27 GiB of the group were in swap afterwards. Now the limit is the use of the group plus the room above the reserve and nothing else, with all of RAM as the only cap.

**The first action missed three processes.** The service had only begun to count the groups half a second before it acted. In such a short time three of the 14 processes had hardly grown, because the kernel was holding the group back and let them run in turns. They did not reach a quarter of the growth of the fastest one, so they stayed, and it took a second action to end them. Now the comparison is also made with the last regular census, which is up to a minute old. Against that one all 14 have grown.

### Tests in a virtual machine

The folder `vmtest/` tests the real thing: the installed service with real root, a real systemd or OpenRC, several users and real memory pressure, in a machine that may hang or lose processes without harm. A container alone is not enough for that, because it shares the memory of the host.

| Script | What it does |
| --- | --- |
| `vmtest/build-image.sh fedora` | Builds the root file system from the official container image with rootless podman and turns it into an ext4 image. `arch` and `alpine` work the same way. |
| `vmtest/run.sh fedora nuke-tab` | Boots that image with QEMU and KVM and the kernel of the host, by default with 6 GiB of RAM and 6 cores. The scenarios and the binary reach the machine on a second disk, and what it writes to its serial line is printed. Every run starts from the untouched image. A scenario can restart its machine: then the same disk boots again and the scenario goes on where it was. |
| `vmtest/all.sh fedora` | Runs every scenario in a machine of its own and prints one line per result. On `alpine` these are the three scenarios for OpenRC. |

Nothing of this needs root on the host. It needs QEMU with KVM, podman, `mkfs.ext4` and a statically linked build of the program:

```bash
RUSTFLAGS='-C target-feature=+crt-static' cargo build --release --locked --target x86_64-unknown-linux-gnu
```

Inside the machine there is zram as large as the RAM with the kernel settings of my desktop, set up by the test itself with `zramctl`, `mkswap` and `swapon`. Only in the two zram scenarios further down sexy-oom has to do that. There is a user `tester` with a running user manager and a second user `other`. A scenario starts its hog the way it would start on a desktop: in a scope of its own inside `app.slice` like a terminal tab does, as a system service of root, or as the other user. Next to it runs a stand-in for a desktop program in `app.slice`. It holds 150 MiB, touches them all the time, wakes up every 10 milliseconds and writes down how late each wake-up came. Every run also records the lowest point of available RAM, for how long tasks waited for memory and whether the OOM killer of the kernel stepped in. The scenarios are in `vmtest/guest/scenario/`, and what can be set for one is written at the top of its file.

I ran the eleven systemd scenarios of the following table on Fedora 45 and on Arch Linux, and the OpenRC scenario on Alpine 3.25 with OpenRC 0.64.3. Each machine had kernel 7.3.9, 5.77 GiB of usable RAM and 6 cores, so the line is at 590 MiB available and the reserve at 886 MiB. All of them passed, and in none of them the OOM killer of the kernel stepped in. Where two numbers are given, the first one is Fedora and the second one Arch.

| Scenario | Result |
| --- | --- |
| `install`: setting up for the whole machine and removing it again | Both services run, the user service for the user who is logged in. `status` and `preview` work. A second installation is refused. Removing leaves no file behind, stops the user service and takes the soft limit back. |
| `nuke-tab`: six hog processes from a terminal tab of the user, together 11% of RAM per second | One action: `Just before 90% RAM`, `SIGTERM` to all six at 1.15 and 1.20 GiB available. Lowest point 1176 and 1253 MiB. Tasks never waited for memory, and the stand-in was never more than 2 ms late. |
| `nuke-root`: the same hog as a system service of root | One action, all six. Lowest point 1250 and 1241 MiB, no waiting, the stand-in at most 2 ms late. |
| `nuke-other`: the same hog, started by the second user | One action, all six. Lowest point 1246 and 1232 MiB, no waiting. |
| `stubborn`: the hog ignores `SIGTERM` | `SIGTERM` before the line as above. The hog keeps growing, and at half of the reserve `RAM critical` follows with `SIGKILL` to all six, without waiting for the grace period. Lowest point 295 and 311 MiB. Tasks waited for memory for 0.45 and 0.38 seconds in total, the stand-in was at most 5 and 3 ms late. |
| `browser`: six processes in one scope, five of them only hold memory, one runs away at 12% of RAM per second | One action that ends only the runaway process, counted with 2.68 and 2.64 GiB. The five next to it stay. |
| `slow-leak`: one process that takes 3% of RAM per second | Too slow for an action before the line. The soft limit holds the group back near the reserve, the kernel throttled it 933 and 1026 times. `At 90% RAM`: `SIGTERM` at 587 MiB available after 28 seconds. Tasks waited for memory for 0.35 and 0.33 seconds in total, the stand-in was at most 10 and 27 ms late. |
| `loader`: a program takes 8% of RAM per second and stops by itself at 35% available | Nothing is ended, the program keeps running. |
| `protected`: the hog carries the name `gnome-shell` and takes RAM down to 7% available | Nothing is ended, neither the hog nor the program next to it. The log says `91% RAM in use. Largest consumer gnome-shell in vte-spawn-shell.scope (...) is protected. Other programs are spared.` Lowest point 408 and 405 MiB, tasks waited for memory for 0.60 and 0.73 seconds in total. |
| `user-only`: installed by the user without sudo | The user service ends the own hog of the user in one action before the line. A hog of root that goes below the line is left alone, with `... cannot be ended from here. Your own apps are spared.` in the log. Removing leaves nothing behind. |
| `handover`: the system service is stopped while both run | The user service says that it takes over, ends the hog in one action before the line and hands the ending back when the system service is started again. |
| `openrc` on Alpine | `install-system` is refused, `install-openrc` sets up the service, the autostart and the soft limit on `sexy-oom.apps`. `run --sudo` and `run --doas` put a program of a user into that group. A hog of the user inside the group: one action, all six, lowest point 1227 MiB, no waiting. With `sexy_oom_scope=system` a hog of root outside the group: one action, all six, lowest point 1221 MiB. `uninstall-openrc` leaves only the settings in `/etc/conf.d` behind, and `install-openrc --system` works too. |

When the zram setup was in, I ran all of them again on the same three machines, together with its two scenarios: 12 on Fedora, 12 on Arch and 2 on Alpine. All 26 passed, and again the OOM killer of the kernel never stepped in.

| Scenario | Result |
| --- | --- |
| `zram` on Fedora and Arch, five boots of the same machine | 89 checks each, see the list below. |
| `openrc-zram` on Alpine, three boots | 54 checks. The same as the first three boots below with `install-openrc --zram`, plus zram switched on with `sexy_oom_zram=yes` in `/etc/conf.d` instead of at installation. The hog inside the group on the zram that sexy-oom had set up: one action, all six, lowest point 1240 MiB, no waiting. |

What `zram` does in its five boots:

1. The machine starts without any swap. `install --zram` as a user is refused and names the command for the whole machine. `install-system` without the option sets up no swap and leaves the kernel values alone. With `modprobe zram` blocked, `install-system --zram` refuses with the reason and installs nothing. Then, with zswap switched on by the test, `install-system --zram` sets up `/dev/zram0` with 5.77 GiB, `zstd` and priority 100, sets the four kernel values and switches zswap off. `swapon --show=NAME,LABEL` and `lsblk` show the swap under the name `sexy-oom`, and `status` finds it preferred and with headroom. A restart of the service leaves the swap alone and says so in the log. After the test has taken the swap away and blocked the module, the service still starts and logs the reason. Without the block the next start sets the swap up again. Six hogs from a terminal tab on this zram: one action, all six, lowest point 1204 and 1235 MiB, no waiting.
2. After a regular restart of the machine the service is active and has set up the swap at boot, with the same values. The shutdown before had no trouble with the swap. `uninstall-system` says that the swap stays until the next restart, and it does.
3. After that restart there is no swap, the kernel values are the ones of the kernel again and nothing of sexy-oom is left on the disk. Then the test sets up a zram by hand with other values: 2 GiB, another compression method, priority 5, swappiness 150. `install-system --zram` and a restart of the service change none of that and create no second device, and `uninstall-system` says nothing about a swap that is not its own.
4. The same swap comes up at boot as a swap unit in `swap.target`, the way `zram-generator` does it. The service finds it and leaves it alone.
5. The same swap comes from a stand-in for `zramswap.service` that takes four seconds. The service waits for it and leaves the swap alone. As a control I took the line that orders sexy-oom after that service out of the unit (`T_UNORDERED=1`): then sexy-oom took the device first and the other service failed, so the line is needed.

In this second pass three things came out differently than in the table above. In `browser` the runaway process grew at about 300 instead of 700 MiB per second, so it was not ended before the line: on Fedora `At 90% RAM` at 585 MiB available, counted with 3.39 GiB, on Arch `Stalling before 90% RAM` at 859 MiB. In `stubborn` the `SIGKILL` came with `Grace period over` instead of `RAM critical`, at a lowest point of 495 and 492 MiB. And the stand-in was up to 42 ms late in the three `nuke` scenarios and up to 163 ms in `stubborn`. The build of the first pass did the same in `browser` when I ran it again right after, so it is not the code. I assume it is my host, which had 8 GiB in swap by then and was slower at handing memory to the machine. Each of these runs still ended what it should in one action.

Two more runs are about what went wrong on my desktop with the original script. For both the machine had 8 GiB of RAM and 12 cores, and the hogs ran at full speed in steps of 64 MiB (`VMTEST_MEM=8G VMTEST_CPUS=12 T_RATE=0 T_CHUNK=64`). I ran them with a build that still has the old behaviour and with the fixed one.

| Run | Old behaviour | Fixed |
| --- | --- | --- |
| The app group holds 6 GiB of page cache before the start (`T_CACHE=6000`) | Soft limit at 6731 MiB. That is RAM minus the reserve and only 730 MiB above the use of the group, while 91% of RAM are available. The kernel throttled the group 2529 times, and tasks waited for memory for 0.14 seconds. | Soft limit at 7919 MiB, which is all of RAM. The group was not throttled once, and tasks waited for 0.007 seconds. |
| The tab of the hog has a soft limit of its own at 1.5 GiB, so that the kernel holds the hog back (`T_HELD=1500 T_SETTLE=8`), three runs each | In two of the three runs `Stalling before 90% RAM` ended only 10 of the 12 processes. The other two kept growing to 4.5 and 4.7 GiB, and it took a second action about five seconds later to end them. In the third run it happened to get all 12. | In all three runs one action ended all 12, at 4.8 to 4.9 GiB available. Three more runs with a service that had only just started, without `T_SETTLE`, went the same way. |

In both runs of the first row one action before the line ended all 12 processes. In the second row the stand-in was never more than 3 ms late: the waiting there was the hog itself, held back by its own limit.

The scenarios `shared` and `openrc-shared` are about memory that several processes share. A stand-in for a database runs as a system service: twelve processes that all map one block of 17% of RAM, which one of them has filled. For these scenarios and for everything after them the machine had 1.5 GiB of RAM and 4 cores (`VMTEST_MEM=1536M VMTEST_CPUS=4`), because my host had no room for more by then. That makes 1443 MiB usable, the line at 144 MiB available and the block 245 MiB large. I ran both with 1.0.0 and, to see what they catch, with a build that still counts every process in full. Where two numbers are given, the first one is Fedora and the second one Arch.

| Step of `shared` | Every process counted in full | 1.0.0 |
| --- | --- | --- |
| The other eleven processes map the block while a hog of a user fills RAM at 11% per second | The database goes first: `Just before 90% RAM`, `SIGTERM to 11 processes (python3, 1.04 GiB total in database.service)`, on Arch `1.07 GiB`. The hog is only ended at the line, at 143 and 139 MiB available. Tasks waited for memory for 0.26 and 0.37 seconds in total. | One action: the four hog processes, at 281 and 260 MiB available. No process of the database is ended, and tasks never waited for memory. |
| `preview` while the database is complete and an app of the user next to it holds a quarter of RAM. For the left column I left the hog out for that (`T_HOG=0`), on Fedora only | The database is listed with 2.95 GiB, twice the RAM of the machine, and `Would end now` names one of its processes. | The database is listed with 257 and 259 MiB. The kernel charges 257 and 259 MiB to it, process by process it comes to 3016 and 3037 MiB. `Would end now` names the app. |
| `/dev/shm` is filled until 8% of RAM are available | The app is ended in one action. | The same. |

The last step came out the same with both builds. I assume that by then the kernel had swapped most of the idle block out, and shared memory that is swapped out shows in no process, so the database did not look large any more. The unit tests cover that choice without swap.

`openrc-shared` does the first step on Alpine, with the scope set to the whole machine, the database in a cgroup of its own and a hog of root next to it. The kernel keeps a count for that group there too. With 1.0.0 one action ended the four hog processes at 267 MiB available, and `preview` listed the database with 258 MiB afterwards. With every process counted in full the log says `SIGTERM to 11 processes (python3, 1.27 GiB total in database)`, and then at the line, at 135 MiB available, five processes of the group the hog runs in. One of them was the stand-in for the desktop.

On my desktop counting shared memory once changed Chromium from 1.23 to 1.05 GiB in `preview`, and one census of 387 processes took about 1 ms longer.

The scenario `build-step` came from my desktop. While these tests ran, a container build of rootless podman was compiling next to them and took RAM to 93%. sexy-oom ended nothing and logged `91% RAM in use. Largest consumer compile in buildah-buildah352704749 (2.29 GiB) is protected. Other programs are spared.` Rootless podman runs a step of a build in a group that it makes itself inside `app.slice`, next to `podman.service`. I looked at one with a build that only sleeps, and it sat in `user@1000.service/app.slice/buildah-buildah2353547648`. That group is no unit of systemd, and at that point only scopes, `app-*.service` and `background.slice` counted within a session. Now everything in `app.slice` counts.

In the scenario a service of the user stands in for podman: it makes such a group and runs four hog processes in it, which fill RAM at 11% per second. After that the same hog runs as a service of the user itself. I ran it with the guard for the whole machine and with the one a user installs without sudo (`T_MODE=user`), and once on Fedora with the build from before that change.

| Step of `build-step` | Before that change, Fedora | 1.0.0 |
| --- | --- | --- |
| The step of a build in a group of its own | Nothing is ended. The log says `91% RAM in use. Largest consumer python3 in buildah-vmtest (890.8 MiB) is protected. Other programs are spared.` RAM goes down to 0 MiB available, and it is the OOM killer of the kernel that ends the hog. | One action: `Just before 90% RAM`, `SIGTERM to 4 processes (python3, 721.2 MiB total in buildah-vmtest)`, at 282 and 278 MiB available. With the guard of the user alone at 271 and 282 MiB. |
| The same hog as a service of the user | The same, with `leaky.service` in the log. Over both steps tasks waited for memory for 17.7 seconds in total, and the stand-in for the desktop stood still for up to 4.4 seconds at a time. | One action, at 308 and 254 MiB available, with the guard of the user alone at 278 and 305 MiB. In all four runs tasks never waited for memory, and the stand-in was at most 53 ms late. |

With the final build of 1.0.0 I ran everything once more in that small machine: 14 scenarios on Fedora, 14 on Arch and 3 on Alpine. All 31 passed, and the OOM killer of the kernel never stepped in. In `nuke-tab` one action ended the four hog processes at 275 and 267 MiB available, with the line at 144 MiB. In `browser` only the runaway process was ended, at 315 and 323 MiB available. Tasks waited for memory in three scenarios only, the ones where that is the point: in `protected`, where nothing may be ended, for 0.55 and 1.25 seconds in total, in `slow-leak` for 0.55 and 0.62 and in `stubborn` for 0.51 and 0.59 seconds. The stand-in for the desktop was at most 115 ms late.

A pass before that one had two things in it that were not the program. In `zram` on Arch the check for the name of the swap failed once: it asked `lsblk` right after the swap was made, and `lsblk` has the name from udev. The check waits for udev now and passed three more times on Arch. And one run was cut short from outside: the sexy-oom of my desktop ended the virtual machine while the container build from above filled RAM next to it.

Three scenarios are about a machine that hangs, or only looks like it, far above the line. In all of them a soft limit makes the kernel keep programs in less RAM than they need, so that it moves their pages to zram and back. I ran them on Fedora only, again with 1.5 GiB and 4 cores, on kernel 7.3.10.

| Scenario | Result |
| --- | --- |
| `hang`: a program of root holds 10% of RAM and barely touches it, three processes in a terminal tab hold 16% each and touch it all the time, and `app.slice` has a soft limit of 33% | Everything stood still for more than half of the time. After eight seconds `Hanging for 8 s at 80% RAM, 299.3 MiB available`, and `SIGTERM` to one of the three processes. After that everything stood still for 3 to 6% of the time. The program of root and the two other processes kept running. The build of 1.0.1 did nothing in the same setup, and the machine was still hanging 30 seconds later. |
| `held`: two processes in a tab need 20% of RAM and their tab has a soft limit of 10%. Next to it a program of 25% has just been started and does nothing | The kernel reports that everything stood still for 65% of the last ten seconds, with 446 of 1443 MiB available. Nothing is ended. As a control I ran a build without the look at limits: after eight seconds it ended the large program, which had nothing to do with the waiting. |
| `switching`: three programs of 20% each are used one after the other, four seconds each, and `app.slice` has a soft limit of 45% | 2.3 GiB came back from zram in 45 seconds, and nothing is ended. |

The runs with a slow fill also turned up a fault in the soft limit. While tasks stall below the reserve, the limit gets half a percent of RAM back. With less than 6.25 GiB that was no whole number of pages, the kernel rounded it, and the user service took its own limit for somebody else's from then on. The limit then stayed where it was although RAM was free again. With the fix the same run keeps moving the limit.

The scenario `reinstall` installs for one user right after a removal, which 1.0.2 refused with `A sexy-oom unit already exists`: systemd still had the old unit or the slice of `--only-run` in memory. I ran it on Fedora.

What these tests do not show:

- A hang without a soft limit on the apps. In the machine I could not keep one above the line that way: available RAM ran down to the line, and the cases for the line and for a fast fall acted. How often a real desktop hangs above the line I do not know.
- The freeze itself. In the machine the app group only held clean page cache, and the kernel gets rid of that almost at once. So tasks hardly waited even while the group was throttled thousands of times. On my desktop the same limit meant 1.8 seconds of standstill, because there the group also held the memory of real apps that had to be swapped out. The machine shows the cause and that it is gone, but not the lag.
- A real desktop. There is no GNOME and no graphics card in the machine, the apps are stand-ins, and it has 8 GiB of RAM at most instead of 30.
- A real database or browser. The stand-in for `shared` has one anonymous block inside one cgroup. Memory that processes of two groups share is covered by the unit tests only. The same goes for a group whose cgroup is also charged for files in a tmpfs that no process maps: there the count of the kernel says nothing about the processes, and every one of them counts in full as before.
- A group that is really growing and has processes in it that only map shared memory at that moment. Process by process sexy-oom cannot tell the two apart, so in such a group both count as growing.
- 1.0.0 in a machine of the usual size. The runs with 6 and 8 GiB of RAM were made before the counting of shared memory was in, and after that my host only had room for 1.5 GiB. So every scenario has passed with 1.0.0, but only in that small machine.
- The original script on my desktop with 1.0.0. The runs of it that I describe above were made with earlier builds.
- A real container build. In `build-step` a stand-in makes the same kind of group as rootless podman does. With the real podman I only looked where it puts a step, I did not fill RAM with one.
- OpenRC on Gentoo. I tested OpenRC on Alpine only, and systemd only in the versions that Fedora 45 and Arch ship right now.
- zram from the real packages. `zram-generator` and zram-tools were stand-ins that I wrote, which set up the same swap at the same point of the boot.
- Other kernels. Every machine ran the kernel of my host, 7.3.9, with pages of 4 KiB. The fallback to swappiness 100 for old kernels never ran, and neither did a kernel without `zstd`.
- A swap on disk next to the zram, and Fedora with SELinux in enforcing mode. Only the unit tests cover the first, nothing covers the second.

## License

MIT, see `LICENSE`.

More technical background is in the Linux documentation on [cgroup v2](https://docs.kernel.org/admin-guide/cgroup-v2.html), [PSI](https://docs.kernel.org/accounting/psi.html), [zram](https://docs.kernel.org/admin-guide/blockdev/zram.html) and [MemAvailable](https://docs.kernel.org/filesystems/proc.html).
