#!/usr/bin/env python3
"""Stands in for a database: several processes that all map one shared block.

The first process fills the block, so its memory is taken exactly once, at once or
spread over --fill seconds. The others only map every page of it, at once or spread
over --over seconds as soon as the file given with --warm appears. After that each of
them shows the whole block as its own.
The parent never touches the block. It stays small, waits for all of them and writes
down how and when each one ended.
"""
import argparse
import mmap
import os
import signal
import sys
import time

MIB = 1 << 20


def note(path, text):
    with open(path, "a") as log:
        log.write(text + "\n")


def paced(done, size, seconds, start):
    """Sleep until this share of the work is due."""
    ahead = done * seconds / size - (time.monotonic() - start)
    if ahead > 0:
        time.sleep(ahead)


def fill(block, size, seconds):
    pool = [os.urandom(MIB) for _ in range(8)]
    start = time.monotonic()
    for i in range(size):
        block[i * MIB:(i + 1) * MIB] = pool[i % len(pool)]
        paced(i + 1, size, seconds, start)


def attach(block, size, args):
    """Map every page by reading it, at the wanted pace."""
    while args.warm and not os.path.exists(args.warm):
        time.sleep(0.02)
    start = time.monotonic()
    for i in range(size):
        for at in range(i * MIB, (i + 1) * MIB, 4096):
            block[at]
        paced(i + 1, size, args.over, start)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--procs", type=int, default=6)
    p.add_argument("--mib", type=int, default=64, help="size of the shared block")
    p.add_argument("--fill", type=float, default=0, help="seconds the first process takes to fill it")
    p.add_argument("--warm", default="", help="the others map the block once this file exists")
    p.add_argument("--over", type=float, default=0, help="and take this many seconds for it")
    p.add_argument("--log", default="/run/vmtest/shared.log")
    args = p.parse_args()
    os.makedirs(os.path.dirname(args.log), exist_ok=True)
    block = mmap.mmap(-1, args.mib * MIB, mmap.MAP_SHARED | mmap.MAP_ANONYMOUS)
    kids = set()
    start = time.monotonic()
    for number in range(args.procs):
        pid = os.fork()
        if pid == 0:
            if number == 0:
                fill(block, args.mib, args.fill)
                note(args.log, "filled")
            else:
                attach(block, args.mib, args)
                note(args.log, f"mapped by {os.getpid()}")
            while True:
                time.sleep(3600)
        kids.add(pid)
    signal.signal(signal.SIGTERM, lambda *_: None)
    note(args.log, f"start {args.procs} processes sharing {args.mib} MiB")
    while kids:
        try:
            pid, status = os.wait()
        except InterruptedError:
            continue
        except ChildProcessError:
            break
        how = f"signal {os.WTERMSIG(status)}" if os.WIFSIGNALED(status) else f"exit {os.WEXITSTATUS(status)}"
        kids.discard(pid)
        note(args.log, f"process {pid} ended by {how} after {time.monotonic() - start:.2f} s")
    note(args.log, "all gone")


if __name__ == "__main__":
    sys.exit(main())
