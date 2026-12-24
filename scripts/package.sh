#!/usr/bin/env bash
# Puts what an installed Computer Dive consists of into a folder: scripts/package.sh DIR   (the release build of core/ has to be there)
set -euo pipefail
cd "$(dirname "$0")/.."
to=${1:?a folder to put it in}
mkdir -p "$to"/{ui,eyes,voice/sounds}
install -m 755 "${DIVE_BIN:-core/target/release/dive}" "$to/dive"
tar -c --exclude=__pycache__ ui/KIT.md ui/host ui/web ui/sounds eyes/dive_eyes.py \
  voice/{dive_gate,dive_keep,dive_link,dive_names,dive_session,dive_sounds,dive_speak,dive_stt,dive_text,dive_voice,echo,speak_models,speak_text}.py \
  voice/requirements{,-cpu}.txt voice/sounds/model.onnx shell-extension README.md install.sh | tar -x -C "$to"
[ ! -f LICENSE ] || cp LICENSE "$to/"
