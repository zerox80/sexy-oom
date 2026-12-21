#!/bin/sh
# Runs inside the test machine: one scenario after the other. A scenario may restart the
# machine. What is needed to go on after that is kept on the disk of the machine.
cd /vmtest || exit 1
chmod 755 /vmtest /vmtest/sexy-oom
[ -f /vmtest/ramwache ] && chmod 755 /vmtest/ramwache
state=/var/lib/vmtest
mkdir -p "$state"
rm -f "$state/restarting"
echo "### machine: $(uname -r), $(awk '/MemTotal/ {printf "%.1f GiB", $2/1048576}' /proc/meminfo), $(nproc) cores, $(. /etc/os-release; echo "$PRETTY_NAME")"
. /vmtest/settings
while read -r name; do
    [ -e "$state/done.$name" ] && continue
    if [ -e "$state/boot" ]; then
        echo "### AGAIN $name, boot $(cat "$state/boot")"
    else
        echo "### BEGIN $name"
    fi
    bash "/vmtest/scenario/$name.sh" < /dev/null
    code=$?
    # The scenario asked for a restart. Nothing is decided until it has gone on.
    [ -e "$state/restarting" ] && exec sleep 600
    if [ "$code" -eq 0 ]; then
        echo "### RESULT $name PASS"
    else
        echo "### RESULT $name FAIL"
    fi
    rm -f "$state/boot" "$state/fails"
    : > "$state/done.$name"
done < /vmtest/scenarios
