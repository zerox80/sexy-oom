#!/usr/bin/env python3
"""Writes down available RAM and the memory stall time of the kernel, 50 times per second.

Usage: monitor.py OUTFILE. SIGTERM ends it with a summary and the course per quarter second.
"""
import signal
import sys
import time

stop = False


def end(*_):
    global stop
    stop = True


def read():
    avail = 0
    with open("/proc/meminfo") as f:
        for line in f:
            if line.startswith("MemAvailable:"):
                avail = int(line.split()[1])
                break
    stall = {}
    try:
        with open("/proc/pressure/memory") as f:
            for line in f:
                parts = line.split()
                stall[parts[0]] = int(parts[4].split("=")[1])
    except OSError:
        pass
    return time.monotonic(), avail / 1024, stall.get("some", 0) / 1e6, stall.get("full", 0) / 1e6


signal.signal(signal.SIGTERM, end)
rows = []
while not stop:
    rows.append(read())
    time.sleep(0.02)
rows.append(read())
first, last = rows[0], rows[-1]
low = min(rows, key=lambda r: r[1])
with open(sys.argv[1], "w") as out:
    out.write(f"lowest {low[1]:.0f} MiB available after {low[0] - first[0]:.2f} s\n")
    out.write(f"stall some {last[2] - first[2]:.3f} s, full {last[3] - first[3]:.3f} s\n")
    out.write("course per 0.25 s in MiB:")
    steps = []
    mark = first[0]
    for row in rows:
        if row[0] >= mark:
            steps.append(row)
            mark += 0.25
    out.write("".join(f" {row[1]:.0f}" for row in steps))
    out.write("\nstalled per 0.25 s in ms:")
    out.write("".join(f" {(b[2] - a[2]) * 1000:.0f}" for a, b in zip(steps, steps[1:])))
    out.write("\nof that with everything standing still:")
    out.write("".join(f" {(b[3] - a[3]) * 1000:.0f}" for a, b in zip(steps, steps[1:])))
    out.write("\n")
