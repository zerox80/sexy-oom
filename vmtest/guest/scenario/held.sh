# A program that needs more than a soft limit of its own gives it. It waits for memory all
# the time, and since nothing else has anything to do, the kernel reports a machine that
# stands still. Nobody else notices, so nobody may be ended for that.
. /vmtest/lib.sh
setup || exit 1
measure_start
# A large program next to it that has only just been started: the one that grew the most.
tab tester large python3 /vmtest/thrash.py --procs 1 --mib "$(share 25)" --fill 8 --hot 0.01 --seconds 1 --log /run/vmtest/large.log
TAB_LIMIT=$(share 10) tab tester held python3 /vmtest/thrash.py --procs 2 --mib "$(share 10)" --fill 8
sleep 40
say "  $(avail_mib) of $(total_mib) MiB available"
say "  machine: $(grep full /proc/pressure/memory)"
say "  program: $(grep full "$APPS_CG/vte-spawn-held.scope/memory.pressure")"
check "less than half of RAM is available" below 50
check "the machine looks like it hangs" awk '/^full/ { split($2, a, "="); exit !(a[2] >= 50) }' /proc/pressure/memory
check "nobody was ended" test "$(actions)" = 0
check "the program at its limit still runs" as tester systemctl --user is-active vte-spawn-held.scope
check "the large one still runs" as tester systemctl --user is-active vte-spawn-large.scope
as tester systemctl --user kill --signal=KILL vte-spawn-held.scope vte-spawn-large.scope
wait_for 5 grep -q "all gone" /run/vmtest/hog.log
measure_stop
finish
