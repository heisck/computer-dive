#!/usr/bin/env bash
# Runs independent tests, three private desktops at a time, then tells how each ended and what failed.
#   scripts/suite.sh                                       # every suite that needs no AI
#   scripts/suite.sh ai                                    # those that use your AI subscription
#   scripts/suite.sh "tests/hops.py desk 7" tests/live.py  # these, each with its arguments
# Logs, with the core's trace, go to tests/logs/; `scripts/timeline.py LOG` shows what took how long.
set -uo pipefail
cd "$(dirname "$0")/.."
mkdir -p tests/logs
quick=("tests/people.py stand" "tests/people.py stand2" "tests/people.py free" tests/{live,this,acts,reflex,desk_control,apps,instant,together,sound,frames,learn,paste,openai,snap,first_click}.py)
ai=("tests/people.py hostile" "tests/people.py live"{1..11} "tests/listen.py sonnet "{1,2,4} tests/play.py tests/over_video.py "tests/hops.py "{studio,shops,desk}" $RANDOM")
case "${1:-}" in "") set -- "${quick[@]}" ;; ai) set -- "${ai[@]}" ;; esac
# A copy, so that a build meanwhile changes nothing for the tests.
bin=$(mktemp "${TMPDIR:-/tmp}/dive-XXXXXX"); trap 'rm -f "$bin"' EXIT
cp "${DIVE_BIN:-core/target/release/dive}" "$bin"; chmod +x "$bin"; export DIVE_BIN=$bin DIVE_DEBUG=1
one() {
  local n=${1#tests/} f; n=${n//[ \/]/-}; f=tests/logs/$n.log
  # shellcheck disable=SC2086
  timeout 170 scripts/headless.sh python3 -u $1 >"$f" 2>&1; local e=$?
  echo "$n: exit $e $(grep -a '^FAIL' "$f" | grep -av '^FAILED `' | cut -c1-300)"; [ $e = 0 ]
}
export -f one
printf '%s\0' "$@" | xargs -0 -P3 -I{} bash -c 'one "$1"' _ {}
