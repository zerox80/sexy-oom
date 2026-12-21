#!/usr/bin/env python3
"""Stands in for an ordinary program: takes memory that compresses well and keeps it.

Usage: holder.py MIB
"""
import os
import sys
import time

size = int(sys.argv[1]) << 20
kept = bytearray(os.urandom(64) * (size // 64))
while True:
    time.sleep(3600)
