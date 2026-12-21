#!/usr/bin/env python3
"""Fills memory on purpose, with one process per --procs.

Every process grows until something ends it or it reaches its cap. The parent stays
small, waits for all of them and writes down how and when each one ended.
"""
import argparse
import os
import signal
import sys
import time

MIB = 1 << 20


def available_share():
    total = avail = 0
    with open("/proc/meminfo") as f:
        for line in f:
            if line.startswith("MemTotal:"):
                total = int(line.split()[1])
            elif line.startswith("MemAvailable:"):
                avail = int(line.split()[1])
                break
    return avail * 100 / total


def grow(args, pool):
    """Take memory in steps of one MiB at the wanted pace."""
    if args.ignore_term:
        signal.signal(signal.SIGTERM, signal.SIG_IGN)
    kept = []
    size = 0
    noise = pool[os.getpid() % len(pool)] * args.chunk
    start = time.monotonic()
    while True:
        if args.cap and size >= args.cap:
            break
        if args.hold_below and available_share() < args.hold_below:
            break
        if args.data == "random":
            kept.append(bytearray(noise))
        else:
            block = bytearray(len(noise))
            block[::4096] = b"\0" * (len(noise) // 4096)
            kept.append(block)
        size += args.chunk
        if args.rate:
            ahead = size / args.rate - (time.monotonic() - start)
            if ahead > 0:
                time.sleep(ahead)
    while True:
        time.sleep(3600)


def idle(size, pool):
    """Take memory once and then only sleep, like the tabs next to a runaway one."""
    kept = [bytearray(pool[i % len(pool)]) for i in range(size)]
    while True:
        time.sleep(3600)
    return kept


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--procs", type=int, default=1)
    p.add_argument("--rate", type=float, default=0, help="MiB per second and process, 0 for full speed")
    p.add_argument("--chunk", type=int, default=1, help="MiB taken in one step")
    p.add_argument("--cap", type=int, default=0, help="MiB per process, 0 for none")
    p.add_argument("--hold-below", type=float, default=0, help="stop growing below this share of available RAM")
    p.add_argument("--ignore-term", action="store_true")
    p.add_argument("--idle", type=int, default=0, help="more processes that only hold memory")
    p.add_argument("--idle-mib", type=int, default=100)
    p.add_argument("--data", choices=["random", "zero"], default="random")
    p.add_argument("--log", default="/run/vmtest/hog.log")
    args = p.parse_args()
    pool = [os.urandom(MIB) for _ in range(8)]
    os.makedirs(os.path.dirname(args.log), exist_ok=True)
    kinds = {}
    for _ in range(args.idle):
        pid = os.fork()
        if pid == 0:
            idle(args.idle_mib, pool)
        kinds[pid] = "idle"
    start = time.monotonic()
    for _ in range(args.procs):
        pid = os.fork()
        if pid == 0:
            grow(args, pool)
        kinds[pid] = "grower"
    signal.signal(signal.SIGTERM, lambda *_: None)
    with open(args.log, "a", buffering=1) as log:
        log.write(f"start {args.procs} growers {args.idle} idle\n")
        while kinds:
            try:
                pid, status = os.wait()
            except InterruptedError:
                continue
            except ChildProcessError:
                break
            how = f"signal {os.WTERMSIG(status)}" if os.WIFSIGNALED(status) else f"exit {os.WEXITSTATUS(status)}"
            log.write(f"{kinds.pop(pid, '?')} {pid} ended by {how} after {time.monotonic() - start:.2f} s\n")
        log.write("all gone\n")


if __name__ == "__main__":
    sys.exit(main())
