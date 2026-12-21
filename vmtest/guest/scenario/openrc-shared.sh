# Shared memory under OpenRC, with the scope set to the whole machine. A stand-in for a
# database runs in a cgroup of its own: twelve processes that all map the same block.
# While the others map it, a hog of root fills RAM next to it. Only the hog may be
# ended, and afterwards the preview has to list the database with the size of its block.
# Settings: PROCS (12) processes, SHARE (17) percent of RAM for the block, OVER (8)
# seconds the others take to map it.
. /vmtest/lib.sh
procs=${PROCS:-12}
block=$(share "${SHARE:-17}")
cores=$(nproc)
cg=/sys/fs/cgroup/database
db_ended() { grep -c "process .* ended" /run/vmtest/shared.log; }
mapped() { [ "$(grep -c "^mapped by" /run/vmtest/shared.log)" = $((procs - 1)) ]; }
status_says() { "$INSTALLED" status | grep -q "$1"; }
counted() { if [ -e "$cg/memory.stat" ]; then echo "keeps a count"; else echo "keeps no count"; fi; }

check "OpenRC runs this machine" test -x /sbin/openrc-run -a ! -d /run/systemd/system
zram_on || exit 1
grep -qw memory /sys/fs/cgroup/cgroup.subtree_control || echo 'sexy_oom_enable_memory=yes' > /etc/conf.d/sexy-oom
echo 'sexy_oom_scope=system' >> /etc/conf.d/sexy-oom
check "install-openrc succeeds" "$BIN" install-openrc
check "status names the whole machine" wait_for 10 status_says "^System-wide active"

mkdir "$cg"
measure_start
# The stand-in moves itself into its group before it starts. The block is filled over
# four seconds. All at once it would look like a hog itself.
sh -c 'echo $$ > "$1/cgroup.procs" && shift && exec "$@"' sh "$cg" choom -n 0 -- python3 /vmtest/shared.py \
    --procs "$procs" --mib "$block" --fill 4 --warm /run/vmtest/warm --over "${OVER:-8}" > /dev/null 2>&1 &
database=$!
check "the database stand-in holds its block" wait_for 20 grep -q "^filled" /run/vmtest/shared.log
sleep 1
say "  the kernel $(counted) for the group of the database"

say "  the other processes map the block while a hog of root fills RAM:"
choom -n 0 -- python3 /vmtest/hog.py --procs "$cores" --rate "$(($(share 11) / cores))" > /dev/null 2>&1 &
: > /run/vmtest/warm
check "all hog processes are gone within 30 seconds" wait_for 30 grep -q "all gone" /run/vmtest/hog.log
check "every process of the database has mapped the block" wait_for 20 mapped
sleep 2
check "every hog process got SIGTERM" test "$(grep -c 'grower .* signal 15' /run/vmtest/hog.log)" = "$cores"
check "no process of the database was ended" test "$(db_ended)" = 0
check "it took one action" test "$(actions)" = 1
show "$INSTALLED" preview
size=$(preview_mib database)
check "the preview counts the block of the database once" test "$size" -ge "$block" -a "$size" -lt $((block * 3 / 2))
show cat /run/vmtest/shared.log
measure_stop
for pid in $(cat "$cg/cgroup.procs"); do kill -KILL "$pid"; done
wait "$database" 2> /dev/null
check "uninstall-openrc succeeds" "$INSTALLED" uninstall-openrc
finish
