#!/usr/bin/env python3
"""Needs more memory than fits, all the time, without growing any further.

Every process fills its share once and then keeps touching random pages of the hot
part of it. If the hot parts of all processes together do not fit into RAM, the kernel
swaps the same pages out and in over and over: the machine hangs, although RAM is not
full. With --turn the processes are used one after the other instead, like large programs
somebody switches between. The parent waits for all of them and writes down how and when
each one ended.
"""
import argparse
import mmap
import os
import random
import signal
import sys
import time

MIB = 1 << 20
PAGE = 4096


def work(args, number):
    block = mmap.mmap(-1, args.mib * MIB, mmap.MAP_PRIVATE | mmap.MAP_ANONYMOUS)
    # A part of every page is random, the rest is zero. That sets how well zram packs it.
    noise = int(PAGE * args.random)
    pages = args.mib * MIB // PAGE
    start = time.monotonic()
    for i in range(pages):
        block[i * PAGE:i * PAGE + noise] = os.urandom(noise)
        if i % 256 == 0:
            ahead = i / pages * args.fill - (time.monotonic() - start)
            if ahead > 0:
                time.sleep(ahead)
    hot = max(1, int(pages * args.hot))
    ends = time.monotonic() + args.seconds if args.seconds else None
    begin = start + args.fill + number * args.turn
    while args.turn:
        time.sleep(max(0.0, begin - time.monotonic()))
        for i in range(hot):
            block[i * PAGE] = (block[i * PAGE] + 1) % 256
        begin += args.procs * args.turn
    while ends is None or time.monotonic() < ends:
        for _ in range(256):
            at = random.randrange(hot) * PAGE
            block[at] = (block[at] + 1) % 256
        if args.rest:
            time.sleep(args.rest)
    while True:
        time.sleep(3600)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--procs", type=int, default=4)
    p.add_argument("--mib", type=int, default=300, help="size of each process")
    p.add_argument("--hot", type=float, default=1, help="share of it that is touched all the time")
    p.add_argument("--random", type=float, default=0.3, help="share of a page that cannot be compressed")
    p.add_argument("--fill", type=float, default=15, help="seconds the filling takes")
    p.add_argument("--rest", type=float, default=0, help="seconds of sleep after every 256 pages")
    p.add_argument("--seconds", type=float, default=0, help="stop touching after this long, 0 for never")
    p.add_argument("--turn", type=float, default=0, help="use one process after the other, a new one after this many seconds")
    p.add_argument("--log", default="/run/vmtest/hog.log")
    args = p.parse_args()
    kids = set()
    start = time.monotonic()
    for number in range(args.procs):
        pid = os.fork()
        if pid == 0:
            work(args, number)
        kids.add(pid)
    signal.signal(signal.SIGTERM, lambda *_: None)
    with open(args.log, "a", buffering=1) as log:
        log.write(f"start {args.procs} workers with {args.mib} MiB each\n")
        while kids:
            try:
                pid, status = os.wait()
            except InterruptedError:
                continue
            except ChildProcessError:
                break
            how = f"signal {os.WTERMSIG(status)}" if os.WIFSIGNALED(status) else f"exit {os.WEXITSTATUS(status)}"
            kids.discard(pid)
            log.write(f"worker {pid} ended by {how} after {time.monotonic() - start:.2f} s\n")
        log.write("all gone\n")


if __name__ == "__main__":
    sys.exit(main())
