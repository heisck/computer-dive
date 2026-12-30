#!/usr/bin/env bash
# Runs independent tests, three private desktops at a time (JOBS=2 for two), then tells how each ended and what failed.
#   scripts/suite.sh                                       # every suite that needs no AI
#   scripts/suite.sh ai                                    # those that use your AI subscription
#   scripts/suite.sh "tests/hops.py desk 7" tests/live.py  # these, each with its arguments
#   scripts/suite.sh "SCALE=1.25 tests/place.py"           # on a screen set up differently (see headless.sh)
# Logs, with the core's trace, go to tests/logs/; `scripts/timeline.py LOG` shows what took how long.
set -uo pipefail
cd "$(dirname "$0")/.."
mkdir -p tests/logs
# A screen like many laptops have: 1920×1080 shown at 125%.
big="SCALE=1.25 SIZE=1920x1080"
quick=("tests/people.py stand" "tests/people.py stand2" "tests/people.py free" tests/{place,sharing,unasked,harmless,unmeant,corners,live,this,acts,reflex,desk_control,apps,instant,together,sound,frames,learn,paste,openai,snap,first_click,front,kept,coaching,holding,opening,early,speech,speech_broken,fresh,slow_line,looking,mistaken,arrange,after_own,redrawn,office,desktop,arrive,cancel,clipboard,clone_panel,goes_on,halves,breaks_in,right_person,prefs,silent,shortcuts,over_selection,own_panels,places,plays,streamed,timed,tolerant,waits,unseeing,shifts,x11_click}.py "tests/theirs.py "{chrome,firefox} "tests/scrolled.py "{chrome-read,firefox} "tests/slow_page.py "{chrome-read,firefox} "tests/fresh_page.py "{chrome-read,firefox} tests/cell_away.py "tests/wait_away.py "{chrome-read,firefox} "tests/redrawn.py firefox" "tests/rounds.py "{chrome,firefox,gtk,qt}
  "$big tests/chain.py "{firefox,chrome} "$big tests/browsers.py "{firefox,chrome-read} "$big tests/sight.py "{firefox,chrome-read,own} "$big tests/scene.py "{firefox,chrome,own} "$big tests/theirs.py firefox" "$big tests/desk_control.py" "$big tests/scale.py" "$big tests/places.py" "DIVE_SHOW_POINTER=1 tests/pointer.py" "DIVE_SHOW_POINTER=1 $big tests/pointer.py")
ai=("$big tests/speed.py "{boards,threads,cards,moles}" firefox" "tests/noise.py "{family,video,scraps} "tests/noise.py "{family,video}" --audio" "tests/people.py hostile" "tests/people.py live"{1..11} "tests/learning.py "{form,game,wish,repair} "tests/listen.py sonnet "{1,2,4} tests/play.py tests/over_video.py "tests/own_voice.py ai" tests/talk_to_me.py "tests/hops.py "{studio,shops,desk}" $RANDOM")
case "${1:-}" in "") set -- "${quick[@]}" ;; ai) set -- "${ai[@]}" ;; esac
# A copy, so that a build meanwhile changes nothing for the tests.
bin=$(mktemp "${TMPDIR:-/tmp}/dive-XXXXXX"); trap 'rm -f "$bin"' EXIT
cp "${DIVE_BIN:-core/target/release/dive}" "$bin"; chmod +x "$bin"; export DIVE_BIN=$bin DIVE_DEBUG=1
one() {
  local t=tests/${1#*tests/} n f; n="${t#tests/} ${1%%tests/*}"; n=${n% }; n=${n//[ \/]/-}; f=tests/logs/$n.log   # the same test on another screen has a log of its own
  # shellcheck disable=SC2086
  timeout 300 env ${1%%tests/*} scripts/headless.sh python3 -u $t >"$f" 2>&1; local e=$?
  echo "$n: exit $e $(grep -a '^FAIL' "$f" | grep -av '^FAILED `' | cut -c1-300)"; [ $e = 0 ]
}
export -f one
printf '%s\0' "$@" | xargs -0 -P"${JOBS:-3}" -I{} bash -c 'one "$1"' _ {}
