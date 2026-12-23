# Installing for one user right after a removal. What systemd still has in memory
# from the old installation must not stand in the way.
. /vmtest/lib.sh
own=/home/tester/.local/bin/sexy-oom
high=/sys/fs/cgroup/user.slice/user-1000.slice/user@1000.service/sexyoom.slice/memory.high

active() { as tester systemctl --user is-active "$1"; }

# installs "what is expected" OPTION...: install as tester, and say why if it is refused.
installs() {
    local what=$1 out
    shift
    if out=$(as tester "$BIN" install "$@" 2>&1); then
        say "  ok    $what"
    else
        say "  FAIL  $what"
        show echo "$out"
        fails=$((fails + 1))
    fi
}

check "the user tester has a running session" wait_for 20 test -S /run/user/1000/bus

say "--- after removing the installation for the whole machine"
check "install-system succeeds" "$BIN" install-system
check "tester got the user service" wait_for 10 active sexy-oom
check "uninstall-system succeeds" "$INSTALLED" uninstall-system
installs "tester can install for themselves right away"
check "the user service runs" wait_for 10 active sexy-oom
check "uninstall succeeds" as tester "$own" uninstall

say "--- only programs started with run"
installs "install --only-run succeeds" --only-run
check "uninstall succeeds" as tester "$own" uninstall
installs "install --only-run works right after removing" --only-run
check "the user service runs" wait_for 10 active sexy-oom
as tester systemd-run --user --quiet --unit=held --slice=sexyoom.slice sleep 600
check "a program runs in the slice" wait_for 10 active held
check "uninstall with a program in the slice succeeds" as tester "$own" uninstall
check "the program keeps running" active held
installs "install --only-run takes the slice over" --only-run
check "the user service runs" wait_for 10 active sexy-oom
check "the slice has a soft limit again" wait_for 10 sh -c "[ \"\$(cat $high)\" != max ]"
check "the program was not touched" active held
check "uninstall succeeds" as tester "$own" uninstall
as tester systemctl --user stop held

say "--- what is not a leftover is still respected"
mkdir -p /etc/systemd/user
printf '[Slice]\n' > /etc/systemd/user/sexyoom.slice
refute "a slice file from somewhere else" as tester "$BIN" install --only-run
rm /etc/systemd/user/sexyoom.slice
as tester systemd-run --user --quiet --unit=sexy-oom sleep 600
refute "a running unit of that name without a file of ours" as tester "$BIN" install
as tester systemctl --user stop sexy-oom
refute "nothing was left behind" test -e "$own"
finish
