#!/usr/bin/env python3
"""Verify the built themes: check.py <package out> <manifest.json> <svg dir>

Parses the Xcursor files themselves and asserts, for every theme of the manifest:
  * all cursors exist as regular files, every alias is a symlink that resolves to its cursor,
    and nothing else is in cursors/;
  * every cursor has images at the nominal sizes 24, 32, 48 and 64, each size x size;
  * the hotspots equal the board's values scaled to the size (round half up);
  * wait and progress have 12 frames per size with a 50 ms delay, all others one frame;
  * the accent colour of the theme is in the pixels of exactly the cursors whose SVG uses it
    (the board's rule: accent only where something is happening), the err colour likewise;
  * index.theme names the theme and inherits Adwaita.
Prints the counts; exit status 1 on any failure.
"""
import json
import os
import struct
import sys
from pathlib import Path


def parse_xcursor(path):
    data = Path(path).read_bytes()
    magic, header, _version, ntoc = struct.unpack_from("<4sIII", data, 0)
    assert magic == b"Xcur" and header == 16, "not an Xcursor file"
    images = []
    for i in range(ntoc):
        ctype, subtype, pos = struct.unpack_from("<III", data, 16 + 12 * i)
        if ctype != 0xFFFD0002:
            continue
        chdr, ctype2, nominal, _ver, w, h, xhot, yhot, delay = struct.unpack_from("<9I", data, pos)
        assert chdr == 36 and ctype2 == ctype and nominal == subtype
        pixels = data[pos + 36 : pos + 36 + 4 * w * h]
        assert len(pixels) == 4 * w * h
        images.append({"nominal": nominal, "w": w, "h": h, "xhot": xhot, "yhot": yhot, "delay": delay, "px": pixels})
    return images


def has_colour(img, rgb, tol=10):
    """A fully opaque pixel within tol of rgb (pixels are ARGB little endian, i.e. B G R A bytes)."""
    px = img["px"]
    r, g, b = rgb
    for i in range(0, len(px), 4):
        if px[i + 3] == 255 and abs(px[i] - b) <= tol and abs(px[i + 1] - g) <= tol and abs(px[i + 2] - r) <= tol:
            return True
    return False


def rgb(hexstr):
    return tuple(int(hexstr[i : i + 2], 16) for i in (1, 3, 5))


def main():
    out, manifest_path, svg_dir = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
    m = json.loads(manifest_path.read_text())
    grid, sizes = m["grid"], m["sizes"]
    base = m["themes"][m["base"]]
    errors = []
    counts = dict(themes=0, cursors=0, aliases=0, images=0, hotspots=0, animated=0, accents=0)

    def fail(msg):
        errors.append(msg)

    for theme, colours in m["themes"].items():
        tdir = out / "share/icons" / f"ashd-{theme}"
        counts["themes"] += 1
        index = (tdir / "index.theme").read_text().splitlines()
        if f"Name=ashd-{theme}" not in index or f"Inherits={m['inherits']}" not in index:
            fail(f"{theme}: index.theme lacks Name or Inherits={m['inherits']}")
        cdir = tdir / "cursors"
        expected = set(m["cursors"])
        aliases = {a: n for n, c in m["cursors"].items() for a in c["aliases"]}
        present = set(os.listdir(cdir))
        if present != expected | set(aliases):
            fail(
                f"{theme}: cursors/ differs: missing {sorted((expected | set(aliases)) - present)} "
                f"extra {sorted(present - expected - set(aliases))}"
            )
        for alias, target in aliases.items():
            p = cdir / alias
            if not p.is_symlink() or os.readlink(p) != target or not (cdir / target).is_file():
                fail(f"{theme}: alias {alias} does not resolve to {target}")
            else:
                counts["aliases"] += 1
        for name, c in m["cursors"].items():
            p = cdir / name
            if not p.is_file() or p.is_symlink():
                fail(f"{theme}/{name}: missing")
                continue
            counts["cursors"] += 1
            imgs = parse_xcursor(p)
            anim = c.get("animation")
            frames = anim["frames"] if anim else 1
            if anim:
                counts["animated"] += 1
            if sorted({i["nominal"] for i in imgs}) != sorted(sizes):
                fail(f"{theme}/{name}: nominal sizes {sorted({i['nominal'] for i in imgs})}")
            for size in sizes:
                at = [i for i in imgs if i["nominal"] == size]
                if len(at) != frames:
                    fail(f"{theme}/{name}@{size}: {len(at)} frames, expected {frames}")
                for i in at:
                    counts["images"] += 1
                    hx, hy = (int(v * size / grid + 0.5) for v in c["hotspot"])
                    if (i["w"], i["h"]) != (size, size):
                        fail(f"{theme}/{name}@{size}: image is {i['w']}x{i['h']}")
                    if (i["xhot"], i["yhot"]) != (hx, hy):
                        fail(f"{theme}/{name}@{size}: hotspot {(i['xhot'], i['yhot'])}, expected {(hx, hy)}")
                    else:
                        counts["hotspots"] += 1
                    # xcursorgen gives single images its default delay (50); it means nothing there
                    if anim and i["delay"] != anim["delayMs"]:
                        fail(f"{theme}/{name}@{size}: delay {i['delay']}, expected {anim['delayMs']}")
                    if not any(i["px"][3::4]):
                        fail(f"{theme}/{name}@{size}: empty image")
            # accent / err only where the shapes use them
            svg = (svg_dir / f"{name}.svg").read_text().lower()
            big = [i for i in imgs if i["nominal"] == max(sizes)][0]
            for key in ("accent", "err"):
                uses = base[key].lower() in svg
                has = has_colour(big, rgb(colours[key]))
                if uses != has:
                    fail(f"{theme}/{name}: {key} {colours[key]} {'missing from' if uses else 'present in'} the pixels")
                elif uses:
                    counts["accents"] += 1
    print(
        "{themes} themes, {cursors} cursors, {aliases} alias symlinks, {images} images, "
        "{hotspots} hotspots checked, {animated} animated cursors, {accents} accent/err colour checks".format(**counts)
    )
    for e in errors:
        print("FAIL", e)
    print(f"{len(errors)} failures")
    sys.exit(1 if errors else 0)


main()
