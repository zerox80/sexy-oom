# Switching from Ramwache, the old name of this program: sexy-oom refuses to install
# next to it, Ramwache removes itself, then sexy-oom installs.
. /vmtest/lib.sh
old=/vmtest/ramwache
[ -x "$old" ] || { say "  FAIL  no Ramwache binary given, set VMTEST_OLD"; exit 1; }
zram_on || exit 1
check "Ramwache installs" "$old" install-system
check "its services run" systemctl is-active ramwache
check "its user service runs" wait_for 10 as tester systemctl --user is-active ramwache
refute "sexy-oom refuses to install next to it" "$BIN" install-system
show "$BIN" install-system
check "the refusal names the way out" sh -c "$BIN install-system 2>&1 | grep -q 'ramwache uninstall-system'"
refute "nothing of sexy-oom was installed" test -e "$INSTALLED" -o -e /etc/systemd/system/sexy-oom.service
check "Ramwache still runs" systemctl is-active ramwache
check "Ramwache removes itself" /usr/local/bin/ramwache uninstall-system
check "then sexy-oom installs" "$BIN" install-system
check "the system service runs" systemctl is-active sexy-oom
check "the user service runs" wait_for 10 as tester systemctl --user is-active sexy-oom
check "the soft limit is set" wait_for 10 sh -c "[ \"\$(cat $APPS_CG/memory.high)\" != max ]"
refute "nothing of Ramwache is left" test -e /usr/local/bin/ramwache -o -e /etc/systemd/system/ramwache.service -o -e /etc/systemd/user/ramwache.service -o -e /run/ramwache
show as tester "$INSTALLED" status
finish
