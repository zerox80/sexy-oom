# The system service stops. The user service has to take over ending processes,
# and hand back once the system service runs again.
. /vmtest/lib.sh
procs=$(nproc)
setup || exit 1
check "the user service leaves ending to the system service" wait_for 10 said user_log "The system service ends processes"
systemctl stop sexy-oom
check "the user service takes over" wait_for 10 said user_log "No system service active any more"
measure_start
tab tester hog python3 /vmtest/hog.py --procs "$procs" --rate "$(($(share 11) / procs))"
check "all hog processes are gone within 30 seconds" wait_for 30 grep -q "all gone" /run/vmtest/hog.log
sleep 1
measure_stop
show user_log --since "-5min"
check "every hog process got SIGTERM" test "$(grep -c 'grower .* signal 15' /run/vmtest/hog.log)" = "$procs"
check "the user service ended them in one action" test "$(actions user_log)" = 1
systemctl start sexy-oom
handed_back() { [ "$(user_log --since "-5min" | grep -c "The system service ends processes")" = 2 ]; }
check "the user service hands back" wait_for 10 handed_back
finish
