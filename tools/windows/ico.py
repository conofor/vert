#!/usr/bin/env python3
"""Puts PNG images into one Windows icon (.ico).

    python3 -I tools/windows/ico.py <out.ico> <image.png> [<image.png> ...]

Windows has read PNG-compressed entries of any size since Vista. The images
must be square, up to 256 by 256, 8-bit RGB or RGBA; their sizes are taken from
the PNG headers. Give them from the smallest to the largest.

The icon of vert.exe is made this way from drawings of the mark (the
`VERT_GUI_ICON_SIZE` hook of the `dev` feature renders any side).
"""
from __future__ import annotations

import struct
import sys

PNG = b"\x89PNG\r\n\x1a\n"


def main(argv: list[str]) -> None:
    if len(argv) < 4:
        raise SystemExit(__doc__)
    out, images = argv[1], argv[2:]
    entries = []
    data = []
    offset = 6 + 16 * len(images)  # the header and one directory entry per image
    for path in images:
        with open(path, "rb") as f:
            png = f.read()
        if png[:8] != PNG or png[12:16] != b"IHDR":
            raise SystemExit(f"{path}: not a PNG file")
        width, height, depth, colour = struct.unpack(">IIBB", png[16:26])
        if width != height or not 1 <= width <= 256:
            raise SystemExit(f"{path}: {width}x{height} is not a square up to 256")
        if depth != 8 or colour not in (2, 6):
            raise SystemExit(f"{path}: must be 8-bit RGB or RGBA")
        # width and height: 0 means 256; one plane, 32 bits per pixel.
        entries.append(
            struct.pack("<BBBBHHII", width % 256, height % 256, 0, 0, 1, 32, len(png), offset)
        )
        data.append(png)
        offset += len(png)
    with open(out, "wb") as f:
        f.write(struct.pack("<HHH", 0, 1, len(images)) + b"".join(entries) + b"".join(data))
    print(f"{out}: {len(images)} images, {offset} bytes")


if __name__ == "__main__":
    main(sys.argv)
