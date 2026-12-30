#!/usr/bin/env python3
"""Draw Lom's own icons into assets/fonts/LomIcons.ttf (needs fontTools).

Each icon is a list of outlines on a 24 by 24 grid, y up. src/ui/icons.rs names
the code points. Run again after a change; the output is the same every time.
"""
import math
import sys
from pathlib import Path

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen

SCALE, LEFT, BELOW, ADVANCE = 82, 20, -224, 2008


def rect(x0, y0, x1, y1):
    return [(x0, y0), (x0, y1), (x1, y1), (x1, y0)]


def ring(x0, y0, x1, y1, w=2):
    """A frame. The inner outline runs the other way, so it is a hole."""
    return [rect(x0, y0, x1, y1), rect(x0 + w, y0 + w, x1 - w, y1 - w)[::-1]]


def wave(radius, w=2, steps=8):
    """A quarter circle to the right of the speaker, as a thick line."""
    turn = [math.pi / 4 - math.pi / 2 * i / steps for i in range(steps + 1)]
    edge = lambda r, a: [(12 + r * math.cos(t), 12 + r * math.sin(t)) for t in a]
    return edge(radius + w / 2, turn) + edge(radius - w / 2, turn[::-1])


def arc(radius, w=2.4, steps=8):
    """A quarter circle above the Wi-Fi dot, as a thick line."""
    turn = [math.pi * 3 / 4 - math.pi / 2 * i / steps for i in range(steps + 1)]
    edge = lambda r, a: [(12 + r * math.cos(t), 4 + r * math.sin(t)) for t in a]
    return edge(radius + w / 2, turn) + edge(radius - w / 2, turn[::-1])


def battery(quarters):
    level = [rect(4, 9, 4 + 13 * quarters / 4, 15)] if quarters else []
    return ring(1, 6, 20, 18) + [rect(20, 10, 23, 14)] + level


SPEAKER = [(2, 9), (2, 15), (6, 15), (12, 20), (12, 4), (6, 9)]
ICONS = [
    ("cpu", ring(5, 5, 19, 19) + [rect(9.5, 9.5, 14.5, 14.5)]
        + [rect(x, y, x + 2, y + 3) for x in (8, 14) for y in (2, 19)]
        + [rect(x, y, x + 3, y + 2) for y in (8, 14) for x in (2, 19)]),
    ("memory", ring(1, 7, 23, 19) + [rect(x, 10.5, x + 3, 15.5) for x in (5, 10.5, 16)]
        + [rect(x, 4, x + 3, 7) for x in (4, 10.5, 17)]),
    ("swap", [[(2, 14.5), (2, 17.5), (15, 17.5), (15, 22), (22, 16), (15, 10), (15, 14.5)],
        [(22, 9.5), (22, 6.5), (9, 6.5), (9, 2), (2, 8), (9, 14), (9, 9.5)]]),
    *[(f"battery{n}", battery(n)) for n in range(5)],
    ("charging", [[(14, 22), (19, 14), (13.5, 14), (15, 2), (5, 12), (11, 12), (9, 22)][::-1]]),
    ("plugged", [rect(7, 16, 9.5, 22), rect(14.5, 16, 17, 22),
        [(4, 16), (20, 16), (20, 12), (16, 7), (8, 7), (4, 12)], rect(11, 2, 13, 7)]),
    ("muted", [SPEAKER, [(14, 9), (17, 12), (14, 15), (15.5, 16.5), (18.5, 13.5), (21.5, 16.5),
        (23, 15), (20, 12), (23, 9), (21.5, 7.5), (18.5, 10.5), (15.5, 7.5)]]),
    ("quiet", [SPEAKER, wave(5)]),
    ("loud", [SPEAKER, wave(5), wave(9)]),
    ("controls", [rect(2, y - 1, 22, y + 1) for y in (5, 12, 19)]
        + [rect(x, y - 3, x + 4, y + 3) for x, y in ((14, 5), (5, 12), (12, 19))]),
    ("wired", ring(8, 14, 16, 22) + ring(1, 2, 9, 9) + ring(15, 2, 23, 9)
        + [rect(11, 11, 13, 14), rect(4, 10.5, 20, 12.5), rect(4, 9, 6, 11), rect(18, 9, 20, 11)]),
    ("wifi", [rect(10.5, 2.5, 13.5, 5.5), arc(6), arc(11), arc(16)]),
    ("connected", [[(2, 14.5), (2, 17.5), (15, 17.5), (15, 22), (22, 16), (15, 10), (15, 14.5)],
        rect(2, 4, 22, 7)]),
    ("disconnected", [[(3, 5), (10, 12), (3, 19), (5, 21), (12, 14), (19, 21), (21, 19), (14, 12),
        (21, 5), (19, 3), (12, 10), (5, 3)]]),
]


def glyph(outlines):
    pen = TTGlyphPen(None)
    for outline in outlines:
        points = [(round(LEFT + x * SCALE), round(BELOW + y * SCALE)) for x, y in outline]
        pen.moveTo(points[0])
        for point in points[1:]:
            pen.lineTo(point)
        pen.closePath()
    return pen.glyph()


def main(path):
    names = [".notdef"] + [name for name, _ in ICONS]
    font = FontBuilder(2048, isTTF=True)
    font.setupGlyphOrder(names)
    font.setupCharacterMap({0xE000 + i: name for i, (name, _) in enumerate(ICONS)})
    font.setupGlyf({".notdef": glyph([])} | {name: glyph(shape) for name, shape in ICONS})
    left = {name: font.font["glyf"][name].xMin if name != ".notdef" else 0 for name in names}
    font.setupHorizontalMetrics({name: (ADVANCE, left[name]) for name in names})
    # DejaVu Sans Mono's line metrics, so an icon never moves the text beside it.
    font.setupHorizontalHeader(ascent=1901, descent=-483)
    font.setupOS2(sTypoAscender=1556, sTypoDescender=-492, usWinAscent=1901, usWinDescent=483)
    font.setupNameTable({"familyName": "Lom Icons", "styleName": "Regular"})
    font.setupPost()
    font.setupHead(unitsPerEm=2048, created=0, modified=0)
    font.font.recalcTimestamp = False
    font.save(path)


if __name__ == "__main__":
    root = Path(__file__).resolve().parent.parent
    main(sys.argv[1] if len(sys.argv) > 1 else root / "assets/fonts/LomIcons.ttf")
