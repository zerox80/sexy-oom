#!/bin/sh
# Runs inside the test machine: one scenario after the other.
cd /vmtest || exit 1
chmod 755 /vmtest /vmtest/sexy-oom
[ -f /vmtest/ramwache ] && chmod 755 /vmtest/ramwache
echo "### machine: $(uname -r), $(awk '/MemTotal/ {printf "%.1f GiB", $2/1048576}' /proc/meminfo), $(nproc) cores, $(. /etc/os-release; echo "$PRETTY_NAME")"
. /vmtest/settings
while read -r name; do
    echo "### BEGIN $name"
    if bash "/vmtest/scenario/$name.sh"; then
        echo "### RESULT $name PASS"
    else
        echo "### RESULT $name FAIL"
    fi
done < /vmtest/scenarios
