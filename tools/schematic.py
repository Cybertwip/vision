#!/usr/bin/env python3
"""Generate the editable Vision sheet. Grid units are 50 mil (1.27 mm).
The pin contract is compared with KiCad's own exported connectivity in check.py.
"""

from collections import defaultdict
import csv
import json
from pathlib import Path
import uuid

ROOT = Path(__file__).resolve().parents[1] / "hardware"
ROOT.mkdir(exist_ok=True)
parts, definitions, items = {}, {}, []
layout = {}
nets = defaultdict(list)
q = json.dumps
uid = lambda key: str(uuid.uuid5(uuid.NAMESPACE_URL, "vision/v1/" + str(key)))
sheet = uid("sheet")


def pt(x, y):
    return f"{1.27*x:.4f} {1.27*y:.4f}"


def font(size=1.27, justify="", hide=False):
    return f'(effects (font (size {size} {size})) {justify} {"(hide yes)" if hide else ""})'


def note(x, y, text, size=1.75):
    items.append(
        f'(text {q(text)} (at {pt(x,y)} 0) {font(size,"(justify left)")} (uuid {uid(("text",x,y))}))'
    )


def line(x, y, xx, yy):
    items.append(
        f'(polyline (pts (xy {pt(x,y)}) (xy {pt(xx,yy)})) (stroke (width 0.32) (type default) (color 54 106 121 1)) (fill (type none)) (uuid {uid(("rule",x,y,xx,yy))}))'
    )


def wire(a, b):
    if a != b:
        items.append(
            f'(wire (pts (xy {pt(*a)}) (xy {pt(*b)})) (stroke (width 0) (type default)) (uuid {uid(("wire",a,b))}))'
        )


def label(net, x, y, left=True):
    side, angle = ("left", 0) if left else ("right", 180)
    items.append(
        f'(label {q(net)} (at {pt(x,y)} {angle}) {font(1.05,"(justify "+side+" bottom)")} (uuid {uid((net,x,y))}))'
    )


def props(ref, value, x, y, dy, kind):
    return (
        f'(property "Reference" "{ref}" (at {pt(x,y+dy*2.6)} 0) {font(1.45)})\n'
        f'(property "Value" "{value}" (at {pt(x,y+dy)} 0) {font(1.27)})\n'
        + "".join(
            f'(property "{key}" "{fp}" (at {pt(x,y)} 0) {font(hide=True)})'
            for key, fp in (("Footprint", "Vision:" + kind), ("Datasheet", ""))
        )
    )


def port(name, net=None, typ="input"):
    return name, typ, net or name


def out(name, net=None):
    return port(name, net, "output")


def power(*rails):
    return [port(r, typ="power_in") for r in rails + ("GND",)]


def block(ref, kind, value, x, y, left, right, width=11):
    """(x,y) is on the first pin row. Pin positions never depend on annotation."""
    assert ref not in parts
    if ref in ("U1", "U2", "U3"):
        left, right = right, left
        if ref == "U2":
            left[:64] = reversed(left[:64])
        if ref == "U3":
            right[:64] = reversed(right[:64])
    if ref == "U6":
        left = right[:16] + left
        right = sorted(right[16:], key=lambda p: p[0][::-1], reverse=True)
    height = max(len(left), len(right))
    h = height + 1
    center = y + height - 1
    layout[ref] = (x, center, width, h)
    geometry = []
    ids = []
    parts[ref] = (kind, value)
    for side, pins in [(-1, left), (1, right)]:
        for row, (name, typ, net) in enumerate(pins):
            n = len(ids) + 1
            dx, dy = side * (width + 3), height - 1 - 2 * row
            geometry.append(
                f'(pin {typ} line (at {pt(dx,dy)} {0 if side < 0 else 180}) (length 3.81) (name "{name}" {font(1.08)}) (number "{n}" {font(0.94)}))'
            )
            ids.append(f'(pin "{n}" (uuid {uid((ref,n))}))')
            nets[net].append((ref, n, name, typ, side, (x + dx, center - dy)))
    prefix = ref.rstrip("0123456789")
    definition = (
        f"(pin_names (offset 1.016)) (exclude_from_sim no) (in_bom yes) (on_board yes)\n"
        + props(prefix, kind, 0, h, 1, kind)
        + "\n"
        + f'(symbol "{kind}_0_1" (rectangle (start {pt(-width,h)}) (end {pt(width,-h)}) (stroke (width 0.28) (type default)) (fill (type background))))\n'
        + f'(symbol "{kind}_1_1"\n'
        + "\n".join(geometry)
        + "))"
    )
    assert definitions.setdefault(kind, definition) == definition
    items.append(
        (
            f'(symbol (lib_id "Vision:{kind}") (at {pt(x,center)} 0) (unit 1) (in_bom yes) (on_board yes) (dnp no) (uuid {uid(ref)})\n'
            + props(ref, value, x, center - h, -1, kind)
            + "\n"
            + " ".join(ids)
            + f'\n(instances (project "Vision" (path "/{sheet}" (reference "{ref}") (unit 1)))))'
        )
    )


def data(pin, net, output=False, lane=None):
    lanes = range(8) if lane is None else [lane]
    return [
        (out if output else port)(f"{pin}{i*8+b if lane is None else b}", f"{net}{i}_{b}")
        for i in lanes
        for b in range(8)
    ]


# Host, monolithic on-package FIFOs and clock-domain abstraction.
note(32, 19, "VISION    /    8 x 8    PHOTONIC    PROCESSOR", 4.0)
note(543, 19, "HOST   /   32 GHz     +     31.25 ps   SYMBOLS", 2.6)
note(998, 19, "64-BIT DMA LOOP     /     64-WORD FIFOs", 2.6)
line(32, 26, 1308, 26)
clk = port("CLK", "SLOT_CLK")
rst = port("RST_N")
cfg = ["CFG_SCK", "CFG_DATA", "CFG_CS_N"]
block(
    "U1",
    "Host",
    "Host DMA / computer",
    716,
    40,
    data("RX", "RX") + [port("RX_VALID"), port("TX_READY"), clk] + power("VDD"),
    data("TX", "TX", True) + [out("TX_VALID"), out("RX_READY"), out("RST_N")] + [out(s) for s in cfg],
    13,
)
block(
    "U2",
    "InputFIFO",
    "Ingress SRAM 64 x 64",
    214,
    40,
    data("D", "TX") + [port("PUSH", "TX_VALID"), out("READY", "TX_READY"), clk, rst] + power("VDD"),
    data("Q", "DIN", True) + [out("VALID", "IN_VALID"), port("POP", "ISSUE")],
    15,
)
block(
    "U3",
    "OutputFIFO",
    "Egress SRAM 64 x 64",
    1120,
    40,
    data("D", "DOUT")
    + [port("PUSH", "COMMIT"), port("POP", "RX_READY"), port("RESERVE", "ISSUE"), clk, rst]
    + power("VDD"),
    data("Q", "RX", True) + [out("VALID", "RX_VALID"), out("CREDIT", "OUT_SPACE")],
    15,
)
block(
    "U4",
    "Sequencer",
    "Credit / valid delay",
    316,
    244,
    [port("IN_VALID"), port("OUT_SPACE"), clk, rst] + power("VDD"),
    [out("ISSUE"), out("SAMPLE"), out("COMMIT")],
    13,
)
block(
    "X1",
    "Timebase",
    "PLL + deskew",
    1040,
    206,
    [rst] + power("VDD", "VANA"),
    [out("SLOT_CLK"), out("DAC_CLK"), out("ADC_CLK")],
)
block(
    "J1",
    "Supply",
    "External supply",
    888,
    206,
    [],
    [port("VIN5", typ="power_out"), port("GND", typ="power_out")],
    9,
)
block(
    "U5",
    "Regulators",
    "PMIC + references",
    984,
    206,
    power("VIN5"),
    [port(r, typ="power_out") for r in ("VDD", "VANA", "VPD", "VREF")],
)
block(
    "U6",
    "Bias",
    "SPI trims / laser drivers",
    408,
    206,
    [port(s) for s in cfg] + [rst] + power("VDD", "VANA"),
    [out(f"ILD{i}") for i in range(8)]
    + [out(f"BIAS{i}") for i in range(8)]
    + [out(f"W{r}{c}") for r in range(8) for c in range(8)],
    15,
)
note(290, 195, "CONTROL    /    BIAS    /    TIMING", 2.25)
note(880, 195, "SUPPLY     /     PLL", 2.25)
note(854, 250, "ISSUE reserves one output slot. SAMPLE and COMMIT follow the data.", 1.7)
note(854, 257, "VDD  1.8 V       VANA  3.3 V       VREF  1 V       VPD  detector bias", 1.7)
note(64, 30, "INGRESS", 2.0)
note(1190, 30, "EGRESS", 2.0)
for i in range(8):
    y = 480 + 164 * i
    note(28, y - 10, f"CH   {i}", 2.1)
    block(
        f"DA{i+1}",
        "DAC",
        "LUT + 8-bit DAC",
        214,
        y,
        data("D", "DIN", lane=i)
        + [port("CLK", "DAC_CLK"), port("EN", "ISSUE"), rst]
        + power("VDD", "VANA", "VREF"),
        [out("VOUT", f"DAC{i}")],
        13,
    )
    block(
        f"A{i+1}",
        "RF",
        "RF driver",
        296,
        y,
        [port("VIN", f"DAC{i}")] + power("VANA"),
        [out("RF", f"RF{i}")],
        9,
    )
    block(
        f"LD{i+1}",
        "CW",
        "CW " + str(1548 + 2 * i) + " nm",
        296,
        y - 26,
        [port("ISET", f"ILD{i}"), port("GND", typ="power_in")],
        [out("LIGHT", f"O_CW{i}")],
        9,
    )
    block(
        f"M{i+1}",
        "MZM",
        "TFLN MZM",
        374,
        y,
        [
            port("RF", f"RF{i}"),
            port("LIGHT", f"O_CW{i}"),
            port("BIAS", f"BIAS{i}"),
            port("GND", typ="power_in"),
        ],
        [out("MOD", f"O_MOD{i}")],
        11,
    )
    block(
        f"S{i+1}",
        "Split",
        "1 to 8 splitter",
        420,
        y,
        [port("IN", f"O_MOD{i}")],
        [out(f"OUT{r}", f"O_S{r}{i}") for r in range(8)],
        9,
    )
    for r in range(8):
        block(
            f"W{8*r+i+1}",
            "Weight",
            "MZI " + str(r) + str(i),
            620,
            y - 70 + 20 * r,
            [port("IN", f"O_S{r}{i}"), port("TRIM", f"W{r}{i}"), port("GND", typ="power_in")],
            [out("PLUS", f"O_P{r}{i}"), out("MINUS", f"O_N{r}{i}")],
            11,
        )
    for sign, offset, index in [("P", -46, 1), ("N", 14, 2)]:
        k = 2 * i + index
        block(
            f"MX{k}",
            "Mux",
            "WDM " + sign + str(i),
            960,
            y + offset,
            [port(f"L{c}", f"O_{sign}{i}{c}") for c in range(8)],
            [out("SUM", f"O_{sign}{i}")],
            9,
        )
        block(
            f"PD{k}",
            "Detector",
            "InGaAs PIN",
            1014,
            y + offset,
            [port("LIGHT", f"O_{sign}{i}"), port("VPD", typ="power_in")],
            [out("I", f"I{sign}{i}")],
            11,
        )
    block(
        f"T{i+1}",
        "TIA",
        "Balanced TIA",
        1066,
        y,
        [port("IP", f"IP{i}"), port("IN", f"IN{i}")] + power("VANA"),
        [out("VOUT", f"TIA{i}")],
    )
    block(
        f"AD{i+1}",
        "ADC",
        "8-bit ADC",
        1120,
        y,
        [port("VIN", f"TIA{i}"), port("CLK", "ADC_CLK"), port("EN", "SAMPLE"), rst]
        + power("VDD", "VANA", "VREF"),
        data("Q", "DOUT", True, i),
        13,
    )
line(32, 1716, 1308, 1716)
note(32, 1728, "ENCODER    /    DAC    +    RF    +    CW    +    MZM", 2.1)
note(500, 1728, "MESH    /    64   SIGNED   MZIs", 2.1)
note(840, 1728, "DECODER    /    WDM   +   PIN   +   TIA   +   ADC", 2.1)
note(
    32,
    1740,
    "Dots indicate junctions. O_ paths use optical guides. Corresponding isolated copper pairs on the demo carrier only test continuity.",
    1.8,
)
note(
    32,
    1748,
    "Functional module interfaces. Demonstration carrier only. Device pinouts and impedance targets require hardware engineering.",
    1.7,
)

from routing import route

paths = route(nets)
rows = []
for name, endpoints in sorted(nets.items()):
    assert sum(p[3] in ("output", "power_out") for p in endpoints) == 1, name
    for ref, num, pin, typ, side, xy in endpoints:
        rows.append([ref, *parts[ref], num, pin, typ, name])
    path = paths[name]
    for a, b in path.segments:
        wire(a, b)
    for x, y in path.junctions:
        items.append(
            f'(junction (at {pt(x,y)}) (diameter 0.9) (color 0 0 0 0) (uuid {uid(("join",name,x,y))}))'
        )
    lx, ly, right = path.label
    label(name, lx, ly, right)


def library(prefix):
    return "\n".join(f'(symbol "{prefix}{k}" {v}' for k, v in definitions.items())


(ROOT / "Vision.kicad_sym").write_text(
    "(kicad_symbol_lib (version 20231120) (generator kicad_symbol_editor)\n" + library("") + ")\n"
)
(ROOT / "sym-lib-table").write_text(
    '(sym_lib_table (version 7) (lib (name "Vision") (type "KiCad") (uri "${KIPRJMOD}/Vision.kicad_sym") (options "") (descr "Functional photonic components")))\n'
)
if not (ROOT / "Vision.kicad_pro").exists():
    (ROOT / "Vision.kicad_pro").write_text('{"meta":{"filename":"Vision.kicad_pro","version":1}}\n')
(ROOT / "Vision.kicad_sch").write_text(f"""(kicad_sch (version 20231120) (generator "eeschema")
(uuid {sheet}) (paper "User" 1700 2250)
(title_block (title "Vision | 64-bit optical matrix processor") (rev "1.0")
(company "Vision   /   Functional schematic") (comment 1 "Optical and electrical signal model only"))
(lib_symbols
{library("Vision:")})
""" + "\n".join(items) + '\n(sheet_instances (path "/" (page "1")))\n)\n')
with (ROOT / "connections.csv").open("w", newline="") as f:
    w = csv.writer(f, lineterminator="\n")
    w.writerow(["reference", "model", "value", "pin", "function", "type", "net"])
    w.writerows(sorted(rows))
print(f"{len(parts)} components / {len(nets)} nets / {len(rows)} terminals")
