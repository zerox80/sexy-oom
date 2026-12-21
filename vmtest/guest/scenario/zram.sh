# zram set up by sexy-oom itself: on a machine without swap, at every start of the
# service, after a restart of the machine, and never on top of a zram that is there,
# whether someone set that up by hand, as part of swap.target or as a service at boot.
# The machine restarts four times for this.
# Settings: UNORDERED=1 takes the line out of the unit that orders sexy-oom after the
# zram services of other tools. The last boot then fails, and shows what the line is for.
. /vmtest/lib.sh
unit=/etc/systemd/system/sexy-oom.service
block=/etc/modprobe.d/vmtest-no-zram.conf
zswap=/sys/module/zswap/parameters/enabled
procs=$(nproc)
output() { printf '%s\n' "$out" | sed 's/^/    | /'; }
says() { printf '%s\n' "$out" | grep -q "$1"; }
no_trace() { [ -z "$(find /etc /usr/local /run -name '*sexy-oom*' 2> /dev/null)" ]; }
boot_log() { journalctl -b -u sexy-oom -o cat --no-pager; }
left_alone() { boot_log | grep -q "zram swap is already active on /dev/zram0"; }
# The swap of someone else in these tests: 2 GiB with priority 5 on the first device.
foreign() {
    zram_is /dev/zram0 5 && [ "$(swap_count)" = 1 ] && [ "$(cat /sys/block/zram0/disksize)" = 2147483648 ] \
        && [ "$(ls -d /sys/block/zram* | wc -l)" = 1 ] && ! named /dev/zram0
}
untuned() { [ "$(vm swappiness)" = 60 ] && [ "$(vm page-cluster)" = 3 ] && [ "$(vm watermark_scale_factor)" = 10 ]; }

case $BOOT in
1)
    check "the machine starts without any swap" test "$(swap_count)" = 0
    say "  kernel values before: swappiness $(vm swappiness), page-cluster $(vm page-cluster), watermark_boost_factor $(vm watermark_boost_factor), watermark_scale_factor $(vm watermark_scale_factor)"
    out=$(as tester "$BIN" install --zram 2>&1)
    code=$?
    output
    check "a user without root cannot ask for zram" test "$code" != 0
    check "the refusal names the command for the whole machine" says "sudo sexy-oom install-system --zram"
    refute "nothing was installed for the user" test -e /home/tester/.local/bin/sexy-oom
    out=$("$BIN" status 2>&1)
    check "status names the option while there is no zram" says "install-system --zram"

    say "  installing without the option:"
    check "install-system succeeds" "$BIN" install-system
    check "it set up no swap" test "$(swap_count)" = 0
    refute "its unit does not ask for zram" grep -q _zram "$unit"
    check "the kernel values are untouched" test "$(vm swappiness)" = 60
    out=$("$INSTALLED" uninstall-system 2>&1)
    check "uninstall-system succeeds" test $? = 0
    refute "removing says nothing about a swap" says "zram"

    say "  installing with --zram while the kernel module cannot be loaded:"
    if [ -d /sys/class/zram-control ]; then
        say "  skip  zram is already in the running kernel"
    else
        echo 'install zram /bin/false' > "$block"
        out=$("$BIN" install-system --zram 2>&1)
        code=$?
        output
        check "install-system --zram refuses" test "$code" != 0
        check "it says that nothing was installed" says "Nothing was installed"
        check "and nothing is there" no_trace
        rm -f "$block"
    fi

    say "  installing with --zram:"
    if [ -e "$zswap" ] && echo Y > "$zswap" 2> /dev/null && [ "$(cat "$zswap")" = Y ]; then
        zswap_on=1
        say "  zswap is switched on for this test"
    else
        zswap_on=
        say "  skip  zswap cannot be switched on in this kernel"
    fi
    out=$("$BIN" install-system --zram 2>&1)
    code=$?
    output
    check "install-system --zram succeeds" test "$code" = 0
    check "it says what it set up" says "zram swap set up: /dev/zram0 with .* zstd, priority 100"
    check "/dev/zram0 is the only swap, with priority 100" test "$(swap_count)" = 1 -a "$(zram_swaps)" = 1
    check "its priority is 100" zram_is /dev/zram0 100
    check "it is as large as the RAM" zram_as_large_as_ram /dev/zram0
    check "it compresses with zstd" grep -q '\[zstd\]' /sys/block/zram0/comp_algorithm
    check "the swap carries the name sexy-oom" named /dev/zram0
    # lsblk has the name from udev, which reads the new swap a moment after it was made.
    check "swapon and lsblk show it under that name" wait_for 5 sh -c "swapon --show=NAME,LABEL --noheadings | grep -q '^/dev/zram0  *sexy-oom' && lsblk -no FSTYPE,LABEL /dev/zram0 | grep -q '^swap  *sexy-oom'"
    check "swappiness 180, page-cluster 0, watermark boost 0 and scale 125 are set" tuned
    [ -z "$zswap_on" ] || check "zswap is switched off" test "$(cat "$zswap")" = N
    check "the unit asks for zram before the start" grep -qx 'ExecStartPre=-/usr/local/bin/sexy-oom _zram' "$unit"
    check "the system service is active" systemctl is-active sexy-oom
    check "the user service is active" wait_for 10 as tester systemctl --user is-active sexy-oom
    out=$("$INSTALLED" status 2>&1)
    output
    check "status finds the zram preferred and with headroom" says "^zram  *preferred and with headroom"
    refute "status no longer hints at a missing zram" says "No zram swap"
    show swapon --show
    show zramctl

    say "  restarting the service while its zram is in use:"
    check "the service restarts" systemctl restart sexy-oom
    check "its log says that the swap was left alone" wait_for 5 said guard_log "zram swap is already active on /dev/zram0"
    check "there is still one zram swap" test "$(zram_swaps)" = 1 -a "$(swap_count)" = 1

    say "  the swap is taken away and the module cannot be loaded again:"
    check "swapoff and reset work" zram_off /dev/zram0
    sysctl -q vm.swappiness=60
    if rmmod zram 2> /dev/null; then
        echo 'install zram /bin/false' > "$block"
        check "the service starts all the same" systemctl restart sexy-oom
        check "it is active without a swap" sh -c "systemctl is-active sexy-oom && [ \"\$(awk 'NR > 1' /proc/swaps | wc -l)\" = 0 ]"
        check "its log says why there is no zram" wait_for 5 said guard_log "modprobe zram failed"
        rm -f "$block"
    else
        say "  skip  the module zram cannot be unloaded here"
    fi
    check "the next start of the service sets the swap up again" systemctl restart sexy-oom
    check "/dev/zram0 is swap again with priority 100" wait_for 5 zram_is /dev/zram0 100
    check "the kernel values are set again" tuned
    show guard_log -n 12

    say "  six hogs from a terminal tab on the zram that sexy-oom set up:"
    sleep "${SETTLE:-8}"
    measure_start
    tab tester hog python3 /vmtest/hog.py --procs "$procs" --rate "$(($(share 11) / procs))"
    check "all hog processes are gone within 30 seconds" wait_for 30 grep -q "all gone" /run/vmtest/hog.log
    sleep 1
    measure_stop
    say "  $(memory_state)"
    check "every hog process got SIGTERM" test "$(grep -c 'grower .* signal 15' /run/vmtest/hog.log)" = "$procs"
    check "it took one action" test "$(actions)" = 1
    restart clean
    ;;
2)
    say "  after a regular restart of the machine:"
    check "the system service is active" wait_for 30 systemctl is-active sexy-oom
    check "/dev/zram0 is swap with priority 100, set up at boot" wait_for 10 zram_is /dev/zram0 100
    check "it is the only swap" test "$(swap_count)" = 1
    check "it is as large as the RAM" zram_as_large_as_ram /dev/zram0
    check "it compresses with zstd" grep -q '\[zstd\]' /sys/block/zram0/comp_algorithm
    check "the kernel values are set" tuned
    check "the log of this boot says that the swap was set up" sh -c "journalctl -b -u sexy-oom -o cat --no-pager | grep -q 'zram swap set up: /dev/zram0'"
    check "the user service is active" wait_for 20 as tester systemctl --user is-active sexy-oom
    out=$("$INSTALLED" status 2>&1)
    check "status finds the zram preferred and with headroom" says "^zram  *preferred and with headroom"
    show journalctl -b -u sexy-oom -o cat --no-pager
    say "  the previous shutdown: $(journalctl -b -1 -o cat --no-pager 2> /dev/null | grep -ciE 'swap.*(fail|timed out)') lines about a swap that failed or timed out"
    refute "the shutdown before had no trouble with the swap" sh -c "journalctl -b -1 -o cat --no-pager | grep -qiE 'swap.*(fail|timed out)'"

    say "  removing sexy-oom:"
    out=$("$INSTALLED" uninstall-system 2>&1)
    code=$?
    output
    check "uninstall-system succeeds" test "$code" = 0
    check "it says that the swap stays until the next restart" says "zram swap on /dev/zram0 stays active until the next restart"
    check "the swap is still in use" zram_is /dev/zram0 100
    refute "program and units are gone" test -e "$INSTALLED" -o -e "$unit"
    restart
    ;;
3)
    say "  after removing and a restart of the machine:"
    check "there is no swap" test "$(swap_count)" = 0
    check "the kernel values are the ones of the kernel again" test "$(vm swappiness)" = 60 -a "$(vm page-cluster)" != 0
    check "nothing of sexy-oom is left" no_trace

    say "  a zram swap that someone else has set up, with other values:"
    modprobe zram
    other=$(sed 's/\[//; s/\]//' /sys/block/zram0/comp_algorithm | tr ' ' '\n' | grep -vx zstd | head -n 1)
    zramctl /dev/zram0 --algorithm "$other" --size 2G > /dev/null
    mkswap -q /dev/zram0
    swapon -p 5 /dev/zram0
    sysctl -q vm.swappiness=150
    check "it is swap with priority 5" zram_is /dev/zram0 5
    out=$("$BIN" install-system --zram 2>&1)
    code=$?
    output
    check "install-system --zram succeeds" test "$code" = 0
    check "it says that this swap was left alone" says "zram swap is already active on /dev/zram0. Nothing was changed"
    check "there is still one swap, with priority 5" test "$(swap_count)" = 1
    check "its priority is unchanged" zram_is /dev/zram0 5
    check "its size is unchanged" test "$(cat /sys/block/zram0/disksize)" = 2147483648
    check "its compression method is unchanged" grep -q "\[$other\]" /sys/block/zram0/comp_algorithm
    check "swappiness is still 150" test "$(vm swappiness)" = 150
    check "no second device was created" test "$(ls -d /sys/block/zram* | wc -l)" = 1
    check "the service restarts and still changes nothing" sh -c "systemctl restart sexy-oom && [ \"\$(cat /proc/sys/vm/swappiness)\" = 150 ]"
    out=$("$INSTALLED" uninstall-system 2>&1)
    check "uninstall-system succeeds" test $? = 0
    refute "removing says nothing about the swap of someone else" says "stays active"
    check "that swap is still there" zram_is /dev/zram0 5

    say "  the same swap as part of swap.target, the way zram-generator sets it up at boot:"
    cat > /etc/systemd/system/vmtest-zram.service << 'UNIT'
[Unit]
Description=Stand-in for the setup service of zram-generator
DefaultDependencies=no
# zramctl waits until udev knows the new device, so udev has to run by then.
After=systemd-udevd.service
Before=dev-zram0.swap

[Service]
Type=oneshot
RemainAfterExit=yes
ExecStart=/bin/sh -c 'modprobe zram && zramctl /dev/zram0 --size 2G && mkswap -q /dev/zram0'
UNIT
    cat > /etc/systemd/system/dev-zram0.swap << 'UNIT'
[Unit]
Requires=vmtest-zram.service
After=vmtest-zram.service

[Swap]
What=/dev/zram0
Priority=5

[Install]
WantedBy=swap.target
UNIT
    check "that swap unit starts at boot from now on" systemctl enable dev-zram0.swap
    check "install-system --zram succeeds next to it" "$BIN" install-system --zram
    restart
    ;;
4)
    say "  after a restart, with a zram swap that belongs to swap.target:"
    check "the system service is active" wait_for 30 systemctl is-active sexy-oom
    show systemctl --no-pager --plain list-units 'dev-zram0.swap' 'vmtest-zram.service' 'sexy-oom.service'
    # If the stand-in itself failed, the checks below say nothing about sexy-oom.
    systemctl is-failed --quiet vmtest-zram.service && show journalctl -b -u vmtest-zram.service -o cat --no-pager
    check "that swap is active: 2 GiB, priority 5, one device, not named by sexy-oom" foreign
    check "the log of this boot says that the swap was left alone" left_alone
    check "the kernel values are untouched" untuned
    show boot_log

    say "  a tool that sets up zram as an ordinary service and takes four seconds for it:"
    systemctl disable dev-zram0.swap > /dev/null 2>&1
    rm -f /etc/systemd/system/dev-zram0.swap /etc/systemd/system/vmtest-zram.service
    # zram-tools calls its service like this. sexy-oom orders itself after it.
    cat > /etc/systemd/system/zramswap.service << 'UNIT'
[Unit]
Description=Stand-in for the zram service of zram-tools

[Service]
Type=oneshot
RemainAfterExit=yes
ExecStart=/bin/sh -c 'sleep 4; modprobe zram && zramctl /dev/zram0 --size 2G && mkswap -q /dev/zram0 && swapon -p 5 /dev/zram0'

[Install]
WantedBy=multi-user.target
UNIT
    check "that service starts at boot from now on" systemctl enable zramswap.service
    check "the unit of sexy-oom is ordered after it" grep -q '^After=.*zramswap.service' "$unit"
    if [ -n "${UNORDERED:-}" ]; then
        say "  taking that order out of the unit"
        sed -i '/^After=.*zramswap.service/d' "$unit"
    fi
    restart
    ;;
5)
    say "  after a restart, with a zram service that is slower than sexy-oom:"
    check "the system service is active" wait_for 30 systemctl is-active sexy-oom
    check "the slow service did its work" systemctl is-active zramswap.service
    show swapon --show
    check "its swap is active: 2 GiB, priority 5, one device, not named by sexy-oom" foreign
    check "sexy-oom waited for it and left the swap alone" left_alone
    check "the kernel values are untouched" untuned
    show boot_log
    out=$("$INSTALLED" uninstall-system 2>&1)
    check "uninstall-system succeeds" test $? = 0
    refute "removing says nothing about the swap of someone else" says "stays active"
    finish
    ;;
esac
