# Installing for the whole machine, looking at it, removing it again.
. /vmtest/lib.sh
unit=/etc/systemd/system/sexy-oom.service
global=/etc/systemd/user/sexy-oom.service
high=/sys/fs/cgroup/user.slice/user-1000.slice/user@1000.service/app.slice/memory.high

check "the user tester has a running session" wait_for 20 test -S /run/user/1000/bus
refute "status says so while nothing is set up" grep -qv "not set up" <(as tester "$BIN" status 2>&1 | grep -i "set up")
refute "installing for the whole machine needs root" as tester "$BIN" install-system
refute "a reserve below the kill line is refused" "$BIN" install-system --kill-at 90 --reserve 8
check "install-system succeeds" "$BIN" install-system
check "program, system unit and user unit exist" test -x "$INSTALLED" -a -f "$unit" -a -f "$global"
check "the system service is active and enabled" sh -c 'systemctl is-active sexy-oom && systemctl is-enabled sexy-oom'
check "the logged-in user got the user service right away" wait_for 10 as tester systemctl --user is-active sexy-oom
check "a user who logs in later gets it too" wait_for 10 as other systemctl --user is-active sexy-oom
check "the user service set a soft limit on app.slice" wait_for 10 sh -c "[ \"\$(cat $high)\" != max ]"
show as tester "$INSTALLED" status
check "status shows both services as active" sh -c "runuser -u tester -- env XDG_RUNTIME_DIR=/run/user/1000 $INSTALLED status | grep -cE \"^(System-wide|User) +active\" | grep -qx 2"
check "preview runs for root and names a candidate or none" "$INSTALLED" preview
show "$INSTALLED" preview
refute "a second installation is refused" "$BIN" install-system
show guard_log -n 5
check "uninstall-system succeeds" "$INSTALLED" uninstall-system
refute "nothing is left" test -e "$INSTALLED" -o -e "$unit" -o -e "$global"
refute "the system service is gone" systemctl is-active sexy-oom
refute "the user service is stopped" as tester systemctl --user is-active sexy-oom
check "the soft limit is taken back" wait_for 5 sh -c "[ \"\$(cat $high)\" = max ]"
finish
