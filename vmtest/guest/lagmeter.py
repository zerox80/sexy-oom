#!/usr/bin/env python3
"""Stands in for a desktop program and measures how long it freezes.

It wakes up every 10 ms, touches a bit of its own memory and allocates a little every
100 ms. A wake-up that comes late is a freeze the user would see.
Usage: lagmeter.py OUTFILE [WORKING_SET_MIB]. SIGTERM ends it with a summary.
"""
import os
import random
import signal
import sys
import time

TICK = 0.01
stop = False


def end(*_):
    global stop
    stop = True


signal.signal(signal.SIGTERM, end)
size = int(sys.argv[2]) if len(sys.argv) > 2 else 150
# Filled piece by piece: built in one go it would take twice its size for a moment.
block = os.urandom(1 << 20)
work = bytearray(size << 20)
for piece in range(size):
    work[piece << 20:(piece + 1) << 20] = block
    time.sleep(0.004)
pages = len(work) // 4096
worst = total = 0.0
late = 0
ticks = 0
due = time.monotonic() + TICK
while not stop:
    time.sleep(max(0.0, due - time.monotonic()))
    for _ in range(32):
        index = random.randrange(pages) * 4096
        work[index] = (work[index] + 1) % 256
    if ticks % 10 == 0:
        fresh = bytearray(2 << 20)
        fresh[::4096] = b"\1" * (len(fresh) // 4096)
    behind = time.monotonic() - due
    if behind > 0.02:
        late += 1
        total += behind
    worst = max(worst, behind)
    ticks += 1
    due = max(due + TICK, time.monotonic())
with open(sys.argv[1], "w") as out:
    out.write(f"longest freeze {worst * 1000:.0f} ms, frozen {total:.2f} s in total, {late} late of {ticks} wake-ups\n")
