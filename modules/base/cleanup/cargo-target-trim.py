"""Trim a shared CARGO_TARGET_DIR.

Every compilation unit cargo produces is tagged with a 16-hex-digit hash:

  new build-dir layout   <profile>/build/<pkg>/<hash>/{fingerprint,out,...}
  old layout             <profile>/.fingerprint/<pkg>-<hash>/
                         <profile>/build/<pkg>-<hash>/
                         <profile>/deps/lib<pkg>-<hash>.{rlib,rmeta,d,...}

All paths that share (profile, hash) are removed together, fingerprint
included, so cargo sees the unit as missing and simply rebuilds it; an
output can never vanish under a fingerprint that still claims it is fresh.

Pass 1 drops units unused for --max-age days. Pass 2 drops the least
recently used units until the whole directory fits under --max-size,
never touching anything used within the last --min-age hours. A profile
whose cargo lock is held (a build is running) is skipped entirely.
"""

import argparse
import fcntl
import os
import re
import shutil
import sys
import time
from collections import defaultdict

HEX16 = re.compile(r"^[0-9a-f]{16}$")
TAGGED = re.compile(r"-([0-9a-f]{16})(?:\.|$)")
LOCKS = (".cargo-lock", ".cargo-build-lock", ".cargo-artifact-lock")


def walk_stats(path, seen):
    """(bytes, last use) of a file or tree; hard links are counted once."""
    size, last = 0, 0.0
    stack = [path]
    while stack:
        p = stack.pop()
        try:
            st = os.lstat(p)
        except FileNotFoundError:
            continue
        last = max(last, st.st_atime, st.st_mtime)
        if os.path.isdir(p) and not os.path.islink(p):
            try:
                stack.extend(e.path for e in os.scandir(p))
            except OSError:
                pass
        elif (st.st_dev, st.st_ino) not in seen:
            seen.add((st.st_dev, st.st_ino))
            size += st.st_blocks * 512
    return size, last


def profiles(root):
    """<root>/<profile> and <root>/<triple>/<profile> dirs holding a lock."""
    for cand in [root] + [e.path for e in os.scandir(root) if e.is_dir()]:
        for e in os.scandir(cand):
            if e.is_dir() and os.path.exists(os.path.join(e.path, ".cargo-lock")):
                yield e.path


def lock(profile):
    """Take every cargo lock in the profile without blocking, or None."""
    held = []
    for name in LOCKS:
        p = os.path.join(profile, name)
        if not os.path.exists(p):
            continue
        fd = os.open(p, os.O_RDWR)
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            os.close(fd)
            for h in held:
                os.close(h)
            return None
        held.append(fd)
    return held


def units(profile):
    """{hash: [paths]} for every hash-tagged unit in the profile."""
    out = defaultdict(list)

    def ls(sub):
        d = os.path.join(profile, sub)
        return list(os.scandir(d)) if os.path.isdir(d) else []

    for e in ls("build"):
        m = TAGGED.search(e.name)
        if m:
            out[m.group(1)].append(e.path)
        elif e.is_dir():
            for h in os.scandir(e.path):
                if HEX16.match(h.name):
                    out[h.name].append(h.path)
    for sub in (".fingerprint", "deps"):
        for e in ls(sub):
            m = TAGGED.search(e.name)
            if m:
                out[m.group(1)].append(e.path)
    return out


def remove(path):
    if os.path.isdir(path) and not os.path.islink(path):
        shutil.rmtree(path, ignore_errors=True)
    else:
        try:
            os.unlink(path)
        except FileNotFoundError:
            pass


def gib(n):
    return f"{n / 2**30:.1f} GiB"


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("root")
    ap.add_argument("--max-age", type=float, default=14, help="days")
    ap.add_argument("--max-size", type=float, default=20, help="GiB")
    ap.add_argument("--min-age", type=float, default=6, help="hours")
    ap.add_argument("--dry-run", action="store_true")
    a = ap.parse_args()

    if not os.path.isdir(a.root):
        return 0
    now = time.time()
    stale_before = now - a.max_age * 86400
    keep_after = now - a.min_age * 3600
    cap = a.max_size * 2**30

    held, cands = [], []
    for prof in profiles(a.root):
        fds = lock(prof)
        if fds is None:
            print(f"skip {prof}: cargo is running")
            continue
        held += fds
        seen = set()
        for h, paths in units(prof).items():
            size = last = 0
            for p in paths:
                s, t = walk_stats(p, seen)
                size, last = size + s, max(last, t)
            cands.append((last, size, prof, h, paths))

    total, _ = walk_stats(a.root, set())
    start = total
    verb = "would drop" if a.dry_run else "drop"

    cands.sort()
    for last, size, prof, h, paths in cands:
        aged = last < stale_before
        over = total > cap and last < keep_after
        if not (aged or over):
            continue
        why = "stale" if aged else "lru"
        rel = os.path.relpath(prof, a.root)
        print(f"{verb} {rel} {h} {gib(size)} ({why})")
        if not a.dry_run:
            for p in paths:
                remove(p)
        total -= size

    for fd in held:
        os.close(fd)
    print(f"{a.root}: {gib(start)} -> {gib(total)} (cap {gib(cap)})")
    if total > cap:
        print("still over the cap: everything left was used recently")
    return 0


if __name__ == "__main__":
    sys.exit(main())
