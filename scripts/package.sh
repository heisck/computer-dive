#!/usr/bin/env bash
# Puts what an installed Computer Dive consists of into a folder: scripts/package.sh DIR   (the release build of core/ has to be there)
set -euo pipefail
cd "$(dirname "$0")/.."
to=${1:?a folder to put it in}
mkdir -p "$to"/{ui,eyes,voice/sounds}
install -m 755 "${DIVE_BIN:-core/target/release/dive}" "$to/dive"
# All of the voice but its bench: one that is left out would only be missed on somebody else's computer.
shopt -s extglob
tar -c --exclude=__pycache__ ui/KIT.md ui/host ui/web ui/sounds eyes/dive_eyes.py \
  voice/!(bench).py \
  voice/requirements{,-cpu}.txt voice/sounds/model.onnx shell-extension README.md install.sh | tar -x -C "$to"
[ ! -f LICENSE ] || cp LICENSE "$to/"
