#!/bin/bash
# Runs every scenario in a machine of its own and prints one line per result.
# A failed scenario shows its output, with VMTEST_SHOW set every scenario does.
# Usage: vmtest/all.sh fedora|arch|alpine [SCENARIO...]
set -uo pipefail
distro=${1:?fedora, arch or alpine}
shift
here=$(cd "$(dirname "$0")" && pwd)
if [ $# -eq 0 ] && [ "$distro" = alpine ]; then
    # Alpine is the OpenRC machine. The other scenarios need systemd.
    set -- openrc openrc-zram openrc-shared
fi
[ $# -gt 0 ] || set -- install zram nuke-tab nuke-root nuke-other stubborn browser shared slow-leak loader protected user-only handover upgrade
failed=0
for scenario in "$@"; do
    if [ "$scenario" = upgrade ] && [ -z "${VMTEST_OLD:-}" ]; then
        echo "skip  $scenario (needs a Ramwache binary in VMTEST_OLD)"
        continue
    fi
    if out=$("$here/run.sh" "$distro" "$scenario" 2>&1); then
        echo "PASS  $scenario"
    else
        echo "FAIL  $scenario"
        failed=1
        printf '%s\n' "$out" | sed 's/^/      /'
        continue
    fi
    # A scenario that passed shows its output only with VMTEST_SHOW set.
    if [ -n "${VMTEST_SHOW:-}" ]; then printf '%s\n' "$out" | sed 's/^/      /'; fi
done
exit "$failed"
