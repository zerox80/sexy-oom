# A hog of a second user, while the first one sits at the desktop.
. /vmtest/lib.sh
procs=$(nproc)
setup || exit 1
check "the second user has a session" wait_for 20 test -S /run/user/1001/bus
measure_start
tab other hog python3 /vmtest/hog.py --procs "$procs" --rate "$(($(share 11) / procs))"
check "all hog processes are gone within 30 seconds" wait_for 30 grep -q "all gone" /run/vmtest/hog.log
sleep 1
measure_stop
check "every hog process of the other user got SIGTERM" test "$(grep -c 'grower .* signal 15' /run/vmtest/hog.log)" = "$procs"
check "it took one action" test "$(actions)" = 1
finish
