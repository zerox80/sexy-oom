# The original test: one hog per core, started from a terminal tab of the user.
# Settings: RATE in MiB per second and process (default: 11% of RAM per second in total),
# CACHE in MiB of page cache that the app group holds before the start,
# APPS in MiB that other programs of the user hold, SHMEM in MiB of files in tmpfs,
# CHUNK in MiB that a hog takes in one step. RATE=0 lets the hogs run at full speed.
# HELD in MiB is a soft limit on the tab of the hog: from there on the kernel holds it back.
# SETTLE in seconds lets the service run that long before the hog starts. On a real
# machine it has been running for hours and has a regular look to compare with.
. /vmtest/lib.sh
procs=$(nproc)
rate=${RATE:-$(($(total_mib) * 11 / 100 / procs))}
setup || exit 1
[ -z "${CACHE:-}" ] || cache_in_apps "$CACHE"
if [ -n "${SHMEM:-}" ]; then
    as tester systemd-run --user --scope --quiet --collect --slice=app.slice \
        dd if=/dev/urandom of=/dev/shm/ballast bs=1M count="$SHMEM" status=none
fi
if [ -n "${APPS:-}" ]; then
    tab tester browser python3 /vmtest/holder.py "$APPS"
    sleep 3
fi
say "  app group before: $(apps_state)"
say "  $(memory_state)"
say "  $procs processes at $rate MiB/s each in steps of ${CHUNK:-1} MiB, $(avail_mib) of $(total_mib) MiB available, kill line at $(($(total_mib) / 10)) MiB"
[ -z "${SETTLE:-}" ] || sleep "$SETTLE"
measure_start
TAB_LIMIT=${HELD:-} tab tester hog python3 /vmtest/hog.py --procs "$procs" --rate "$rate" --chunk "${CHUNK:-1}"
check "all hog processes are gone within 30 seconds" wait_for 30 grep -q "all gone" /run/vmtest/hog.log
sleep 1
measure_stop
say "  $(memory_state)"
say "  app group afterwards: $(apps_state)"
check "every hog process got SIGTERM" test "$(grep -c 'grower .* signal 15' /run/vmtest/hog.log)" = "$procs"
check "it took one action" test "$(actions)" = 1
finish
