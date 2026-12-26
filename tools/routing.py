"""Continuous Manhattan paths for both KiCad views. Grid spacing is two units.
Crossovers pass through segment interiors. Only a tee owns a junction and via.
"""

from collections import defaultdict
from dataclasses import dataclass
from itertools import pairwise


@dataclass
class Path:
    segments: list
    junctions: list
    label: tuple


def column(ref, side, y):
    # Tap locations in the service channels between packages.
    if ref == "U1":
        return (686 - (y - 170)) if side < 0 else (742 + (y - 170))
    if ref == "U2":
        return 178 + (y - 168) if side < 0 else 246 - (y - 170)
    if ref == "U3":
        return 1074 if side < 0 else 1156 - (y - 168)
    if ref == "U4":
        return 288 + (y - 244) if side < 0 else 364 - (y - 244)
    if ref == "U5":
        return 1010 - (y - 206)
    if ref == "U6":
        return 368 + (y - 238)
    if ref == "X1":
        return 1016 + (y - 206) if side < 0 else 1068 - (y - 206)
    if ref.startswith("DA"):
        return 182 + (y - 480) % 164 - 16
    if ref.startswith("AD"):
        return 1088 + (y - 480) % 164 - 2
    if ref.startswith("PD"):
        return 992
    if ref.startswith("A"):
        return 278 + (y - 480) % 164 - 2
    if ref.startswith("T"):
        return 1044 + (y - 480) % 164 - 4
    if ref.startswith("LD"):
        return 280
    if ref.startswith("M"):
        return 356
    if ref.startswith("W"):
        return 596
    raise ValueError((ref, side, y))


def route(nets):
    paths = {}
    spine = "CFG_SCK CFG_DATA CFG_CS_N TX_READY RX_READY IN_VALID OUT_SPACE COMMIT SLOT_CLK DAC_CLK ADC_CLK ISSUE SAMPLE RST_N VDD VANA VREF VPD GND".split()
    for name, ends in nets.items():
        seg = []
        a, b = sorted((e[-1] for e in ends))[:2]

        def join(*points):
            seg.extend((p, q) for p, q in pairwise(points) if p != q)

        def dogleg(x):
            join(a, (x, a[1]), (x, b[1]), b)

        if name in spine:
            y = 350 + spine.index(name) * 2
            groups = defaultdict(list)
            for ref, _, _, _, side, xy in ends:
                if ref in ("J1", "U5") and name == "GND":
                    tap = 934
                else:
                    tap = column(ref, side, xy[1])
                groups[tap].append(xy[1])
                join(xy, (tap, xy[1]))
            join(*[(x, y) for x in sorted(groups)])
            for x, heights in groups.items():
                join(*[(x, h) for h in sorted(set(heights + [y]))])
        elif name.startswith(("DIN", "DOUT")):
            i, j = map(int, name[-3::2])
            dogleg(174 - 2 * (i * 8 + j) if name.startswith("DIN") else 1178 + 2 * (i * 8 + j))
        elif name.startswith("O_CW"):
            dogleg(322)
        elif name.startswith("O_S"):
            dogleg([440, 444, 448, 452, 452, 448, 444, 440][int(name[-2])])
        elif name.startswith(("O_P", "O_N")) and len(name) == 5:
            r, c = int(name[-2]), int(name[-1])
            dogleg(656 + 2 * (c * 16 + r * 2 + int(name[2] == "N")))
        elif name.startswith(("IP", "IN")) and len(name) == 3:
            dogleg(1038)
        elif name.startswith("W"):
            dogleg(460 + 2 * (8 * int(name[-1]) + int(name[-2])))
        elif name.startswith(("ILD", "BIAS")):
            dogleg((260 if name.startswith("ILD") else 336) + 2 * int(name[-1]))
        else:
            assert a[1] == b[1] and len(ends) == 2, (name, ends)
            join(a, b)
        degree = defaultdict(int)
        for p, q in seg:
            degree[p] += 1
            degree[q] += 1
        assert {p for p in degree if degree[p] == 1} == {e[-1] for e in ends}, (name, degree)
        # A single local name per connected tree. Avoid placing it on a crossing.
        h = max(((abs(p[0] - q[0]), p, q) for p, q in seg if p[1] == q[1]))
        x = min(h[1][0], h[2][0])
        label = (x + 1, h[1][1], True)
        paths[name] = Path(seg, [p for p, n in degree.items() if n > 2], label)
    # Ensure the PCB vias at bends or tees never land on another path.
    occupied = defaultdict(dict)
    for name, path in paths.items():
        for (x, y), (u, v) in path.segments:
            assert all(n % 2 == 0 for n in (x, y, u, v))
            assert (x == u) != (y == v)
            for i in range(min(x, u), max(x, u) + 1, 2):
                for j in range(min(y, v), max(y, v) + 1, 2):
                    corner = (i, j) in ((x, y), (u, v))
                    for other, (vert, endpoint) in occupied[i, j].items():
                        if other != name:
                            assert not (corner or endpoint or vert == (x == u)), (name, other, (i, j))
                    occupied[i, j][name] = (x == u, corner)
    return paths
