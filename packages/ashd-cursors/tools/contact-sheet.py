#!/usr/bin/env python3
"""Contact sheets of the built themes, read back from the Xcursor files (not from the SVGs).

    contact-sheet.py <package out> <out dir> [--size 64]

Writes <out dir>/<theme>.png: all cursors of the manifest on a dark and a white background,
the hotspot as a red dot, a label under each tile (needs ImageMagick `magick` on PATH for
the labels and the montage). `wait` and `progress` are shown at frame 0.
"""
import json
import struct
import subprocess
import sys
import tempfile
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
FONT = subprocess.run(["fc-match", "-f", "%{file}", "monospace"], capture_output=True, text=True).stdout or "DejaVu-Sans"
BGS = {"dark": (0x11, 0x11, 0x10), "white": (0xFF, 0xFF, 0xFF)}


def read_image(path, size):
    data = Path(path).read_bytes()
    ntoc = struct.unpack_from("<I", data, 12)[0]
    for i in range(ntoc):
        ctype, subtype, pos = struct.unpack_from("<III", data, 16 + 12 * i)
        if ctype == 0xFFFD0002 and subtype == size:
            w, h, xhot, yhot, _d = struct.unpack_from("<5I", data, pos + 16)
            return w, h, xhot, yhot, data[pos + 36 : pos + 36 + 4 * w * h]
    raise SystemExit(f"{path}: no image of size {size}")


def write_png(path, w, h, rgb):
    raw = b"".join(b"\0" + bytes(rgb[y * w * 3 : (y + 1) * w * 3]) for y in range(h))
    chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    Path(path).write_bytes(
        b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")
    )


def tile(px, w, h, xhot, yhot, bg, cell):
    out = bytearray(bytes(bg) * (cell * cell))
    ox, oy = (cell - w) // 2, (cell - h) // 2
    for y in range(h):
        for x in range(w):
            b, g, r, a = px[4 * (y * w + x) : 4 * (y * w + x) + 4]  # premultiplied BGRA
            o = 3 * ((oy + y) * cell + ox + x)
            for k, c in enumerate((r, g, b)):
                out[o + k] = min(255, c + out[o + k] * (255 - a) // 255)
    for dy in (-1, 0, 1):
        for dx in (-1, 0, 1):
            o = 3 * ((oy + yhot + dy) * cell + ox + xhot + dx)
            out[o : o + 3] = bytes((0xE0, 0x20, 0x20))
    return out


def main():
    out, dest = Path(sys.argv[1]), Path(sys.argv[2])
    size = int(sys.argv[sys.argv.index("--size") + 1]) if "--size" in sys.argv else 64
    manifest = json.loads((HERE / "manifest.json").read_text())
    cell = size + 24
    dest.mkdir(parents=True, exist_ok=True)
    for theme in manifest["themes"]:
        with tempfile.TemporaryDirectory() as tmp:
            sheets = []
            for bgname, bg in BGS.items():
                files = []
                for name in manifest["cursors"]:
                    w, h, xh, yh, px = read_image(out / f"share/icons/ashd-{theme}/cursors/{name}", size)
                    f = Path(tmp) / f"{bgname}-{name}.png"
                    write_png(f, cell, cell, tile(px, w, h, xh, yh, bg, cell))
                    files += ["-label", name, str(f)]
                sheet = Path(tmp) / f"{bgname}.png"
                subprocess.run(
                    ["magick", "montage", "-background", "#%02x%02x%02x" % bg, "-fill", "#808080" if bgname == "dark" else "#303030",
                     "-font", FONT, "-pointsize", "12", "-tile", "9x3", "-geometry", f"+4+4", *files, str(sheet)],
                    check=True,
                )
                sheets.append(str(sheet))
            subprocess.run(["magick", *sheets, "-append", str(dest / f"{theme}.png")], check=True)
            print(dest / f"{theme}.png")


main()
