#!/usr/bin/env python3
"""Extract the cursor shapes from the design board (docs/design/pages/det-16-...html).

    extract-board.py            write svg/<name>.svg and verify manifest.json against the board
    extract-board.py --check    only compare (exit 1 on any difference)

The board draws every cursor as an inline <svg viewBox="0 0 32 32"> in the Ash colours, with
the hotspot printed under the tile (and drawn as a red dot over the 64 px tile, which is
what the hotspots are read from: the label of `wait` and `progress` says "12 fr"). The shapes
are copied verbatim; the only things changed are

  * the shadow filter, which every board SVG repeats under a unique id, is written once
    per file under the id `shadow` (same primitives and values);
  * in wait.svg and progress.svg the elements that spin (the ring's arc, the badge's circle
    and arc) are wrapped in `<g class="spin">`, which build.py turns into a rotation about
    the centre given in manifest.json for each of the 12 frames. The board spins the whole
    <svg> with a CSS animation instead, which would also turn the shadow.
"""
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
BOARD = HERE.parents[1] / "docs/design/pages/det-16-cursors-hover-to-try.html"

SHADOW = """<defs>
    <filter id="shadow" x="-30%" y="-30%" width="160%" height="160%">
      <feGaussianBlur in="SourceAlpha" stdDeviation=".9"/>
      <feOffset dy=".9" result="b"/>
      <feComponentTransfer><feFuncA type="linear" slope=".35"/></feComponentTransfer>
      <feMerge><feMergeNode/><feMergeNode in="SourceGraphic"/></feMerge>
    </filter>
  </defs>"""

# Elements of the animated cursors that rotate (matched on their `d` / circle attributes).
SPIN = {
    "wait": [r'<path d="M16\.00 7\.50 A8\.5 8\.5 0 0 1 24\.50 16\.00"[^>]*/>'],
    "progress": [
        r'<circle cx="23\.5" cy="24" r="4\.6"[^>]*/>',
        r'<path d="M23\.50 19\.40 A4\.6 4\.6 0 0 1 28\.10 24\.00"[^>]*/>',
    ],
}


def board_svgs(text):
    """name -> inner markup of the Ash 64 px tile, in board order."""
    out = {}
    for name, attrs, body in re.findall(r'<svg[^>]*aria-label="([^"]*) cursor"([^>]*)>(.*?)</svg>', text, flags=re.S):
        if 'width="64"' not in attrs or name in out:
            continue
        g = re.search(r"<g filter=\"url\(#sh-[^)]*\)\">(.*)</g>", body, flags=re.S).group(1)
        g = re.sub(r">\s*</(path|circle|rect|line|polyline|polygon|ellipse)>", "/>", g)
        g = re.sub(r"\s*\n\s*", "\n    ", g.strip())
        out[name] = g
    return out


def board_hotspots(text):
    """name -> (x, y) from the red dot over the 64 px tile (dot is 4 px, so +2; 64 px = 2 grid units per px)."""
    out = {}
    for name, x, y in re.findall(
        r'\[?<svg[^>]*aria-label="([^"]*) cursor"[^>]*width="64"[^>]*>.*?</svg>\s*'
        r'<span aria-hidden="true" style="position: absolute; left: ([\d.]+)px; top: ([\d.]+)px',
        text,
        flags=re.S,
    ):
        out[name] = ((float(x) + 2) / 2, (float(y) + 2) / 2)
    return out


def render(name, inner):
    if name in SPIN:
        for pat in SPIN[name]:
            inner, n = re.subn(pat, lambda m: '<g class="spin">' + m.group(0) + "</g>", inner)
            assert n == 2, (name, pat, n)  # outline pass + fill pass
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32" width="32" height="32">
  {SHADOW}
  <g filter="url(#shadow)">
    {inner}
  </g>
</svg>
"""


def main():
    check = "--check" in sys.argv
    text = BOARD.read_text()
    svgs = board_svgs(text)
    dots = board_hotspots(text)
    manifest = json.loads((HERE / "manifest.json").read_text())
    bad = 0
    if set(svgs) != set(manifest["cursors"]):
        print("cursor sets differ:", sorted(set(svgs) ^ set(manifest["cursors"])))
        bad += 1
    for name, inner in sorted(svgs.items()):
        want = render(name, inner)
        f = HERE / "svg" / f"{name}.svg"
        if check:
            if not f.exists() or f.read_text() != want:
                print("DIFF", f.name)
                bad += 1
        else:
            f.write_text(want)
        hot = tuple(manifest["cursors"].get(name, {}).get("hotspot", ()))
        if hot != dots[name]:
            print(f"HOTSPOT {name}: manifest {hot} board {dots[name]}")
            bad += 1
    print(f"{len(svgs)} cursors, {len(dots)} hotspots, {bad} differences")
    sys.exit(1 if bad else 0)


main()
