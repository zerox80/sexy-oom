#!/bin/bash
# Builds the root file system of a test machine as an ext4 image, without root.
# Usage: vmtest/build-image.sh fedora|arch|alpine
# Needs podman, mkfs.ext4 and the modules of the running kernel.
set -euo pipefail
distro=${1:?fedora, arch or alpine}
here=$(cd "$(dirname "$0")" && pwd)
work=${VMTEST_DIR:-$here/work}
mkdir -p "$work/run"
pod() { podman --root "$work/podman" --runroot "${VMTEST_RUN:-$work/run}" "$@"; }

pod build -q -t "vmtest-$distro" -f "$here/image/Containerfile.$distro" "$here/image" >/dev/null

# The machine boots the kernel of this host, so it gets the matching modules for zram.
release=$(uname -r)
modules=$work/modules-$release
rm -rf "$modules"
mkdir -p "$modules"
for name in zram; do
    modprobe --show-depends "$name" | awk '$1 == "insmod" { print $2 }' | while read -r file; do
        target=$modules/${file#*/lib/modules/"$release"/}
        mkdir -p "$(dirname "$target")"
        cp "$file" "$target"
    done
done
cp /lib/modules/"$release"/modules.{dep,dep.bin,alias,alias.bin,builtin,builtin.bin,builtin.modinfo,order,symbols,symbols.bin,softdep} "$modules"/ 2>/dev/null || :

# Inside the user namespace of podman the files of the image belong to the right users.
image=$work/$distro.img
rm -f "$image"
pod unshare bash -euc '
    store=$1 run=$2 distro=$3 release=$4 modules=$5 image=$6
    pod() { podman --root "$store/podman" --runroot "$run" "$@"; }
    box=$(pod create "localhost/vmtest-$distro" true)
    root=$(pod mount "$box")
    mkdir -p "$root/lib/modules/$release"
    cp -a "$modules/." "$root/lib/modules/$release/"
    mkfs.ext4 -q -F -L vmroot -d "$root" "$image" 8G
    pod unmount "$box" >/dev/null
    pod rm "$box" >/dev/null
' _ "$work" "${VMTEST_RUN:-$work/run}" "$distro" "$release" "$modules" "$image"
echo "built $image"
