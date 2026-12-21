# OpenRC: zram set up by the init script, at installation, after a restart of the
# machine, switched on in /etc/conf.d, and never on top of a zram that is there.
. /vmtest/lib.sh
procs=$(nproc)
group=/sys/fs/cgroup/sexy-oom.apps
init=/etc/init.d/sexy-oom
output() { printf '%s\n' "$out" | sed 's/^/    | /'; }
says() { printf '%s\n' "$out" | grep -q "$1"; }

case $BOOT in
1)
    check "OpenRC runs this machine" test -x /sbin/openrc-run -a ! -d /run/systemd/system
    check "the machine starts without any swap" test "$(swap_count)" = 0
    grep -qw memory /sys/fs/cgroup/cgroup.subtree_control || echo 'sexy_oom_enable_memory=yes' > /etc/conf.d/sexy-oom

    say "  installing without the option:"
    check "install-openrc succeeds" "$BIN" install-openrc
    check "it set up no swap" test "$(swap_count)" = 0
    check "the init script leaves zram off by default" grep -q 'sexy_oom_zram:-no' "$init"
    out=$("$INSTALLED" uninstall-openrc 2>&1)
    check "uninstall-openrc succeeds" test $? = 0
    refute "removing says nothing about a swap" says "zram"

    say "  installing with --zram:"
    out=$("$BIN" install-openrc --zram 2>&1)
    code=$?
    output
    check "install-openrc --zram succeeds" test "$code" = 0
    check "it says what it set up" says "zram swap set up: /dev/zram0 with .* zstd, priority 100"
    check "/dev/zram0 is the only swap" test "$(swap_count)" = 1 -a "$(zram_swaps)" = 1
    check "its priority is 100" zram_is /dev/zram0 100
    check "it is as large as the RAM" zram_as_large_as_ram /dev/zram0
    check "it compresses with zstd" grep -q '\[zstd\]' /sys/block/zram0/comp_algorithm
    check "the swap carries the name sexy-oom" named /dev/zram0
    # lsblk has the name from udev, which reads the new swap a moment after it was made.
    check "swapon and lsblk show it under that name" wait_for 5 sh -c "swapon --show=NAME,LABEL --noheadings | grep -q '^/dev/zram0  *sexy-oom' && lsblk -no FSTYPE,LABEL /dev/zram0 | grep -q '^swap  *sexy-oom'"
    check "swappiness 180, page-cluster 0, watermark boost 0 and scale 125 are set" tuned
    check "the init script sets zram up by default now" grep -q 'sexy_oom_zram:-yes' "$init"
    check "the service runs" rc-service sexy-oom status
    out=$("$INSTALLED" status 2>&1)
    output
    check "status finds the zram preferred and with headroom" says "^zram  *preferred and with headroom"
    out=$(rc-service sexy-oom restart 2>&1)
    output
    check "a restart of the service leaves the swap alone and says so" says "zram swap is already active on /dev/zram0"
    check "there is still one zram swap" test "$(zram_swaps)" = 1 -a "$(swap_count)" = 1

    say "  a hog inside the group on the zram that sexy-oom set up:"
    sleep "${SETTLE:-8}"
    measure_start
    as tester "$INSTALLED" run --sudo -- python3 /vmtest/hog.py --procs "$procs" --rate "$(($(share 11) / procs))" > /dev/null 2>&1 &
    check "all hog processes are gone within 30 seconds" wait_for 30 grep -q "all gone" /run/vmtest/hog.log
    sleep 1
    measure_stop
    check "every hog process got SIGTERM" test "$(grep -c 'grower .* signal 15' /run/vmtest/hog.log)" = "$procs"
    check "it took one action" test "$(actions)" = 1
    restart
    ;;
2)
    say "  after a restart of the machine:"
    check "the service runs" wait_for 20 rc-service sexy-oom status
    check "/dev/zram0 is swap with priority 100, set up at boot" zram_is /dev/zram0 100
    check "it is the only swap" test "$(swap_count)" = 1
    check "it is as large as the RAM" zram_as_large_as_ram /dev/zram0
    check "the kernel values are set" tuned
    out=$("$INSTALLED" status 2>&1)
    check "status finds the zram preferred and with headroom" says "^zram  *preferred and with headroom"

    say "  removing sexy-oom:"
    out=$("$INSTALLED" uninstall-openrc 2>&1)
    code=$?
    output
    check "uninstall-openrc succeeds" test "$code" = 0
    check "it says that the swap stays until the next restart" says "zram swap on /dev/zram0 stays active until the next restart"
    check "the swap is still in use" zram_is /dev/zram0 100
    refute "program, init script and group are gone" test -e "$INSTALLED" -o -e "$init" -o -d "$group"
    restart
    ;;
3)
    say "  after removing and a restart of the machine:"
    check "there is no swap" test "$(swap_count)" = 0
    check "swappiness is the one of the kernel again" test "$(vm swappiness)" = 60

    say "  zram switched on in /etc/conf.d instead of at installation:"
    echo 'sexy_oom_zram=yes' >> /etc/conf.d/sexy-oom
    check "install-openrc without the option succeeds" "$BIN" install-openrc
    check "the init script set up /dev/zram0 as swap with priority 100" zram_is /dev/zram0 100
    check "the kernel values are set" tuned
    out=$("$INSTALLED" uninstall-openrc 2>&1)
    check "uninstall-openrc succeeds" test $? = 0
    check "it says that the swap stays until the next restart" says "stays active until the next restart"
    sed -i '/sexy_oom_zram/d' /etc/conf.d/sexy-oom

    say "  a zram swap that someone else has set up, with other values:"
    check "the swap of sexy-oom can be taken away" zram_off /dev/zram0
    other=$(sed 's/\[//; s/\]//' /sys/block/zram0/comp_algorithm | tr ' ' '\n' | grep -vx zstd | head -n 1)
    zramctl /dev/zram0 --algorithm "$other" --size 2G > /dev/null
    mkswap -q /dev/zram0
    swapon -p 5 /dev/zram0
    sysctl -q vm.swappiness=150
    check "it is swap with priority 5" zram_is /dev/zram0 5
    out=$("$BIN" install-openrc --zram 2>&1)
    code=$?
    output
    check "install-openrc --zram succeeds" test "$code" = 0
    check "it says that this swap was left alone" says "zram swap is already active on /dev/zram0. Nothing was changed"
    check "its priority is unchanged" zram_is /dev/zram0 5
    check "its size is unchanged" test "$(cat /sys/block/zram0/disksize)" = 2147483648
    check "its compression method is unchanged" grep -q "\[$other\]" /sys/block/zram0/comp_algorithm
    check "swappiness is still 150" test "$(vm swappiness)" = 150
    check "there is still one swap" test "$(swap_count)" = 1
    out=$("$INSTALLED" uninstall-openrc 2>&1)
    check "uninstall-openrc succeeds" test $? = 0
    refute "removing says nothing about the swap of someone else" says "stays active"
    finish
    ;;
esac
