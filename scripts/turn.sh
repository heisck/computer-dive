#!/usr/bin/env bash
# Takes turns, so that several people or agents working at once don't overload the computer and spoil each other's timings.
#   scripts/turn.sh desk scripts/headless.sh python3 tests/live.py     # at most 4 private desktops at a time (DESKS=…)
#   scripts/turn.sh build cargo build --release                        # one build at a time
#   scripts/turn.sh alone scripts/headless.sh python3 bench/flow.py    # nothing else meanwhile: for numbers that are compared
set -uo pipefail
kind=${1:?desk, build or alone}; shift
dir=${XDG_RUNTIME_DIR:-/tmp}/dive-turns; mkdir -p "$dir"
# Everybody but `alone` shares this one.
exec 8>"$dir/all"
if [ "$kind" = alone ]; then flock 8; exec "$@"; fi
flock -s 8
n=1; [ "$kind" = desk ] && n=${DESKS:-4}
while :; do
  for i in $(seq "$n"); do exec 9>"$dir/$kind-$i"; flock -n 9 && exec "$@"; done
  sleep 0.3
done
