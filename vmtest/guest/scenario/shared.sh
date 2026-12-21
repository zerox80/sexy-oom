# Memory that several processes share. A stand-in for a database runs as a system
# service: twelve processes that all map the same block. Each of them shows the whole
# block as its own, so added up the group looks twelve times as large as it is, larger
# than the RAM of the machine. It must be counted once, or the database pays for what
# others take.
# Settings: PROCS (12) processes, SHARE (17) percent of RAM for the block, OVER (8)
# seconds the others take to map it. HOG=0 leaves the hog of the first part out, so
# that the database is still complete when only the size of the groups decides.
. /vmtest/lib.sh
procs=${PROCS:-12}
block=$(share "${SHARE:-17}")
cores=$(nproc)
cg=/sys/fs/cgroup/system.slice/database.service
# What the processes of the database show when every one is counted in full, in MiB.
in_full() {
    for pid in $(cat "$cg/cgroup.procs"); do cat "/proc/$pid/status"; done \
        | awk '/^(RssAnon|RssShmem|VmSwap):/ { kb += $2 } END { print int(kb / 1024) }'
}
# What the kernel charges to their group, every page once, in MiB.
charged() {
    awk -v swap="$(cat "$cg/memory.swap.current")" \
        '$1 == "anon" || $1 == "shmem" { b += $2 } END { print int((b + swap) / 1048576) }' "$cg/memory.stat"
}
db_ended() { grep -c "process .* ended" /run/vmtest/shared.log; }
mapped() { [ "$(grep -c "^mapped by" /run/vmtest/shared.log)" = $((procs - 1)) ]; }
# taken: the app started last holds at least 20% of RAM by now.
taken() { [ "$(avail_mib)" -lt $((was - $(share 20))) ]; }

setup || exit 1
measure_start
# The block is filled over four seconds. All at once it would look like a hog itself.
systemd-run --quiet --collect --unit=database python3 /vmtest/shared.py --procs "$procs" --mib "$block" \
    --fill 4 --warm /run/vmtest/warm --over "${OVER:-8}"
check "the database stand-in holds its block" wait_for 20 grep -q "^filled" /run/vmtest/shared.log
sleep 1

if [ "${HOG:-1}" = 1 ]; then
    say "  the other processes map the block while a hog of a user fills RAM:"
    tab tester hog python3 /vmtest/hog.py --procs "$cores" --rate "$(($(share 11) / cores))"
    : > /run/vmtest/warm
    check "all hog processes are gone within 30 seconds" wait_for 30 grep -q "all gone" /run/vmtest/hog.log
    check "every process of the database has mapped the block" wait_for 20 mapped
    sleep 2
    check "every hog process got SIGTERM" test "$(grep -c 'grower .* signal 15' /run/vmtest/hog.log)" = "$cores"
    check "no process of the database was ended" test "$(db_ended)" = 0
    check "it took one action" test "$(actions)" = 1
else
    say "  the other processes map the block, nothing else happens:"
    : > /run/vmtest/warm
    check "every process of the database has mapped the block" wait_for 20 mapped
    sleep 2
    check "nothing was ended" test "$(actions)" = 0
fi
say "  the database: $(in_full) MiB with every process counted in full, $(charged) MiB charged by the kernel, block $block MiB, RAM $(total_mib) MiB"

say "  an app of the user that is larger than the database, but smaller than it looks:"
was=$(avail_mib)
# It takes its memory slowly, or it would look like a hog racing towards the line.
tab tester big python3 /vmtest/hog.py --procs 1 --rate "$(share 3)" --cap "$(share 25)" --log /run/vmtest/big.log
check "the app holds its memory" wait_for 40 taken
show "$INSTALLED" preview
check "the preview counts the block of the database once" test "$(preview_mib database.service)" -lt $((block * 3 / 2))
check "the preview would end the larger app" sh -c "$INSTALLED preview | grep -q 'Would end now: .*vte-spawn-big.scope'"

say "  RAM fills up without anybody growing, so the largest group has to go:"
# A fresh start of the service: nobody counts as having grown lately then.
systemctl restart sexy-oom
sleep 3
before=$(actions)
# Down to 8% available: below the line, but not yet critical.
fill=$(($(avail_mib) - $(share 8)))
dd if=/dev/urandom of=/dev/shm/fill bs=1M count="$fill" status=none
check "RAM went below the kill line" wait_for 5 said guard_log "At 90% RAM|Kill line reached"
check "the larger app is ended" wait_for 15 grep -q "grower .* signal 15" /run/vmtest/big.log
sleep 8
check "no process of the database was ended" test "$(db_ended)" = 0
check "that was one more action" test "$(actions)" = $((before + 1))
rm -f /dev/shm/fill
# Only still there if the step before failed.
as tester systemctl --user kill --signal=KILL vte-spawn-big.scope 2> /dev/null
systemctl kill --signal=KILL database.service
wait_for 5 grep -q "all gone" /run/vmtest/shared.log
show cat /run/vmtest/shared.log
measure_stop
finish
