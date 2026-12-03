#!/usr/bin/env python3
"""Generates the placeholder NumTacStudio app icon (1024x1024 RGBA PNG).

Pure standard library: no Pillow needed. Re-run only if the mark changes;
the real icon set is produced from this file by `npx tauri icon`.
"""

import struct
import zlib

W = H = 1024


def clamp(value, lo=0.0, hi=1.0):
    return lo if value < lo else hi if value > hi else value


def rounded_rect_cov(x, y, x0, y0, x1, y1, r):
    """Antialiased coverage of a rounded rectangle at pixel centre (x, y)."""
    cx = min(max(x, x0 + r), x1 - r)
    cy = min(max(y, y0 + r), y1 - r)
    d = ((x - cx) ** 2 + (y - cy) ** 2) ** 0.5 - r
    return clamp(0.5 - d)


def blend(dst, offset, src, alpha):
    for i in range(3):
        dst[offset + i] = int(round(dst[offset + i] * (1 - alpha) + src[i] * alpha))


def main():
    pixels = bytearray(W * H * 4)

    # Card geometry: 76 px margin, 190 px corner radius.
    m, radius = 76, 190
    x0, y0, x1, y1 = m, m, W - m, H - m

    for y in range(H):
        for x in range(W):
            px = x + 0.5
            py = y + 0.5
            cov = rounded_rect_cov(px, py, x0, y0, x1, y1, radius)
            offset = (y * W + x) * 4
            if cov <= 0.0:
                continue
            t = (px + py) / (2.0 * W)
            bg = (
                int(round(43 + (23 - 43) * t)),
                int(round(58 + (184 - 58) * t)),
                int(round(143 + (166 - 143) * t)),
            )
            pixels[offset] = bg[0]
            pixels[offset + 1] = bg[1]
            pixels[offset + 2] = bg[2]
            pixels[offset + 3] = int(round(255 * cov))

            # Three stage bars, lighter with each row.
            for index, (bar_x1, alpha) in enumerate(
                ((738, 0.95), (660, 0.72), (582, 0.52))
            ):
                bar_y0 = 322 + index * 148
                bar_y1 = bar_y0 + 84
                bar_cov = rounded_rect_cov(px, py, 286, bar_y0, bar_x1, bar_y1, 42)
                if bar_cov > 0.0:
                    blend(pixels, offset, (255, 255, 255), bar_cov * alpha * cov)

    raw = bytearray()
    stride = W * 4
    for y in range(H):
        raw.append(0)
        raw += pixels[y * stride : (y + 1) * stride]

    def chunk(tag, data):
        return (
            struct.pack(">I", len(data))
            + tag
            + data
            + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    header = struct.pack(">IIBBBBB", W, H, 8, 6, 0, 0, 0)
    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(bytes(raw), 9))
        + chunk(b"IEND", b"")
    )
    with open("assets/icon-source.png", "wb") as handle:
        handle.write(png)
    print(f"wrote assets/icon-source.png ({len(png)} bytes)")


if __name__ == "__main__":
    main()
