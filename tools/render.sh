#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
cli="${KICAD_CLI:-$(command -v kicad-cli || echo /Applications/KiCad/KiCad.app/Contents/MacOS/kicad-cli)}"
mkdir -p build/khome docs
export HOME="$PWD/build/khome" XDG_CACHE_HOME="$PWD/build/khome"
"$cli" pcb render --width "${WIDTH:-2430}" --height "${HEIGHT:-2700}" --rotate '31,0,353' --zoom 0.95 --floor --background opaque --quality "${QUALITY:-high}" --output "${OUTPUT:-docs/Vision-3D.png}" "$PWD/hardware/Vision.kicad_pcb"
