#!/bin/sh
# step.sh DIR COMMAND...: what rootless podman does for a step of a build. It makes a
# cgroup of its own, runs the command in there as a child and stays where it is.
dir=$1
shift
mkdir -p "$dir" || exit 1
sh -c 'echo $$ > "$0/cgroup.procs" && exec "$@"' "$dir" "$@"
