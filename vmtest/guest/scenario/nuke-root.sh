# A hog that root started as a system service, one process per core.
. /vmtest/lib.sh
procs=$(nproc)
setup || exit 1
measure_start
systemd-run --quiet --collect --unit=hog-root python3 /vmtest/hog.py --procs "$procs" --rate "$(($(share 11) / procs))"
check "all hog processes are gone within 30 seconds" wait_for 30 grep -q "all gone" /run/vmtest/hog.log
sleep 1
measure_stop
check "every hog process of root got SIGTERM" test "$(grep -c 'grower .* signal 15' /run/vmtest/hog.log)" = "$procs"
check "it took one action" test "$(actions)" = 1
finish
