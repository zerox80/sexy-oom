# Somebody switches between large programs that do not fit into RAM together. Every time
# the kernel moves one to zram and fetches the other back. That takes a moment, but it is
# what zram is for, and nobody may be ended for it. A soft limit on the whole app group
# makes the kernel do that far above the line.
. /vmtest/lib.sh
setup || exit 1
measure_start
as tester systemctl --user set-property --runtime app.slice MemoryHigh="$(share "${LIMIT:-45}")M"
tab tester programs python3 /vmtest/thrash.py --procs 3 --mib "$(share 20)" --fill 13 --turn 4
sleep 45
say "  $(avail_mib) of $(total_mib) MiB available, $(awk '/^pswp(in|out)/ { printf "%s %d MiB  ", $1, $2 / 256 }' /proc/vmstat)"
check "the programs were fetched back from zram again and again" awk -v least="$(share 60)" '/^pswpin/ { ok = $2 / 256 > least } END { exit !ok }' /proc/vmstat
check "nobody was ended" test "$(actions)" = 0
check "the programs still run" as tester systemctl --user is-active vte-spawn-programs.scope
as tester systemctl --user kill --signal=KILL vte-spawn-programs.scope
wait_for 5 grep -q "all gone" /run/vmtest/hog.log
measure_stop
finish
