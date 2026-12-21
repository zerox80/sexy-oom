# OpenRC: the service with its own group, a program started into that group, then
# the whole machine, then removing it all again.
. /vmtest/lib.sh
procs=$(nproc)
rate=$(($(share 11) / procs))
group=/sys/fs/cgroup/sexy-oom.apps
in_group() { as tester "$INSTALLED" run "$1" -- cat /proc/self/cgroup | grep -qx "0::/sexy-oom.apps"; }
limited() { [ "$(cat $group/memory.high)" != max ]; }
enabled() { rc-update show default | grep -q sexy-oom; }
status_says() { "$INSTALLED" status | grep -q "$1"; }
hog_done() { grep -q "all gone" /run/vmtest/hog.log; }
ended() { grep -c 'grower .* signal 15' /run/vmtest/hog.log; }

check "OpenRC runs this machine" test -x /sbin/openrc-run -a ! -d /run/systemd/system
zram_on || exit 1
refute "the installation for systemd is refused here" "$BIN" install-system
if ! grep -qw memory /sys/fs/cgroup/cgroup.subtree_control; then
    refute "without the memory controller for subgroups install-openrc refuses" "$BIN" install-openrc
    say "  allowing the service to enable the memory controller for subgroups"
    echo 'sexy_oom_enable_memory=yes' > /etc/conf.d/sexy-oom
fi
check "install-openrc succeeds" "$BIN" install-openrc
check "program, init script and group exist" test -x "$INSTALLED" -a -x /etc/init.d/sexy-oom -a -d "$group"
check "the service runs" rc-service sexy-oom status
check "it starts at boot" enabled
check "the soft limit is set on the group" wait_for 10 limited
check "status names the group as its scope" status_says "ends only programs in sexy-oom.apps"
show "$INSTALLED" status
refute "a second installation is refused" "$BIN" install-openrc
check "run --sudo puts a program of a user into the group" in_group --sudo
check "run --doas does the same" in_group --doas

say "  a hog inside the group, started by a user:"
measure_start
as tester "$INSTALLED" run --sudo -- python3 /vmtest/hog.py --procs "$procs" --rate "$rate" > /dev/null 2>&1 &
check "all hog processes are gone within 30 seconds" wait_for 30 hog_done
sleep 1
measure_stop
check "every hog process in the group got SIGTERM" test "$(ended)" = "$procs"
check "it took one action" test "$(actions)" = 1

say "  a hog of root outside the group, with the scope set to the whole machine:"
echo 'sexy_oom_scope=system' >> /etc/conf.d/sexy-oom
check "the service restarts with the wider scope" rc-service sexy-oom restart
check "status names the whole machine" wait_for 10 status_says "^System-wide active"
measure_start
choom -n 0 -- python3 /vmtest/hog.py --procs "$procs" --rate "$rate" > /dev/null 2>&1 &
check "all hog processes are gone within 30 seconds" wait_for 30 hog_done
sleep 1
measure_stop
check "every hog process of root got SIGTERM" test "$(ended)" = "$procs"
check "that was the second action" test "$(actions)" = 2

check "uninstall-openrc succeeds" "$INSTALLED" uninstall-openrc
refute "program, init script and group are gone" test -e "$INSTALLED" -o -e /etc/init.d/sexy-oom -o -d "$group"
refute "it no longer starts at boot" enabled
check "the settings in /etc/conf.d are kept" grep -q sexy_oom_scope=system /etc/conf.d/sexy-oom
sed -i '/sexy_oom_scope/d' /etc/conf.d/sexy-oom
check "install-openrc --system succeeds" "$BIN" install-openrc --system
check "status names the whole machine again" status_says "^System-wide active"
show "$INSTALLED" status
check "uninstall-openrc succeeds again" "$INSTALLED" uninstall-openrc
finish
