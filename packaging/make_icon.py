#!/usr/bin/env python3
"""Draw the procedural NUCLEON app icon: assets/icon.png, assets/icon.ico, assets/icon.icns.

Pure Python (no PIL). Run from the repository root:
    python3 packaging/make_icon.py
"""
import math
import os
import shutil
import struct
import subprocess
import sys
import zlib

BIG = 1024  # master size; every icon size is a power-of-two block average of it


def render_big():
    """Return RGBA bytes of the 1024 x 1024 master icon."""
    w = BIG
    buf = bytearray(w * w * 4)

    def blend(x, y, rgb, cov):
        if x < 0 or y < 0 or x >= w or y >= w or cov <= 0.0:
            return
        cov = min(cov, 1.0)
        i = (y * w + x) * 4
        inv = 1.0 - cov
        buf[i] = int(buf[i] * inv + rgb[0] * cov)
        buf[i + 1] = int(buf[i + 1] * inv + rgb[1] * cov)
        buf[i + 2] = int(buf[i + 2] * inv + rgb[2] * cov)
        buf[i + 3] = int(buf[i + 3] * inv + 255 * cov)

    def rounded_rect(cx, cy, hw, hh, r, rgb):
        x0 = max(0, int((cx - hw - 0.01) * w))
        x1 = min(w, int((cx + hw + 0.01) * w) + 2)
        y0 = max(0, int((cy - hh - 0.01) * w))
        y1 = min(w, int((cy + hh + 0.01) * w) + 2)
        for y in range(y0, y1):
            for x in range(x0, x1):
                u = (x + 0.5) / w - cx
                v = (y + 0.5) / w - cy
                qx = abs(u) - (hw - r)
                qy = abs(v) - (hh - r)
                d = math.hypot(max(qx, 0.0), max(qy, 0.0)) + min(max(qx, qy), 0.0) - r
                blend(x, y, rgb, min(0.5 - d * w, 1.0))

    def ring(cx, cy, r, thick, a0, a1, rgb):
        outer = r + thick * 0.5
        inner = r - thick * 0.5
        x0 = max(0, int((cx - outer - 0.01) * w))
        x1 = min(w, int((cx + outer + 0.01) * w) + 2)
        y0 = max(0, int((cy - outer - 0.01) * w))
        y1 = min(w, int((cy + outer + 0.01) * w) + 2)
        for y in range(y0, y1):
            for x in range(x0, x1):
                dx = (x + 0.5) / w - cx
                dy = (y + 0.5) / w - cy
                d = math.hypot(dx, dy)
                if d < inner - 0.01 or d > outer + 0.01:
                    continue
                ang = math.degrees(math.atan2(dx, -dy))  # 0 = up, clockwise
                if ang < a0 or ang > a1:
                    continue
                cov = min((outer - d) * w + 0.5, 1.0) * min((d - inner) * w + 0.5, 1.0)
                blend(x, y, rgb, cov)

    # Background: dark rounded tile with a faint radial glow, in one pass.
    bg = (18, 20, 16)
    glow_rgb = (34, 36, 28)
    corner = 0.20
    for y in range(w):
        v = (y + 0.5) / w - 0.5
        for x in range(w):
            u = (x + 0.5) / w - 0.5
            qx = abs(u) - (0.5 - corner)
            qy = abs(v) - (0.5 - corner)
            d = math.hypot(max(qx, 0.0), max(qy, 0.0)) + min(max(qx, qy), 0.0) - corner
            cov = max(0.0, min(0.5 - d * w, 1.0))
            if cov <= 0.0:
                continue
            dist = math.hypot(u, v)
            glow = max(0.0, 1.0 - dist / 0.75)
            k = glow * glow
            i = (y * w + x) * 4
            buf[i] = int(bg[0] + glow_rgb[0] * k)
            buf[i + 1] = int(bg[1] + glow_rgb[1] * k)
            buf[i + 2] = int(bg[2] + glow_rgb[2] * k)
            buf[i + 3] = int(255 * cov)

    cream = (226, 214, 188)
    orange = (222, 128, 54)
    dim = (120, 112, 92)
    dark = (26, 27, 22)

    # Gauge ring and orange danger arc.
    ring(0.5, 0.5, 0.385, 0.026, -180.0, 180.0, cream)
    ring(0.5, 0.5, 0.385, 0.040, 62.0, 118.0, orange)

    # Tick marks.
    for k in range(12):
        if k % 3 == 0:
            continue
        a = math.radians(k * 30.0)
        rounded_rect(0.5 + math.sin(a) * 0.325, 0.5 - math.cos(a) * 0.325, 0.012, 0.012, 0.005, dim)

    # Reactor channel lattice: 4 x 4 cells, center four in orange.
    pitch = 0.155
    half = 0.085
    for iy in range(4):
        for ix in range(4):
            cx_ = -1.5 + ix
            cy_ = -1.5 + iy
            rgb = orange if abs(cx_) <= 0.5 and abs(cy_) <= 0.5 else cream
            rounded_rect(0.5 + cx_ * pitch, 0.5 + cy_ * pitch, half, half, 0.028, rgb)
    for iy in range(4):
        for ix in range(4):
            cx_ = -1.5 + ix
            cy_ = -1.5 + iy
            rounded_rect(0.5 + cx_ * pitch, 0.5 + cy_ * pitch, 0.022, 0.022, 0.022, dark)

    return buf


def downsample(buf, src, dst):
    """Box-average an RGBA buffer from src x src down to dst x dst."""
    f = src // dst
    out = bytearray(dst * dst * 4)
    n = f * f
    for y in range(dst):
        for x in range(dst):
            r = g = b = a = 0
            for dy in range(f):
                row = (y * f + dy) * src * 4 + x * f * 4
                for dx in range(f):
                    i = row + dx * 4
                    r += buf[i]
                    g += buf[i + 1]
                    b += buf[i + 2]
                    a += buf[i + 3]
            o = (y * dst + x) * 4
            out[o] = r // n
            out[o + 1] = g // n
            out[o + 2] = b // n
            out[o + 3] = a // n
    return bytes(out)


def png_bytes(rgba, size):
    def chunk(kind, data):
        c = struct.pack(">I", len(data)) + kind + data
        return c + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)

    raw = bytearray()
    stride = size * 4
    for y in range(size):
        raw.append(0)
        raw.extend(rgba[y * stride : (y + 1) * stride])
    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(raw), 9))
        + chunk(b"IEND", b"")
    )


def ico_bytes(images):
    """images: list of (size, rgba). Writes a classic 32-bit BMP ICO (NSIS-compatible)."""
    blobs = []
    for size, rgba in images:
        header = struct.pack(
            "<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, size * size * 4, 0, 0, 0, 0
        )
        xor = bytearray()
        for y in range(size - 1, -1, -1):
            row = rgba[y * size * 4 : (y + 1) * size * 4]
            for x in range(size):
                r, g, b, a = row[x * 4 : x * 4 + 4]
                xor += bytes((b, g, r, a))
        mask_row = ((size + 31) // 32) * 4
        blobs.append(header + bytes(xor) + bytes(mask_row * size))
    out_header = struct.pack("<HHH", 0, 1, len(images))
    offset = 6 + 16 * len(images)
    entries = b""
    data = b""
    for (size, _), blob in zip(images, blobs):
        wh = 0 if size >= 256 else size
        entries += struct.pack("<BBBBHHII", wh, wh, 0, 0, 1, 32, len(blob), offset)
        offset += len(blob)
        data += blob
    return out_header + entries + data


def main():
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    assets = os.path.join(root, "assets")
    master = render_big()
    pngs = {}
    for s in (16, 32, 48, 64, 128, 256, 512):
        pngs[s] = png_bytes(downsample(master, BIG, s), s)
    with open(os.path.join(assets, "icon.png"), "wb") as f:
        f.write(pngs[512])
    with open(os.path.join(assets, "icon.ico"), "wb") as f:
        f.write(ico_bytes([(s, downsample(master, BIG, s)) for s in (16, 32, 48, 64)]))
    print("wrote assets/icon.png, assets/icon.ico")

    if sys.platform == "darwin" and shutil.which("iconutil"):
        iconset = os.path.join(root, "target", "icon.iconset")
        shutil.rmtree(iconset, ignore_errors=True)
        os.makedirs(iconset)
        names = {
            16: "icon_16x16.png",
            32: ("icon_16x16@2x.png", "icon_32x32.png"),
            128: "icon_128x128.png",
            256: ("icon_128x128@2x.png", "icon_256x256.png"),
            512: "icon_256x256@2x.png",
        }
        for s, name in names.items():
            for n in (name if isinstance(name, tuple) else (name,)):
                with open(os.path.join(iconset, n), "wb") as f:
                    f.write(pngs[s])
        subprocess.run(
            ["iconutil", "-c", "icns", iconset, "-o", os.path.join(assets, "icon.icns")],
            check=True,
        )
        print("wrote assets/icon.icns")
    else:
        print("iconutil not found: assets/icon.icns not refreshed")


if __name__ == "__main__":
    main()
