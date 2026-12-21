# A leak too slow for an action before the line: one process, 3% of RAM per second.
# The soft limit holds it back at the reserve, the line ends it.
. /vmtest/lib.sh
setup || exit 1
measure_start
tab tester leak python3 /vmtest/hog.py --procs 1 --rate "$(share 3)"
check "the leaking process is gone within two minutes" wait_for 120 grep -q "all gone" /run/vmtest/hog.log
sleep 1
measure_stop
say "  app group afterwards: $(apps_state)"
check "the leaking process got SIGTERM" grep -q "grower .* signal 15" /run/vmtest/hog.log
check "the action came at the line" said guard_log "^At 90% RAM"
refute "there was no action before the line" said guard_log "before 90% RAM"
check "it took one action" test "$(actions)" = 1
finish
