# Hogs in the session of a user that no terminal tab and no app started. First the step
# of a container build: rootless podman runs it in a group that it makes inside
# app.slice next to its own service, and that group is no unit of systemd. Then a hog
# that is a service of the user. Both are apps, and both have to be ended.
# Settings: MODE=user installs the guard as the user without sudo instead of for the
# whole machine.
. /vmtest/lib.sh
procs=$(nproc)
rate=$(($(share 11) / procs))
uid=$(id -u tester)
step=/sys/fs/cgroup/user.slice/user-$uid.slice/user@$uid.service/app.slice/buildah-vmtest
log=guard_log
if [ "${MODE:-system}" = user ]; then
    log=user_log
    zram_on || exit 1
    check "install without sudo succeeds" as tester "$BIN" install
    check "the user service runs" wait_for 10 as tester systemctl --user is-active sexy-oom
else
    setup || exit 1
fi
measure_start

say "  the step of a container build, in a group that is no unit of systemd:"
# builder.service stands in for the service of podman.
as tester systemd-run --user --quiet --collect --unit=builder sh /vmtest/step.sh "$step" \
    python3 /vmtest/hog.py --procs "$procs" --rate "$rate"
check "the step runs in its own group inside app.slice" wait_for 10 grep -q . "$step/cgroup.procs"
check "all hog processes are gone within 30 seconds" wait_for 30 grep -q "all gone" /run/vmtest/hog.log
sleep 1
check "every hog process got SIGTERM" test "$(grep -c 'grower .* signal 15' /run/vmtest/hog.log)" = "$procs"
check "it took one action" test "$(actions "$log")" = 1
check "the log names the group of the step" said "$log" "SIGTERM to .* in buildah-vmtest"
refute "the log calls anything protected" said "$log" "is protected|cannot be ended from here"

say "  a hog that is a service of the user:"
sleep 5
as tester systemd-run --user --quiet --collect --unit=leaky \
    python3 /vmtest/hog.py --procs "$procs" --rate "$rate" --log /run/vmtest/service.log
check "all its processes are gone within 30 seconds" wait_for 30 grep -q "all gone" /run/vmtest/service.log
sleep 1
check "every one of them got SIGTERM" test "$(grep -c 'grower .* signal 15' /run/vmtest/service.log)" = "$procs"
check "that was one more action" test "$(actions "$log")" = 2
check "the log names the service" said "$log" "SIGTERM to .* in leaky.service"
refute "the log calls anything protected" said "$log" "is protected|cannot be ended from here"
show cat /run/vmtest/service.log
measure_stop
[ "$log" = guard_log ] || show user_log --since "-5min"
rmdir "$step" 2> /dev/null
finish
