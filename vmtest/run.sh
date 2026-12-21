#!/bin/bash
# Boots a test machine with its own memory and runs scenarios in it as real root.
# Usage: vmtest/run.sh fedora|arch|alpine SCENARIO...
# Settings: VMTEST_MEM (6G), VMTEST_CPUS (6), VMTEST_TIMEOUT (600 seconds),
#           VMTEST_BINARY (static build of sexy-oom), VMTEST_OLD (a Ramwache binary).
set -euo pipefail
distro=${1:?fedora, arch or alpine}
shift
[ $# -gt 0 ] || { echo "Name at least one scenario from vmtest/guest/scenario."; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
work=${VMTEST_DIR:-$here/work}
binary=${VMTEST_BINARY:-$here/../target/x86_64-unknown-linux-gnu/release/sexy-oom}
image=$work/$distro.img
[ -f "$image" ] || { echo "Build the image first: vmtest/build-image.sh $distro"; exit 2; }
[ -x "$binary" ] || { echo "No binary at $binary"; exit 2; }
kernel=${VMTEST_KERNEL:-}
for candidate in /boot/kernel-"$(uname -r)" /boot/vmlinuz-"$(uname -r)" /boot/vmlinuz; do
    [ -n "$kernel" ] || { [ -r "$candidate" ] && kernel=$candidate; }
done
[ -n "$kernel" ] || { echo "No readable kernel found, set VMTEST_KERNEL."; exit 2; }

run=$(mktemp -d "$work/run.XXXXXX")
mkdir "$run/payload"
cp -r "$here/guest/." "$run/payload/"
cp "$binary" "$run/payload/sexy-oom"
[ -z "${VMTEST_OLD:-}" ] || cp "$VMTEST_OLD" "$run/payload/ramwache"
printf '%s\n' "$@" > "$run/payload/scenarios"
# Settings for the scenarios: every variable that starts with T_ arrives without the prefix.
env | sed -n 's/^T_\([A-Z_]*=.*\)/export \1/p' > "$run/payload/settings"
tar -cf "$run/payload.tar" -C "$run/payload" .
# Every run starts from the untouched image.
qemu-img create -q -f qcow2 -b "$image" -F raw "$run/disk.qcow2"

machine=(qemu-system-x86_64 -enable-kvm -cpu host -nodefaults -no-reboot -display none
    -m "${VMTEST_MEM:-6G}" -smp "${VMTEST_CPUS:-6}"
    -kernel "$kernel"
    -append "root=/dev/vda rw console=ttyS0 loglevel=3 TERM=dumb systemd.show_status=0 systemd.getty_auto=0 systemd.firstboot=off systemd.hostname=vmtest ${VMTEST_APPEND:-}"
    -drive "file=$run/disk.qcow2,if=virtio,format=qcow2"
    -drive "file=$run/payload.tar,if=virtio,format=raw,readonly=on")
# In its own group the machine stays out of the app group of the desktop.
if systemd-run --user --scope --quiet true 2>/dev/null; then
    machine=(systemd-run --user --scope --quiet --collect --slice=vmtest.slice "${machine[@]}")
fi
# A scenario may restart the machine. Then the same disk boots again, a few times at most.
# The timeout counts for each boot.
: > "$run/log.txt"
for boot in 1 2 3 4 5; do
    timeout "${VMTEST_TIMEOUT:-600}" "${machine[@]}" -serial "file:$run/serial.log" \
        || echo "### machine stopped with code $?"
    sed -e 's/\r$//' "$run/serial.log" > "$run/boot.txt"
    if grep -q '^### REBOOT' "$run/boot.txt"; then
        # What a machine still prints while it goes down says nothing about the scenario.
        sed '/^### REBOOT/q' "$run/boot.txt" >> "$run/log.txt"
    else
        cat "$run/boot.txt" >> "$run/log.txt"
        break
    fi
done
if [ -n "${VMTEST_VERBOSE:-}" ]; then cat "$run/log.txt"; else sed -n '/^### BEGIN/,$p' "$run/log.txt"; fi
rm -rf "$run/payload" "$run/payload.tar" "$run/disk.qcow2" "$run/serial.log" "$run/boot.txt"
echo "log: $run/log.txt"
grep -q '^### VMTEST END' "$run/log.txt" || { echo "The machine did not finish."; exit 1; }
! grep -q '^### RESULT .* FAIL' "$run/log.txt"
