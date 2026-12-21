# Shared helpers for the scenarios. Source it at the top of a scenario.
BIN=/vmtest/sexy-oom
INSTALLED=/usr/local/bin/sexy-oom
# A scenario may restart the machine and go on after it. BOOT counts its boots, and
# what failed before a restart still counts afterwards.
STATE=/var/lib/vmtest
BOOT=$(cat "$STATE/boot" 2> /dev/null || echo 1)
fails=$(cat "$STATE/fails" 2> /dev/null || echo 0)
SYSTEMD=
[ -d /run/systemd/system ] && SYSTEMD=1

say() { printf '%s\n' "$*"; }

# check "what is expected" COMMAND...: the command has to succeed.
check() {
    local what=$1
    shift
    if "$@" > /dev/null 2>&1; then say "  ok    $what"; else say "  FAIL  $what"; fails=$((fails + 1)); fi
}

# refute "what is expected" COMMAND...: the command has to fail.
refute() {
    local what=$1
    shift
    if "$@" > /dev/null 2>&1; then say "  FAIL  $what"; fails=$((fails + 1)); else say "  ok    $what"; fi
}

# show COMMAND...: run it and indent what it prints.
show() { "$@" 2>&1 | sed 's/^/    | /'; }

# as USER COMMAND...: run a command inside the session of a logged-in user.
as() {
    local user=$1 id
    shift
    id=$(id -u "$user")
    # The runner is shielded from the OOM killer. What it starts for a user must not be.
    choom -n 0 -- runuser -u "$user" -- env HOME="/home/$user" XDG_RUNTIME_DIR="/run/user/$id" \
        DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/$id/bus" "$@"
}

# wait_for SECONDS COMMAND...: poll ten times per second until the command succeeds.
wait_for() {
    local tries=$(($1 * 10))
    shift
    while [ "$tries" -gt 0 ]; do
        "$@" > /dev/null 2>&1 && return 0
        sleep 0.1
        tries=$((tries - 1))
    done
    return 1
}

# restart [clean]: boot the machine again. The scenario then starts anew with BOOT one
# higher. The machine is reset at once, with "clean" systemd shuts it down the regular way.
restart() {
    echo $((BOOT + 1)) > "$STATE/boot"
    echo "$fails" > "$STATE/fails"
    : > "$STATE/restarting"
    sync
    say "### REBOOT"
    # The line above has to reach the serial port before the machine is gone.
    sleep 1
    if [ "${1:-}" = clean ] && [ -n "$SYSTEMD" ]; then systemctl reboot; else reboot -f; fi
    sleep 600
}

avail_mib() { awk '/MemAvailable/ { print int($2 / 1024) }' /proc/meminfo; }
total_mib() { awk '/MemTotal/ { print int($2 / 1024) }' /proc/meminfo; }

# zram as large as the RAM and a kernel tuned for it, like on the desktop this was built for.
zram_on() {
    modprobe zram || return 1
    zramctl /dev/zram0 --algorithm zstd --size "$(awk '/MemTotal/ { print $2 }' /proc/meminfo)KiB" > /dev/null || return 1
    mkswap -q /dev/zram0 && swapon -p 100 /dev/zram0 || return 1
    sysctl -q vm.swappiness=180 vm.watermark_boost_factor=0 vm.watermark_scale_factor=125 vm.page-cluster=0
    if [ -n "${LRU_GEN:-}" ]; then echo "$LRU_GEN" > /sys/kernel/mm/lru_gen/enabled; fi
}

# What sexy-oom has to find or to set up when it is asked for zram.
swap_count() { awk 'NR > 1' /proc/swaps | wc -l; }
zram_swaps() { awk 'NR > 1 && $1 ~ /^\/dev\/zram[0-9]+$/' /proc/swaps | wc -l; }
# zram_is DEVICE PRIORITY: that device is swap with that priority.
zram_is() { awk -v dev="$1" -v prio="$2" '$1 == dev && $5 == prio { ok = 1 } END { exit !ok }' /proc/swaps; }
# zram_as_large_as_ram DEVICE: its size is the RAM, apart from the page with the header.
zram_as_large_as_ram() {
    awk -v dev="$1" -v ram="$(awk '/MemTotal/ { print $2 }' /proc/meminfo)" \
        '$1 == dev { d = ram - $3; ok = d >= 0 && d <= 64 } END { exit !ok }' /proc/swaps
}
# named DEVICE: the swap there carries the name that sexy-oom gives to its own.
named() { [ "$(dd if="$1" bs=1 skip=1052 count=8 2> /dev/null)" = sexy-oom ]; }
vm() { cat "/proc/sys/vm/$1"; }
# tuned: the kernel values sexy-oom sets together with its zram swap.
tuned() {
    [ "$(vm swappiness)" = 180 ] && [ "$(vm page-cluster)" = 0 ] \
        && [ "$(vm watermark_boost_factor)" = 0 ] && [ "$(vm watermark_scale_factor)" = 125 ]
}
# zram_off DEVICE: take a zram swap away again, as far as the kernel lets go of it.
zram_off() {
    swapoff "$1" || return 1
    echo 1 > "/sys/block/${1#/dev/}/reset"
}

# What the app group of tester holds, by kind, and its soft limit.
APPS_CG=/sys/fs/cgroup/user.slice/user-1000.slice/user@1000.service/app.slice
apps_state() {
    awk -v cur="$(cat "$APPS_CG/memory.current")" -v swap="$(cat "$APPS_CG/memory.swap.current")" \
        -v high="$(cat "$APPS_CG/memory.high")" -v hits="$(awk '$1 == "high" { print $2 }' "$APPS_CG/memory.events")" '
        $1 ~ /^(anon|file|shmem)$/ { text = text sprintf("%s %d, ", $1, $2 / 1048576) }
        END { printf "%d MiB in use (%sswap %d), soft limit %s, throttled %d times", cur / 1048576, text,
              swap / 1048576, high == "max" ? "none" : int(high / 1048576) " MiB", hits }' "$APPS_CG/memory.stat"
}

memory_state() {
    awk '/^(MemFree|MemAvailable|Cached|SwapTotal|SwapFree):/ { printf "%s %d MiB  ", $1, $2 / 1024 }' /proc/meminfo
    echo
}

# What the system service wrote, and what the user service of tester wrote. Under
# OpenRC there is one service and it writes to a file.
guard_log() {
    if [ -n "$SYSTEMD" ]; then journalctl -u sexy-oom -o cat --no-pager "$@"; else cat /var/log/sexy-oom.log 2> /dev/null; fi
}
user_log() { journalctl _UID=1000 _SYSTEMD_USER_UNIT=sexy-oom.service -o cat --no-pager "$@"; }

# said LOG PATTERN: one of the two logs has a matching line from the last minutes.
said() { "$1" --since "-5min" | grep -qE "$2"; }

# share PERCENT: that share of all RAM in MiB.
share() { echo $(($(total_mib) * $1 / 100)); }

# below PERCENT: less than that share of RAM is available right now.
below() { [ "$(avail_mib)" -lt "$(share "$1")" ]; }

# The usual start: zram, the installation for the whole machine, the user service of tester.
setup() {
    zram_on || return 1
    "$BIN" install-system > /dev/null 2>&1 || return 1
    wait_for 10 as tester systemctl --user is-active sexy-oom
}

finish() { [ "$fails" -eq 0 ]; }

# tab USER NAME COMMAND...: start a command the way a terminal tab does, in its own scope
# inside the app group of that user. It keeps running in the background.
# TAB_LIMIT in MiB gives that scope a soft limit of its own.
tab() {
    local user=$1 name=$2
    shift 2
    as "$user" systemd-run --user --scope --quiet --collect --slice=app.slice \
        ${TAB_LIMIT:+-p MemoryHigh=${TAB_LIMIT}M} --unit="vte-spawn-$name" "$@" > /dev/null 2>&1 &
}

# preview_mib GROUP: how large the preview says that group is, in MiB.
preview_mib() {
    "$INSTALLED" preview | awk -v name="$1" \
        '$NF == name { print int($2 == "GiB" ? $1 * 1024 : $2 == "MiB" ? $1 : $1 / 1024); found = 1 }
         END { if (!found) print 0 }'
}

oom_kills() { awk '$1 == "oom_kill" { print $2 }' /proc/vmstat; }

# Give page cache to the app group of tester: a file of that many MiB, read from inside it.
cache_in_apps() {
    dd if=/dev/urandom of=/var/tmp/big bs=1M count="$1" status=none
    sync
    echo 3 > /proc/sys/vm/drop_caches
    as tester systemd-run --user --scope --quiet --collect --slice=app.slice sh -c "cat /var/tmp/big > /dev/null; cat /var/tmp/big > /dev/null"
}

# measure_start / measure_stop: the monitor, a stand-in for a desktop program and a bystander.
measure_start() {
    mkdir -p /run/vmtest
    chmod 777 /run/vmtest
    rm -f /run/vmtest/*
    kills_before=$(oom_kills)
    if [ -n "$SYSTEMD" ]; then
        tab tester desktop python3 /vmtest/lagmeter.py /run/vmtest/lag.txt 150
    else
        as tester python3 /vmtest/lagmeter.py /run/vmtest/lag.txt 150 &
    fi
    python3 /vmtest/monitor.py /run/vmtest/monitor.txt &
    monitor=$!
    sleep 2
}

measure_stop() {
    kill "$monitor"
    wait "$monitor" 2> /dev/null
    if [ -n "$SYSTEMD" ]; then
        as tester systemctl --user kill --signal=TERM vte-spawn-desktop.scope 2> /dev/null
    else
        pkill -TERM -f '^python3 /vmtest/lagmeter.py'
    fi
    wait_for 5 test -s /run/vmtest/lag.txt
    show cat /run/vmtest/monitor.txt
    show cat /run/vmtest/lag.txt
    show cat /run/vmtest/hog.log
    show guard_log --since "-5min"
    check "the desktop stand-in survived" test -s /run/vmtest/lag.txt
    check "the OOM killer of the kernel stayed out of it" test "$(oom_kills)" = "$kills_before"
}

# actions [LOG]: how often processes were ended in the last minutes.
actions() { "${1:-guard_log}" --since "-5min" | grep -c "SIGTERM to"; }
