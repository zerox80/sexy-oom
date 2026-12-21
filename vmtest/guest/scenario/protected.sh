# The hog carries the name of a desktop shell. Such a process is never ended, and
# nobody else may pay for it either.
. /vmtest/lib.sh
setup || exit 1
tab tester editor python3 /vmtest/holder.py "$(share 10)"
sleep 2
measure_start
ln -s "$(command -v python3)" /run/vmtest/gnome-shell
tab tester shell /run/vmtest/gnome-shell /vmtest/hog.py --procs 2 --rate "$(share 5)" --hold-below 7
check "RAM goes below the kill line" wait_for 30 below 10
sleep 6
say "  $(avail_mib) of $(total_mib) MiB available, kill line at $(share 10) MiB"
check "the log says that the largest consumer is protected" said guard_log "is protected. Other programs are spared"
check "nobody was ended" test "$(actions)" = 0
check "the protected hog still runs" as tester systemctl --user is-active vte-spawn-shell.scope
check "the program next to it still runs" as tester systemctl --user is-active vte-spawn-editor.scope
as tester systemctl --user kill --signal=KILL vte-spawn-shell.scope vte-spawn-editor.scope
wait_for 5 grep -q "all gone" /run/vmtest/hog.log
measure_stop
finish
