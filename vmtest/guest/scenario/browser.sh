# One process of a group runs away. Five more of the same group only hold memory,
# like the other tabs of a browser. Only the runaway one may go.
. /vmtest/lib.sh
setup || exit 1
measure_start
tab tester browser python3 /vmtest/hog.py --procs 1 --rate "$(share 12)" --idle 5 --idle-mib "$(share 4)"
check "the runaway process is ended" wait_for 30 grep -q "grower .* signal 15" /run/vmtest/hog.log
sleep 3
refute "the idle processes next to it were left alone" grep -q "idle .* ended" /run/vmtest/hog.log
check "it took one action" test "$(actions)" = 1
as tester systemctl --user kill --signal=KILL vte-spawn-browser.scope
wait_for 5 grep -q "all gone" /run/vmtest/hog.log
measure_stop
finish
