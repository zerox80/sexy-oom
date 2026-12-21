# A program that loads a lot quickly and then stops by itself, well above the line.
# Nobody may be ended for that.
. /vmtest/lib.sh
setup || exit 1
measure_start
tab tester loader python3 /vmtest/hog.py --procs 2 --rate "$(share 4)" --hold-below 35
check "the loader fills RAM down to about a third" wait_for 30 below 37
sleep 6
check "nobody was ended" test "$(actions)" = 0
check "the loader still runs" as tester systemctl --user is-active vte-spawn-loader.scope
say "  $(avail_mib) of $(total_mib) MiB available while the loader holds its memory"
as tester systemctl --user kill --signal=KILL vte-spawn-loader.scope
wait_for 5 grep -q "all gone" /run/vmtest/hog.log
measure_stop
finish
