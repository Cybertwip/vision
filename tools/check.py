#!/usr/bin/env python3
"""Check the sheet without regenerating it first. KiCad determines the nets."""

from collections import defaultdict
import csv
import difflib
import os
from pathlib import Path
import re
import shutil
import subprocess
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
HW = ROOT / "hardware"
BUILD = ROOT / "build"
BUILD.mkdir(exist_ok=True)
(ROOT / "docs").mkdir(exist_ok=True)
KICAD = (
    os.getenv("KICAD_CLI")
    or shutil.which("kicad-cli")
    or "/Applications/KiCad/KiCad.app/Contents/MacOS/kicad-cli"
)
SHEET = HW / "Vision.kicad_sch"


def forms(source, tag):
    """Locate balanced KiCad forms, including files reformatted by the GUI."""
    token = re.compile(r'"(?:[^"\\]|\\.)*"|\([^\s()]+|\)')
    start = None
    for match in token.finditer(source):
        item = match.group()
        if start is None:
            if item == "(" + tag:
                start = match.start()
                depth = 1
        elif item.startswith("("):
            depth += 1
        elif item == ")":
            depth -= 1
            if depth == 0:
                yield source[start : match.end()]
                start = None
    assert start is None, f"Incomplete {tag}"


def check_ids(source):
    ids = re.findall(r'\(uuid\s+"?([\w-]+)', source)
    assert ids and len(ids) == len(set(ids)), "Missing or duplicate KiCad item IDs"


def kicad(*args):
    proc = subprocess.run([KICAD, "sch", *args, SHEET], capture_output=True, text=True)
    if proc.returncode:
        print(proc.stdout, proc.stderr)
        if args[0] == "erc":
            print((BUILD / "erc.rpt").read_text())
        raise SystemExit(proc.returncode)


kicad("erc", "--exit-code-violations", "-o", BUILD / "erc.rpt")
kicad("export", "netlist", "--format", "kicadxml", "-o", BUILD / "Vision.xml")
doc = ET.parse(BUILD / "Vision.xml")
symbols = {p.get("part"): p.findall("pins/pin") for p in doc.findall("libparts/libpart")}
parts = {}
pins = set()
for comp in doc.findall("components/comp"):
    ref = comp.get("ref")
    lib = comp.find("libsource")
    kind = lib.get("part")
    assert lib.get("lib") == "Vision" and ref not in parts, ref
    parts[ref] = (kind, comp.findtext("value"))
    for pin in symbols[kind]:
        key = (ref, pin.get("num"), pin.get("name"), pin.get("type"))
        assert key not in pins, key
        pins.add(key)

rows = []
nets = doc.findall("nets/net")
for net in nets:
    name = net.get("name").removeprefix("/")
    nodes = net.findall("node")
    assert len(nodes) > 1, name
    assert sum(n.get("pintype") in ("output", "power_out") for n in nodes) == 1, name
    for node in nodes:
        ref, num, func, kind = (node.get(k) for k in ("ref", "pin", "pinfunction", "pintype"))
        pins.remove((ref, num, func, kind))
        rows.append([ref, *parts[ref], num, func, kind, name])
assert not pins, f"Missing terminals {pins}"
with (HW / "connections.csv").open() as f:
    header, *expected = csv.reader(f)
rows.sort(key=lambda row: (row[0], int(row[3])))
if rows != expected:
    print(
        "\n".join(
            difflib.unified_diff(
                [",".join(r) for r in expected], [",".join(r) for r in rows], "simulation", "KiCad"
            )
        )
    )
    raise SystemExit("KiCad wiring differs from the simulator")
# Save the actual pin manifest as well, so CI can compare the two byte-for-byte.
with (BUILD / "connections.csv").open("w", newline="") as f:
    w = csv.writer(f, lineterminator="\n")
    w.writerow(header)
    w.writerows(rows)
kicad("export", "pdf", "-o", ROOT / "docs" / "Vision.pdf")
print(f"ERC clean / {len(parts)} parts / {len(nets)} nets / {len(rows)} pins match")

# Delete every label from a scratch copy. Compare unordered sets of endpoints
# because KiCad will assign new net names. A disconnected lead fails even if
# the two ends in the original are identically labelled.
stripped = BUILD / "no-labels.kicad_sch"
sheet = SHEET.read_text()
check_ids(sheet)
labels = list(forms(sheet, "label"))
assert len(labels) == len(nets)
for form in labels:
    sheet = sheet.replace(form, "", 1)
stripped.write_text(sheet)
scratch = BUILD / "no-labels.xml"
subprocess.run(
    [KICAD, "sch", "export", "netlist", "--format", "kicadxml", "-o", scratch, stripped],
    check=True,
    capture_output=True,
)


def groups(xml):
    return sorted(
        sorted((n.get("ref"), n.get("pin")) for n in net.findall("node"))
        for net in xml.findall("nets/net")
    )


assert groups(doc) == groups(ET.parse(scratch)), "A signal depends on a label"
print("All endpoints connected by continuous wires with every label removed")

pcb = HW / "Vision.kicad_pcb"
drc = subprocess.run(
    [KICAD, "pcb", "drc", "--schematic-parity", "--exit-code-violations", "-o", BUILD / "drc.rpt", pcb],
    capture_output=True,
    text=True,
)
if drc.returncode:
    print((BUILD / "drc.rpt").read_text())
    raise SystemExit(drc.returncode)
print(drc.stdout)
# Independent geometric trace of the non-copper overlay. Optical crossings
# are separate levels, and only segment ends are joined.
adj = defaultdict(set)
board = pcb.read_text()
check_ids(board)
for line in forms(board, "gr_line"):
    if '(layer "User.1")' in line:
        edges = re.findall(r"\((?:start|end) ([-.\d]+) ([-.\d]+)\)", line)
        a, b = [tuple(round(float(v) * 1000) for v in point) for point in edges]
        adj[a].add(b)
        adj[b].add(a)
pads = {}
placed = set()
for block in forms(board, "footprint"):
    ref = re.search(r'property "Reference" "([^"]+)"', block)[1]
    assert ref in parts and ref not in placed, ref
    placed.add(ref)
    expected_models = [parts[ref][0]]
    if ref == "J1":
        expected_models.append("OpticalOverlay")
    models = re.findall(r'\(model "\$\{KIPRJMOD\}/Vision.3dshapes/([^"]+)\.wrl"', block)
    assert sorted(models) == sorted(expected_models), f"Wrong model on {ref}"
    for model in models:
        assert (HW / "Vision.3dshapes" / (model + ".wrl")).is_file(), model
    x, y = map(float, re.search(r"\(at ([-.\d]+) ([-.\d]+)\)", block).groups())
    for num, dx, dy in re.findall(r'\(pad "(\d+)" smd circle\s+\(at ([-.\d]+) ([-.\d]+)\)', block):
        pads[ref, num] = (round((x + float(dx)) * 1000), round((y + float(dy)) * 1000))
assert placed == parts.keys()
print(f"3D models verified for all {len(placed)} placements and the optical overlay")
reached = set()
for net in nets:
    if net.get("name").startswith("/O_"):
        a, b = [pads[n.get("ref"), n.get("pin")] for n in net.findall("node")]
        assert len(adj[a]) == len(adj[b]) == 1
        work = [a]
        seen = set()
        while work:
            p = work.pop()
            seen.add(p)
            assert len(adj[p]) <= 2
            work.extend(adj[p] - seen)
        assert b in seen and not reached.intersection(seen), net.get("name")
        reached.update(seen)
assert reached == set(adj) and len(pads) == 448
print("224 independent optical routes checked end to end")

# KiCad supplies the actual references, values and footprint identifiers.
# Keep a per-placement export plus a BOM grouped by interchangeable models.
kicad(
    "export",
    "bom",
    "--fields",
    "Reference,Value,Footprint",
    "--labels",
    "Reference,Value,Footprint",
    "--sort-asc",
    "-o",
    HW / "parts.csv",
)
notes = {
    "Host": "64-bit source and sink with static SPI configuration",
    "InputFIFO": "64 x 64-bit ingress buffer",
    "OutputFIFO": "64 x 64-bit egress buffer with reservations",
    "Sequencer": "Credit accounting and sample strobes",
    "Timebase": "32 GHz logical vector clock and deskew",
    "Supply": "External 5 V input interface",
    "Regulators": "Logic and analog rails plus detector bias and reference",
    "Bias": "8 laser setpoints + 8 modulator biases + 64 static weight controls",
    "DAC": "8-bit inverse-transfer LUT and DAC / 45 GHz pole",
    "RF": "Matched driver / gain 3 / 55 GHz pole",
    "CW": "CW optical carrier / 5 mW nominal",
    "MZM": "TFLN Mach-Zehnder / 3 V half-wave / 70 GHz pole",
    "Split": "Passive equal-power 1 to 8 optical fan-out",
    "Weight": "Two-output signed Mach-Zehnder weight cell",
    "Mux": "Eight-wavelength optical combiner",
    "Detector": "InGaAs PIN / 0.8 A per W / 50 GHz pole",
    "TIA": "Balanced transimpedance / 400 ohm / 40 GHz pole",
    "ADC": "Bipolar 8-bit ADC / 45 GHz input pole",
}
groups_by_model = defaultdict(list)
seen_refs = set()
with (HW / "parts.csv").open(encoding="utf-8-sig", newline="") as f:
    for ref, value, fp in list(csv.reader(f))[1:]:
        assert ref not in seen_refs
        seen_refs.add(ref)
        model, expected = parts[ref]
        assert expected == value and fp == "Vision:" + model
        assert (HW / "Vision.pretty" / (model + ".kicad_mod")).is_file()
        description = {"Weight": "MZI weight", "Mux": "WDM combiner"}.get(model, value)
        groups_by_model[model, description, fp].append(ref)
assert seen_refs == parts.keys()
with (HW / "BOM.csv").open("w", newline="") as f:
    w = csv.writer(f, lineterminator="\n")
    w.writerow(
        [
            "Item",
            "Qty",
            "References",
            "Description",
            "Footprint",
            "Ports each",
            "Model assumptions",
            "Sourcing",
        ]
    )
    for idx, ((model, desc, fp), refs) in enumerate(sorted(groups_by_model.items()), 1):
        refs.sort(key=lambda r: int(re.search(r"\d+", r)[0]))
        w.writerow(
            [
                idx,
                len(refs),
                " ".join(refs),
                desc,
                fp,
                len(symbols[model]),
                notes[model],
                "Concept module - MPN unselected",
            ]
        )
print(f"BOM covers all {len(seen_refs)} references in {len(groups_by_model)} lines")
