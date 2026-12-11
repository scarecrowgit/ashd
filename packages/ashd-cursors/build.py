#!/usr/bin/env python3
"""Build the ashd Xcursor themes: build.py <manifest.json> <svg dir> <out dir>

For every theme of the manifest: recolour the SVGs, rasterise them at every size (and,
for the animated cursors, at every frame) with rsvg-convert, assemble each cursor with
xcursorgen, add the alias symlinks and write index.theme. Result:

    <out>/share/icons/ashd-<theme>/index.theme
    <out>/share/icons/ashd-<theme>/cursors/<name>             real cursors
    <out>/share/icons/ashd-<theme>/cursors/<alias> -> <name>  legacy X11 and hash names

Needs `rsvg-convert` and `xcursorgen` on PATH. No network, no other inputs.
"""
import json
import os
import re
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path


def scale_hotspot(v, size, grid):
    """Hotspot coordinate of the 32 px design grid at `size` px, rounded half up."""
    return int(v * size / grid + 0.5)


def recolour(svg, manifest, theme):
    base = manifest["themes"][manifest["base"]]
    new = manifest["themes"][theme]
    table = {base[k].lower(): new[k] for k in ("fill", "accent", "onAccent", "err")}
    return re.sub(r"#[0-9A-Fa-f]{6}", lambda m: table.get(m.group(0).lower(), m.group(0)), svg)


def frame_svg(svg, anim, k):
    """Frame k of an animated cursor: the <g class="spin"> groups turn 360/frames degrees per frame."""
    cx, cy = anim["center"]
    angle = 360.0 * k / anim["frames"]
    return svg.replace('<g class="spin">', f'<g transform="rotate({angle:g} {cx:g} {cy:g})">')


def static_svg(svg):
    return svg.replace('<g class="spin">', "<g>")


def rasterise(job):
    svg_path, png_path, size = job
    subprocess.run(
        ["rsvg-convert", "-f", "png", "-w", str(size), "-h", str(size), "-o", str(png_path), str(svg_path)],
        check=True,
    )


def main():
    manifest_path, svg_dir, out = map(Path, sys.argv[1:4])
    manifest = json.loads(manifest_path.read_text())
    grid, sizes = manifest["grid"], manifest["sizes"]
    cursors = manifest["cursors"]
    names = set(cursors)
    aliases = {}
    for name, c in cursors.items():
        for a in c["aliases"]:
            assert a not in names and a not in aliases, f"alias {a} is not unique"
            aliases[a] = name

    work = Path(tempfile.mkdtemp(prefix="ashd-cursors."))
    jobs = []
    plans = []  # (xcursorgen config, destination)
    for theme in manifest["themes"]:
        tdir = out / "share/icons" / f"ashd-{theme}"
        cdir = tdir / "cursors"
        cdir.mkdir(parents=True)
        (tdir / "index.theme").write_text(
            f"[Icon Theme]\nName=ashd-{theme}\nComment=ashd cursors, {theme} accent\nInherits={manifest['inherits']}\n"
        )
        for name, c in sorted(cursors.items()):
            src = recolour((svg_dir / f"{name}.svg").read_text(), manifest, theme)
            anim = c.get("animation")
            n = anim["frames"] if anim else 1
            lines = []
            for size in sizes:
                hx, hy = (scale_hotspot(v, size, grid) for v in c["hotspot"])
                for k in range(n):
                    stem = work / f"{theme}-{name}-{size}-{k:02d}"
                    svg_path, png_path = stem.with_suffix(".svg"), stem.with_suffix(".png")
                    svg_path.write_text(frame_svg(src, anim, k) if anim else static_svg(src))
                    jobs.append((svg_path, png_path, size))
                    delay = f" {anim['delayMs']}" if anim else ""
                    lines.append(f"{size} {hx} {hy} {png_path}{delay}")
            cfg = work / f"{theme}-{name}.cfg"
            cfg.write_text("\n".join(lines) + "\n")
            plans.append((cfg, cdir / name))
        for alias, target in aliases.items():
            os.symlink(target, cdir / alias)

    with ThreadPoolExecutor(max_workers=os.cpu_count() or 4) as pool:
        list(pool.map(rasterise, jobs))
    for cfg, dest in plans:
        subprocess.run(["xcursorgen", str(cfg), str(dest)], check=True)
    print(f"{len(manifest['themes'])} themes, {len(cursors)} cursors, {len(aliases)} aliases, {len(jobs)} images")


main()
