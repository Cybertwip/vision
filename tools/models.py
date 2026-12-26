"""Parametric VRML module envelopes. KiCad's VRML file unit is 0.1 inch."""

from collections import defaultdict
from math import cos, sin, tau

BASE = (0.045, 0.059, 0.084)
PLASTIC = (0.115, 0.141, 0.176)
TOP = (0.16, 0.19, 0.24)
GOLD = (0.96, 0.66, 0.21)
NICKEL = (0.71, 0.76, 0.81)
TEAL = (0.09, 0.78, 0.72)
RED = (1.0, 0.29, 0.1)
BLUE = (0.18, 0.57, 0.98)


class Model:
    def __init__(self):
        self.groups = defaultdict(list)

    def prism(self, rings, color):
        n = len(rings[0])
        pts = [p for ring in rings for p in ring]
        faces = [list(range(n - 1, -1, -1)), list(range(len(pts) - n, len(pts)))]
        for h in range(0, len(pts) - n, n):
            for j in range(n):
                a = h + j
                b = h + (j + 1) % n
                faces.append([a, b, b + n, a + n])
        self.groups[color].append((pts, faces))

    def box(self, x, y, z, dx, dy, dz, color, bevel=0):
        def level(h, t):
            a, b = dx / 2 - t, dy / 2 - t
            return [
                (x - a, y - b, z + h),
                (x + a, y - b, z + h),
                (x + a, y + b, z + h),
                (x - a, y + b, z + h),
            ]

        self.prism(
            [level(0, 0)] + ([level(dz - bevel, 0)] if bevel else []) + [level(dz, bevel)], color
        )

    def tube(self, a, b, r, color):
        # Axis-aligned round guide segments, including the vertical risers.
        pivot = next(i for i in range(3) if a[i] != b[i])

        def ring(p):
            points = []
            for i in range(12):
                t = tau * i / 12
                v = list(p)
                v[(pivot + 1) % 3] += cos(t) * r
                v[(pivot + 2) % 3] += sin(t) * r
                points.append(tuple(v))
            return points

        self.prism([ring(min(a, b)), ring(max(a, b))], color)

    def save(self, path):
        out = ["#VRML V2.0 utf8"]
        for color, shapes in self.groups.items():
            coords = []
            faces = []
            for pts, polys in shapes:
                ofs = len(coords)
                coords.extend(" ".join(f"{v/2.54:.5f}" for v in p) for p in pts)
                faces.extend(" ".join(str(i + ofs) for i in f) + " -1" for f in polys)
            rgb = " ".join(map(str, color))
            out.append(
                "Shape { appearance Appearance { material Material { diffuseColor "
                + rgb
                + " specularColor 0.27 0.27 0.27 shininess 0.35 } }"
            )
            out.append(
                "geometry IndexedFaceSet { solid TRUE coord Coordinate { point [\n"
                + ",\n".join(coords)
                + "\n] } coordIndex [\n"
                + ",\n".join(faces)
                + "\n] } }"
            )
        path.write_text("\n".join(out) + "\n")


def emit_models(folder, scale, layout, parts, contacts, paths):
    for kind in sorted({k for k, v in parts.values()}):
        ref = next(r for r, (k, v) in parts.items() if k == kind)
        cx, cy, w, h = layout[ref]
        width, height = 2 * w * scale, 2 * h * scale
        m = Model()
        pic = kind in ("Weight", "Split", "Mux", "MZM", "CW", "Detector")
        accent = GOLD if kind == "CW" else TEAL if pic else BLUE
        m.box(0, 0, 0.15, width, height, 1.26, BASE, 0.14)
        m.box(0, 0, 1.41, width - 0.36, height - 0.36, 0.28, PLASTIC, 0.1)
        m.box(-width / 2 + 0.57, 0, 1.69, 0.3, height - 0.87, 0.025, accent)
        m.tube(
            (-width / 2 + 1, height / 2 - 0.61, 1.69),
            (-width / 2 + 1, height / 2 - 0.61, 1.72),
            0.16,
            NICKEL,
        )
        for num, signal, typ, side, (x, y), net in contacts[ref]:
            xp, yp = (x - cx) * scale, (cy - y) * scale
            if net.startswith("O_"):
                m.box(xp - side * 0.74, yp, 0.54, 1.66, 0.57, 0.93, GOLD, 0.1)
                m.tube((xp, yp, 1.4), (xp, yp, 2.05), 0.25, BASE)
            else:
                m.box(xp - side * 0.26, yp, 0.02, 0.87, 0.33, 0.15, NICKEL)
                m.box(xp - side * 0.63, yp, 0.12, 0.18, 0.33, 0.59, NICKEL)
                m.box(xp - side * 0.98, yp, 0.56, 0.8, 0.33, 0.16, NICKEL)
        if pic:
            m.box(0, 0, 1.695, width * 0.50, height * 0.52, 0.12, (0.035, 0.18, 0.2))
            m.box(0, 0, 1.82, width * 0.49, 0.125, 0.02, accent)
            if kind == "Weight":
                for y in (-0.32, 0.32):
                    m.box(0, y, 1.82, 2.2, 0.1, 0.021, GOLD)
            if kind == "CW":
                m.tube((0, 0, 1.81), (0, 0, 2.02), 0.46, GOLD)
                m.tube((0, 0, 2.02), (0, 0, 2.08), 0.3, RED)
        elif kind in ("Host", "InputFIFO", "OutputFIFO", "Bias", "Regulators"):
            # Finned cap over a package lid.
            m.box(0, 0, 1.69, width - 2, height - 1.8, 0.41, TOP, 0.16)
            for i in range(9):
                m.box((width - 2.8) * (i - 4) / 8, 0, 2.1, 0.33, height - 2.4, 0.76, NICKEL, 0.06)
        elif kind == "Supply":
            for y in (-0.4, 0.4):
                m.box(0, y, 1.69, 4.8, 0.55, 0.6, GOLD)
        else:
            m.box(0, 0, 1.69, width * 0.5, min(height - 1, 4.2), 0.18, TOP, 0.055)
        m.save(folder / (kind + ".wrl"))

    # Overlay coordinates relative to the J1 carrier datum. Horizontal and
    # vertical sections occupy different heights at the waveguide crossings.
    m = Model()
    cx, cy, _, _ = layout["J1"]
    for name, path in paths.items():
        if not name.startswith("O_"):
            continue
        color = (
            TEAL
            if name.startswith("O_P")
            else RED if name.startswith("O_N") else GOLD if name.startswith("O_CW") else BLUE
        )
        levels = defaultdict(list)

        def pos(p, z):
            return ((p[0] - cx) * scale, (cy - p[1]) * scale, z)

        for a, b in path.segments:
            z = 2.45 if a[1] == b[1] else 3.28
            m.tube(pos(a, z), pos(b, z), 0.17, color)
            levels[a].append(z)
            levels[b].append(z)
        for point, z in levels.items():
            if len(z) == 1:
                z.append(2.0)
            m.tube(pos(point, min(z) - 0.12), pos(point, max(z) + 0.12), 0.18, color)
    m.save(folder / "OpticalOverlay.wrl")
