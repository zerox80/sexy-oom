# Installed by a user without sudo: only the own apps are watched and ended.
. /vmtest/lib.sh
procs=$(nproc)
own=/home/tester/.local/bin/sexy-oom
zram_on || exit 1
check "install without sudo succeeds" as tester "$BIN" install
check "the user service runs" wait_for 10 as tester systemctl --user is-active sexy-oom
check "there is no system service" test ! -e /etc/systemd/system/sexy-oom.service
show as tester "$own" status
measure_start
tab tester hog python3 /vmtest/hog.py --procs "$procs" --rate "$(($(share 11) / procs))"
check "all own hog processes are gone within 30 seconds" wait_for 30 grep -q "all gone" /run/vmtest/hog.log
sleep 1
check "every own hog process got SIGTERM" test "$(grep -c 'grower .* signal 15' /run/vmtest/hog.log)" = "$procs"
check "it took one action" test "$(actions user_log)" = 1
# A hog of root goes below the line and stops there. It is not ours to end.
systemd-run --quiet --collect --unit=hog-root python3 /vmtest/hog.py --procs 2 --rate "$(share 5)" --hold-below 8 --log /run/vmtest/root.log
check "RAM goes below the kill line because of root" wait_for 30 below 10
sleep 6
check "the log says that this one cannot be ended from here" said user_log "cannot be ended from here"
check "the hog of root was left alone" systemctl is-active hog-root
check "no further action" test "$(actions user_log)" = 1
systemctl kill --signal=KILL hog-root
measure_stop
show user_log --since "-5min"
check "uninstall succeeds" as tester "$own" uninstall
refute "the program is gone" test -e "$own"
refute "the user service is stopped" as tester systemctl --user is-active sexy-oom
finish
