#!/usr/bin/env python3
"""Package the three release targets from tools/build.sh on macOS."""

import hashlib
import os
from pathlib import Path
import plistlib
import shutil
import struct
import subprocess
import tarfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
os.chdir(ROOT)
DIST = ROOT / "dist"
DIST.mkdir(exist_ok=True)
(ROOT / "build").mkdir(exist_ok=True)
ASSETS = ROOT / "assets"


def run(*args):
    subprocess.run(args, check=True)


def put(src, dest):
    dest.parent.mkdir(exist_ok=True, parents=True)
    shutil.copyfile(src, dest)
    dest.chmod(0o755)


def zip_files(name, files):
    archive = DIST / f"Vision64-{name}.zip"
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as f:
        for src, rel in files:
            f.write(src, rel)
    with zipfile.ZipFile(archive) as f:
        assert f.testzip() is None
    return archive


def mac():
    bundle = DIST / "Vision 64.app"
    contents = bundle / "Contents"
    res = contents / "Resources"
    res.mkdir(exist_ok=True, parents=True)
    exe = contents / "MacOS" / "vision"
    put("target/release/vision", exe)
    icons = bytearray()
    tmp = ROOT / "build" / "icon.png"
    for name, side in [
        (b"icp4", 16),
        (b"ic11", 32),
        (b"icp5", 32),
        (b"ic12", 64),
        (b"ic07", 128),
        (b"ic13", 256),
        (b"ic08", 256),
        (b"ic14", 512),
        (b"ic09", 512),
        (b"ic10", 1024),
    ]:
        subprocess.run(
            ["sips", "-z", str(side), str(side), ASSETS / "vision.png", "--out", tmp],
            check=True,
            stdout=subprocess.DEVNULL,
        )
        data = tmp.read_bytes()
        icons += struct.pack(">4sI", name, len(data) + 8) + data
    (res / "Vision.icns").write_bytes(struct.pack(">4sI", b"icns", len(icons) + 8) + icons)
    plist = dict(
        CFBundleName="Vision 64",
        CFBundleDisplayName="Vision 64",
        CFBundleExecutable="vision",
        CFBundleIdentifier="com.cybertwip.vision64",
        CFBundleIconFile="Vision.icns",
        CFBundlePackageType="APPL",
        CFBundleShortVersionString="0.1.0",
        CFBundleVersion="1",
        NSHighResolutionCapable=True,
    )
    (contents / "Info.plist").write_bytes(plistlib.dumps(plist))
    run("plutil", "-lint", contents / "Info.plist")
    run("codesign", "--force", "--sign", "-", bundle)
    run("codesign", "--verify", "--strict", bundle)
    run(exe, "--check")
    return zip_files(
        "macOS",
        [
            (p, p.relative_to(DIST))
            for p in sorted(contents.rglob("*"))
            if p.is_file() and p.name != ".DS_Store"
        ],
    )


def linux():
    folder = DIST / "Vision64-Linux"
    put("target/x86_64-unknown-linux-gnu/release/vision", folder / "vision")
    shutil.copyfile(ASSETS / "vision.png", folder / "vision64.png")
    (folder / "README.txt").write_text(
        "Vision 64 for x86-64 Linux\n\nRun ./vision on a desktop with X11 or XWayland, OpenGL, and glibc 2.28+.\nRun ./vision --check for a headless self-test, or ./vision --help for batch options.\n"
    )
    archive = DIST / "Vision64-Linux.tar.gz"
    with tarfile.open(archive, "w:gz") as tar:
        for p in ["vision", "vision64.png", "README.txt"]:
            tar.add(folder / p, arcname=folder.name + "/" + p)
    with tarfile.open(archive) as tar:
        assert tar.getmember(folder.name + "/vision").mode & 0o111
    return archive


def windows():
    exe = DIST / "Vision 64.exe"
    put("target/x86_64-pc-windows-gnu/release/vision.exe", exe)
    return zip_files("Windows", [(exe, exe.name)])


def kicad():
    files = []
    for p in sorted(Path("hardware").rglob("*")):
        if p.is_file() and (
            p.suffix
            in {".kicad_sym", ".kicad_sch", ".kicad_pcb", ".kicad_pro", ".kicad_mod", ".wrl", ".csv"}
            or p.name in {"fp-lib-table", "sym-lib-table"}
        ):
            files.append((p, p))
    for p in [
        "docs/Vision.pdf",
        "docs/Vision-3D.png",
        "docs/response.csv",
        "docs/Simulator.png",
        "README.md",
    ]:
        if Path(p).exists():
            files.append((p, p))
    return zip_files("KiCad", files)


for archive in (mac(), windows(), linux(), kicad()):
    print(f"{archive.name}  {archive.stat().st_size:,} bytes")
with (DIST / "SHA256SUMS").open("w") as f:
    for p in sorted(DIST.glob("Vision64-*.*")):
        if p.is_file():
            f.write(f"{hashlib.sha256(p.read_bytes()).hexdigest()}  {p.name}\n")
