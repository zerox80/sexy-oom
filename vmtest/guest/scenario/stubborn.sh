# A hog that ignores SIGTERM. It has to be killed, at the latest at critical RAM.
. /vmtest/lib.sh
procs=$(nproc)
setup || exit 1
measure_start
tab tester hog python3 /vmtest/hog.py --procs "$procs" --rate "$(($(share 11) / procs))" --ignore-term
check "all hog processes are gone within 30 seconds" wait_for 30 grep -q "all gone" /run/vmtest/hog.log
sleep 1
measure_stop
check "every hog process was killed" test "$(grep -c 'grower .* signal 9' /run/vmtest/hog.log)" = "$procs"
check "the log names the hard signal" said guard_log "SIGKILL to"
finish
