#!/usr/bin/env python3
"""Draw the showcase mod's icons as PNG files (no copied art).

Run from anywhere: `python3 showcase/tools/make_icons.py`. Writes
`showcase/icons/focus/*.png` (95x85, focus icons) and
`showcase/icons/ideas/*.png` (64x64, national spirit pictures).
Only the standard library is used: every pixel is computed from simple
shapes with 4x4 supersampling for smooth edges.
"""

import math
import os
import struct
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
SS = 4  # supersampling factor

BLACK = (24, 22, 20)
YELLOW = (250, 210, 30)
RED = (220, 40, 40)
GOLD = (214, 170, 60)
STEEL = (150, 160, 170)
DARK_STEEL = (70, 78, 88)
BLUE = (40, 90, 170)
WATER = (70, 140, 210)
STONE = (165, 150, 120)
GREEN = (60, 130, 70)
WHITE = (240, 240, 235)


def png(path, width, height, pixels):
    """Write RGBA `pixels` (list of rows of (r, g, b, a)) as a PNG file."""
    raw = bytearray()
    for row in pixels:
        raw.append(0)
        for r, g, b, a in row:
            raw += bytes((r, g, b, a))

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body) & 0xFFFFFFFF)

    header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    data = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
    data += chunk(b"IDAT", zlib.compress(bytes(raw), 9)) + chunk(b"IEND", b"")
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(data)


# Shapes: functions (x, y) -> bool in icon coordinates (floats).


def circle(cx, cy, r):
    return lambda x, y: (x - cx) ** 2 + (y - cy) ** 2 <= r * r


def ring(cx, cy, r_out, r_in):
    return lambda x, y: r_in * r_in <= (x - cx) ** 2 + (y - cy) ** 2 <= r_out * r_out


def rect(x0, y0, x1, y1):
    return lambda x, y: x0 <= x <= x1 and y0 <= y <= y1


def polygon(points):
    def inside(x, y):
        hit = False
        n = len(points)
        for i in range(n):
            x0, y0 = points[i]
            x1, y1 = points[(i + 1) % n]
            if (y0 > y) != (y1 > y) and x < (x1 - x0) * (y - y0) / (y1 - y0) + x0:
                hit = not hit
        return hit

    return inside


def gear(cx, cy, r, teeth, depth):
    def inside(x, y):
        dx, dy = x - cx, y - cy
        dist = math.hypot(dx, dy)
        angle = math.atan2(dy, dx)
        tooth = math.cos(angle * teeth) > 0.2
        edge = r if tooth else r - depth
        return r * 0.38 <= dist <= edge

    return inside


def wave(x0, x1, y_mid, amp, thick, period):
    return lambda x, y: x0 <= x <= x1 and abs(y - (y_mid + amp * math.sin(x / period * 2 * math.pi))) <= thick


def draw(width, height, layers):
    """Render `layers` [(shape, colour)], later layers on top."""
    rows = []
    for py in range(height):
        row = []
        for px in range(width):
            acc = [0.0, 0.0, 0.0, 0.0]
            for sy in range(SS):
                for sx in range(SS):
                    x = px + (sx + 0.5) / SS
                    y = py + (sy + 0.5) / SS
                    colour = None
                    for shape, c in layers:
                        if shape(x, y):
                            colour = c
                    if colour is not None:
                        acc[0] += colour[0]
                        acc[1] += colour[1]
                        acc[2] += colour[2]
                        acc[3] += 255
            n = SS * SS
            alpha = acc[3] / n
            if alpha == 0:
                row.append((0, 0, 0, 0))
            else:
                covered = acc[3] / 255
                row.append(
                    (
                        round(acc[0] / covered),
                        round(acc[1] / covered),
                        round(acc[2] / covered),
                        round(alpha),
                    )
                )
        rows.append(row)
    return rows


FW, FH = 95, 85  # focus icon size
CX, CY = FW / 2, FH / 2


def badge(inner):
    """A round badge with a dark rim and a background disc."""
    return [(circle(CX, CY, 38), BLACK), (circle(CX, CY, 35), inner)]


def focus_icons():
    icons = {
        # Industry: a steel gear on a gold badge.
        "recovery": badge(GOLD)
        + [(gear(CX, CY, 28, 10, 6), DARK_STEEL), (circle(CX, CY, 6), DARK_STEEL)],
        # Politics root: the Belgian tricolour in a round badge.
        "tricolour": [(circle(CX, CY, 38), BLACK)]
        + [
            (lambda x, y: circle(CX, CY, 35)(x, y) and x < CX - 11.7, BLACK),
            (lambda x, y: circle(CX, CY, 35)(x, y) and CX - 11.7 <= x <= CX + 11.7, YELLOW),
            (lambda x, y: circle(CX, CY, 35)(x, y) and x > CX + 11.7, RED),
            (ring(CX, CY, 36, 33), GOLD),
        ],
        # Royal path: a gold crown.
        "crown": badge(BLUE)
        + [
            (
                polygon(
                    [
                        (CX - 24, CY + 14),
                        (CX - 26, CY - 14),
                        (CX - 12, CY),
                        (CX, CY - 20),
                        (CX + 12, CY),
                        (CX + 26, CY - 14),
                        (CX + 24, CY + 14),
                    ]
                ),
                GOLD,
            ),
            (rect(CX - 24, CY + 14, CX + 24, CY + 20), GOLD),
            (circle(CX, CY + 6, 4), RED),
        ],
        # Albert Canal: water between two stone banks.
        "canal": badge(GREEN)
        + [
            (rect(CX - 30, CY - 12, CX + 30, CY + 12), STONE),
            (rect(CX - 30, CY - 8, CX + 30, CY + 8), WATER),
            (wave(CX - 28, CX + 28, CY - 2, 2.0, 1.2, 12), WHITE),
            (wave(CX - 28, CX + 28, CY + 4, 2.0, 1.2, 12), WHITE),
        ],
        # Fortifications: a stone keep with battlements.
        "fortress": badge(DARK_STEEL)
        + [
            (rect(CX - 22, CY - 6, CX + 22, CY + 22), STONE),
            (rect(CX - 22, CY - 16, CX - 14, CY - 6), STONE),
            (rect(CX - 4, CY - 16, CX + 4, CY - 6), STONE),
            (rect(CX + 14, CY - 16, CX + 22, CY - 6), STONE),
            (rect(CX - 6, CY + 6, CX + 6, CY + 22), BLACK),
            (circle(CX, CY + 6, 6), BLACK),
        ],
        # Benelux: three linked rings.
        "benelux": badge(WHITE)
        + [
            (ring(CX - 13, CY + 6, 13, 9), RED),
            (ring(CX + 13, CY + 6, 13, 9), BLUE),
            (ring(CX, CY - 11, 13, 9), YELLOW),
        ],
    }
    for name, layers in icons.items():
        path = os.path.join(ROOT, "icons", "focus", name + ".png")
        png(path, FW, FH, draw(FW, FH, layers))
        print("wrote", os.path.relpath(path, ROOT))


def idea_icons():
    w = h = 64
    cx, cy = w / 2, h / 2
    shield = polygon([(cx - 22, cy - 24), (cx + 22, cy - 24), (cx + 22, cy + 2), (cx, cy + 26), (cx - 22, cy + 2)])
    inner = polygon([(cx - 19, cy - 21), (cx + 19, cy - 21), (cx + 19, cy + 1), (cx, cy + 22), (cx - 19, cy + 1)])
    icons = {
        # Armed neutrality: a tricolour shield.
        "neutrality": [
            (shield, BLACK),
            (lambda x, y: inner(x, y) and x < cx - 6.3, BLACK),
            (lambda x, y: inner(x, y) and cx - 6.3 <= x <= cx + 6.3, YELLOW),
            (lambda x, y: inner(x, y) and x > cx + 6.3, RED),
        ],
        # Recovery plan: a gear on a steel square.
        "recovery_plan": [
            (rect(4, 4, 60, 60), BLACK),
            (rect(7, 7, 57, 57), STEEL),
            (gear(cx, cy, 22, 8, 5), DARK_STEEL),
        ],
    }
    for name, layers in icons.items():
        path = os.path.join(ROOT, "icons", "ideas", name + ".png")
        png(path, w, h, draw(w, h, layers))
        print("wrote", os.path.relpath(path, ROOT))


if __name__ == "__main__":
    focus_icons()
    idea_icons()
