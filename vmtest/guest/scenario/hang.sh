# The machine hangs far above the line: the apps need more than twice the RAM they get,
# the kernel swaps the same pages out and in all the time, and RAM is not falling any
# more. A soft limit on the whole app group keeps RAM where it is.
. /vmtest/lib.sh
setup || exit 1
measure_start
# still_for SECONDS: the share of that time in percent in which everything stood still.
still_for() {
    local before after
    before=$(awk '/^full/ { split($5, a, "="); print a[2] }' /proc/pressure/memory)
    sleep "$1"
    after=$(awk '/^full/ { split($5, a, "="); print a[2] }' /proc/pressure/memory)
    echo $(((after - before) / 10000 / $1))
}
systemd-run --quiet --collect --unit=ballast python3 /vmtest/thrash.py --procs 1 --mib "$(share 10)" --fill 5 --hot 0.01 --seconds 1 --log /run/vmtest/ballast.log
sleep 6
as tester systemctl --user set-property --runtime app.slice MemoryHigh="$(share "${LIMIT:-33}")M"
tab tester work python3 /vmtest/thrash.py --procs 3 --mib "$(share 16)" --fill 10
sleep 9
[ -z "${LOOK:-}" ] || say "  everything stands still for $(still_for 5)% of the time before the action"
check "the hang is ended within 30 seconds" wait_for 30 said guard_log "^Hanging for .* SIGTERM to python3 "
say "  app group right after it: $(apps_state)"
sleep 12
still=$(still_for 5)
say "  afterwards everything stands still for $still% of the time, $(avail_mib) of $(total_mib) MiB available"
check "the machine does not hang any more" test "$still" -lt 50
check "not everything was ended for that" as tester systemctl --user is-active vte-spawn-work.scope
check "the large program that only holds its memory still runs" systemctl is-active ballast
as tester systemctl --user kill --signal=KILL vte-spawn-work.scope
wait_for 5 grep -q "all gone" /run/vmtest/hog.log
measure_stop
check "RAM never came near the line" test "$(awk '/^lowest/ { print $2 }' /run/vmtest/monitor.txt)" -gt "$(share 15)"
finish
