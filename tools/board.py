#!/usr/bin/env python3
"""Two-layer connectivity demonstrator, using the schematic's routing trees."""

from collections import defaultdict
from schematic import ROOT, nets, layout, parts, paths, uid

LIB = ROOT / "Vision.pretty"
MODELS = ROOT / "Vision.3dshapes"
LIB.mkdir(exist_ok=True)
MODELS.mkdir(exist_ok=True)
(ROOT / "fp-lib-table").write_text(
    '(fp_lib_table (version 7) (lib (name "Vision") (type "KiCad") (uri "${KIPRJMOD}/Vision.pretty") (options "") (descr "Concept module carriers")))\n'
)
S = 0.4


def xy(pos):
    x, y = pos
    return f"{20+x*S:.4f} {16+y*S:.4f}"


def ident(key):
    return f'(uuid "{uid(("board",key))}")'


def optical(net):
    return net.startswith("O_")


board = ["""(kicad_pcb (version 20241229) (generator "pcbnew") (general (thickness 1.6))
(paper "A1" portrait)
(layers (0 "F.Cu" signal) (2 "B.Cu" signal)
(9 "F.Adhes" user) (11 "B.Adhes" user) (13 "F.Paste" user) (15 "B.Paste" user)
(5 "F.SilkS" user) (7 "B.SilkS" user) (1 "F.Mask" user) (3 "B.Mask" user)
(17 "Dwgs.User" user) (19 "Cmts.User" user) (21 "Eco1.User" user) (23 "Eco2.User" user)
(25 "Edge.Cuts" user) (27 "Margin" user) (31 "F.CrtYd" user) (29 "B.CrtYd" user)
(35 "F.Fab" user) (33 "B.Fab" user) (39 "User.1" user "Optical paths"))
(setup (pad_to_mask_clearance 0) (tenting front back)
(stackup
(layer "F.SilkS" (type "Top Silk Screen"))
(layer "F.Paste" (type "Top Solder Paste"))
(layer "F.Mask" (type "Top Solder Mask") (color "Black") (thickness 0.01))
(layer "F.Cu" (type "copper") (thickness 0.035))
(layer "dielectric 1" (type "core") (thickness 1.51) (material "FR4") (epsilon_r 4.5) (loss_tangent 0.02))
(layer "B.Cu" (type "copper") (thickness 0.035))
(layer "B.Mask" (type "Bottom Solder Mask") (color "Black") (thickness 0.01))
(layer "B.Paste" (type "Bottom Solder Paste"))
(layer "B.SilkS" (type "Bottom Silk Screen"))))
(net 0 "")"""]
codes = {net: i + 1 for i, net in enumerate(sorted(nets))}
contacts = defaultdict(list)
for net, ends in nets.items():
    board.append(f'(net {codes[net]} "/{net}")')
    for ref, pin, signal, kind, side, pos in ends:
        contacts[ref].append((pin, signal, kind, side, pos, net))


def footprint(ref, local):
    model, value = parts[ref]
    x, y, w, h = layout[ref]
    fp_id = "Vision:" + model if local else model
    fp = [f'(footprint "{fp_id}"']
    if local:
        fp.append(
            f'(layer "F.Cu") (uuid "{uid(("fp",ref))}") (at {xy((x,y))}) (path "/{uid(ref)}") (sheetname "/") (sheetfile "Vision.kicad_sch")'
        )
    else:
        fp.append('(version 20241229) (generator "pcbnew") (layer "F.Cu")')
    fp.append(
        f'(property "Reference" "{ref if local else "REF**"}" (at 0 {-S*h-1.0:.4f} 0) (layer "F.SilkS") (effects (font (size 0.92 0.92) (thickness 0.15))))'
    )
    fp.append(
        f'(property "Value" "{value if local else model}" (at 0 0 0) (layer "F.Fab") (hide yes) (effects (font (size 0.65 0.65) (thickness 0.12))))'
    )
    fp.append("(attr smd)")
    for layer, dx, dy in (("F.Fab", 0, 0), ("F.SilkS", 0.18, 0.04), ("F.CrtYd", 1.8, 0.28)):
        half_w, half_h = S * w + dx, S * h + dy
        fp.append(
            f'(fp_rect (start {-half_w:.4f} {-half_h:.4f}) (end {half_w:.4f} {half_h:.4f}) (stroke (width {0.05 if layer=="F.CrtYd" else 0.1}) (type default)) (fill none) (layer "{layer}"))'
        )
    for num, signal, kind, side, (px, py), net in sorted(contacts[ref]):
        a, b = (px - x) * S, (py - y) * S
        if optical(net):
            fp.append(
                f'(fp_circle (center {a:.4f} {b:.4f}) (end {a+0.24:.4f} {b:.4f}) (stroke (width 0.1) (type default)) (fill none) (layer "User.1"))'
            )
            fp.append(
                f'(fp_text user "{num}" (at {a-0.7*side:.4f} {b:.4f}) (layer "F.Fab") (effects (font (size 0.35 0.35) (thickness 0.06))))'
            )
            # Passive, isolated alignment/continuity coupon for the optical overlay.
            conn = (
                f'(net {codes[net]} "/{net}") (pinfunction "{signal}") (pintype "{kind}")'
                if local
                else ""
            )
            fp.append(
                f'(pad "{num}" smd circle (at {a:.4f} {b:.4f}) (size 0.50 0.50) (layers "F.Cu" "F.Mask") {conn})'
            )
        else:
            conn = (
                f'(net {codes[net]} "/{net}") (pinfunction "{signal}") (pintype "{kind}")'
                if local
                else ""
            )
            fp.append(
                f'(pad "{num}" smd roundrect (at {a:.4f} {b:.4f}) (size 0.85 0.48) (layers "F.Cu" "F.Paste" "F.Mask") (roundrect_rratio 0.17) {conn})'
            )
    fp.append(
        f'(model "${{KIPRJMOD}}/Vision.3dshapes/{model}.wrl" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))'
    )
    if ref == "J1":
        fp.append(
            '(model "${KIPRJMOD}/Vision.3dshapes/OpticalOverlay.wrl" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))'
        )
    fp.append(")")
    return "\n".join(fp)


for ref, (kind, _) in parts.items():
    board.append(footprint(ref, True))
    (LIB / f"{kind}.kicad_mod").write_text(footprint(ref, False) + "\n")

vias = 0
tracks = 0
for net, path in paths.items():
    layers = defaultdict(set)
    for a, b in path.segments:
        if optical(net):
            board.append(
                f'(gr_line (start {xy(a)}) (end {xy(b)}) (stroke (width 0.25) (type solid)) (layer "User.1") {ident(("guide",net,a,b))})'
            )
        layer = "F.Cu" if a[1] == b[1] else "B.Cu"
        layers[a].add(layer)
        layers[b].add(layer)
        width = 0.28 if net in ("VDD", "VANA", "GND", "VPD", "VIN5") else 0.16
        board.append(
            f'(segment (start {xy(a)}) (end {xy(b)}) (width {width}) (layer "{layer}") (net {codes[net]}) {ident((net,a,b))})'
        )
        tracks += 1
    for p, ls in layers.items():
        if len(ls) > 1:
            board.append(
                f'(via (at {xy(p)}) (size 0.55) (drill 0.30) (layers "F.Cu" "B.Cu") (net {codes[net]}) {ident((net,p))})'
            )
            vias += 1


def edge(a, b):
    board.append(
        f'(gr_line (start {xy(a)}) (end {xy(b)}) (stroke (width 0.05) (type solid)) (layer "Edge.Cuts") {ident(("edge",a,b))})'
    )


for x, sx in [(32, 1), (1320, -1)]:
    for y, sy in [(14, 1), (1740, -1)]:
        board.append(
            f'(gr_circle (center {xy((x+12*sx,y+12*sy))}) (end {xy((x+12*sx+4,y+12*sy))}) (stroke (width 0.05) (type solid)) (fill no) (layer "Edge.Cuts") {ident((x,y))})'
        )
edge((32, 14), (1320, 14))
edge((1320, 14), (1320, 1740))
edge((1320, 1740), (32, 1740))
edge((32, 1740), (32, 14))


def silk(x, y, text, size=1.2):
    board.append(
        f'(gr_text "{text}" (at {xy((x,y))} 0) (layer "F.SilkS") {ident((text,x,y))} (effects (font (size {size} {size}) (thickness {size/6}))))'
    )


silk(322, 26, "V I S I O N    /    64", 3.6)
silk(965, 26, "PHOTONIC   MATRIX   PROCESSOR       +       32 GHz   TARGET", 1.6)
silk(340, 198, "HOST     >     INGRESS     /     64 BIT", 1.25)
silk(850, 186, "64 BIT     /     EGRESS     >     HOST", 1.25)
silk(910, 286, "REV A      /      CONNECTIVITY MODEL", 1.6)
for i in range(8):
    y = 480 + 164 * i
    silk(214, y - 36, f"0{i}   /   {1548+2*i} nm", 1.65)
    silk(1014, y + 39, f"BALANCED   RX   {i}", 1.18)
    silk(370, y + 36, "MODULATION", 1.12)
    silk(214, y + 45, "8 BIT DAC", 1.1)
    silk(1120, y + 31, "8 BIT ADC", 1.1)
silk(324, 1726, "01   /   EO   ENCODER", 1.8)
silk(640, 1726, "02   /   WEIGHT   BANK", 1.8)
silk(1034, 1726, "03   /   WDM   DECODER", 1.8)
silk(850, 310, "O_    /    ISOLATED   TEST   COUPONS", 1.05)
board.append(")")
(ROOT / "Vision.kicad_pcb").write_text("\n".join(board) + "\n")
print(f"{tracks} copper segments, {vias} vias, {sum(map(optical,nets))} optical routes")

from models import emit_models

emit_models(MODELS, S, layout, parts, contacts, paths)
