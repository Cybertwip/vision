#!/usr/bin/env python3
"""Check the sheet without regenerating it first. KiCad determines the nets."""
import csv
import difflib
import os
from pathlib import Path
import shutil
import subprocess
import xml.etree.ElementTree as ET


ROOT=Path(__file__).resolve().parents[1]
HW=ROOT/"hardware"
BUILD=ROOT/"build"
BUILD.mkdir(exist_ok=True)
KICAD=os.getenv("KICAD_CLI") or shutil.which("kicad-cli") or "/Applications/KiCad/KiCad.app/Contents/MacOS/kicad-cli"
SHEET=HW/"Vision.kicad_sch"


def kicad(*args):
    proc=subprocess.run([KICAD,"sch",*args,SHEET],capture_output=True,text=True)
    if proc.returncode:
        print(proc.stdout,proc.stderr)
        if args[0]=="erc":
            print((BUILD/"erc.rpt").read_text())
        raise SystemExit(proc.returncode)


kicad("erc","--exit-code-violations","-o",BUILD/"erc.rpt")
kicad("export","netlist","--format","kicadxml","-o",BUILD/"Vision.xml")
doc=ET.parse(BUILD/"Vision.xml")
symbols={p.get("part"):p.findall("pins/pin") for p in doc.findall("libparts/libpart")}
parts={}
pins=set()
for comp in doc.findall("components/comp"):
    ref=comp.get("ref")
    lib=comp.find("libsource")
    kind=lib.get("part")
    assert lib.get("lib")=="Vision" and ref not in parts, ref
    parts[ref]=(kind,comp.findtext("value"))
    for pin in symbols[kind]:
        key=(ref,pin.get("num"),pin.get("name"),pin.get("type"))
        assert key not in pins, key
        pins.add(key)

rows=[]
nets=doc.findall("nets/net")
for net in nets:
    name=net.get("name").removeprefix("/")
    nodes=net.findall("node")
    assert len(nodes)>1, name
    assert sum(n.get("pintype") in ("output","power_out") for n in nodes)==1, name
    for node in nodes:
        ref,num,func,kind=(node.get(k) for k in ("ref","pin","pinfunction","pintype"))
        pins.remove((ref,num,func,kind))
        rows.append([ref,*parts[ref],num,func,kind,name])
assert not pins, f"Missing terminals {pins}"
with (HW/"connections.csv").open() as f:
    header,*expected=csv.reader(f)
rows.sort(key=lambda row: (row[0],int(row[3])))
if rows!=expected:
    print("\n".join(difflib.unified_diff([",".join(r) for r in expected],[",".join(r) for r in rows],"simulation","KiCad")))
    raise SystemExit("KiCad wiring differs from the simulator")
# Save the actual pin manifest as well, so CI can compare the two byte-for-byte.
with (BUILD/"connections.csv").open("w",newline="") as f:
    w=csv.writer(f,lineterminator="\n")
    w.writerow(header)
    w.writerows(rows)
kicad("export","pdf","-o",ROOT/"docs"/"Vision.pdf")
print(f"ERC clean / {len(parts)} parts / {len(nets)} nets / {len(rows)} pins match")

# Delete every label from a scratch copy. Compare unordered sets of endpoints
# because KiCad will assign new net names. A disconnected lead fails even if
# the two ends in the original are identically labelled.
stripped=BUILD/"no-labels.kicad_sch"
lines=SHEET.read_text().splitlines()
assert sum(line.startswith("(label ") for line in lines)==len(nets)
stripped.write_text("\n".join(line for line in lines if not line.startswith("(label "))+"\n")
scratch=BUILD/"no-labels.xml"
subprocess.run([KICAD,"sch","export","netlist","--format","kicadxml","-o",scratch,stripped],check=True,capture_output=True)
def groups(xml):
    return sorted(sorted((n.get("ref"),n.get("pin")) for n in net.findall("node")) for net in xml.findall("nets/net"))
assert groups(doc)==groups(ET.parse(scratch)), "A signal depends on a label"
print("All endpoints connected by continuous wires with every label removed")

pcb=HW/"Vision.kicad_pcb"
drc=subprocess.run([KICAD,"pcb","drc","--schematic-parity","--exit-code-violations","-o",BUILD/"drc.rpt",pcb],capture_output=True,text=True)
if drc.returncode:
    print((BUILD/"drc.rpt").read_text())
    raise SystemExit(drc.returncode)
print(drc.stdout)
# Independent geometric trace of the non-copper overlay. Optical crossings
# are separate levels, and only segment ends are joined.
from collections import defaultdict
import re
adj=defaultdict(set)
board=pcb.read_text()
for line in board.splitlines():
    if line.startswith("(gr_line ") and '(layer "User.1")' in line:
        edges=re.findall(r'\((?:start|end) ([-.\d]+) ([-.\d]+)\)',line)
        a,b=[tuple(round(float(v)*1000) for v in point) for point in edges]
        adj[a].add(b)
        adj[b].add(a)
pads={}
for block in board.split('\n(footprint ')[1:]:
    ref=re.search(r'property "Reference" "([^"]+)"',block)[1]
    x,y=map(float,re.search(r'\(at ([-.\d]+) ([-.\d]+)\)',block).groups())
    for num,dx,dy in re.findall(r'\(pad "(\d+)" smd circle \(at ([-.\d]+) ([-.\d]+)\)',block):
        pads[ref,num]=(round((x+float(dx))*1000),round((y+float(dy))*1000))
reached=set()
for net in nets:
    if net.get("name").startswith("/O_"):
        a,b=[pads[n.get("ref"),n.get("pin")] for n in net.findall("node")]
        assert len(adj[a])==len(adj[b])==1
        work=[a]
        seen=set()
        while work:
            p=work.pop()
            seen.add(p)
            assert len(adj[p])<=2
            work.extend(adj[p]-seen)
        assert b in seen and not reached.intersection(seen),net.get("name")
        reached.update(seen)
assert reached==set(adj) and len(pads)==448
print("224 independent optical routes checked end to end")
for file in re.findall(r'\(model "\$\{KIPRJMOD\}/([^"]+)"',board):
    assert (HW/file).is_file(),file
