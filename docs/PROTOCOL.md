# Protocol between the parts

`dive` (Rust, `core/`) is the hub. Every other part connects to its Unix socket and speaks JSON lines (one object per line,
`t` is the message type). Socket: `$DIVE_SOCK`, else `$XDG_RUNTIME_DIR/computer-dive/core.sock` (mode 0600).
The first line from a client is `{"t":"hello","role":"voice"|"ui"|"speak"|"mcp"|"ctl","token":"…"}`; the token is in `$DIVE_TOKEN`
for parts the core starts. Unknown message types and fields are ignored, so parts can be upgraded separately.
Screen coordinates are logical pixels of the whole desktop, origin top-left. Times are milliseconds.

## voice → core
| `t` | Fields | Meaning |
|---|---|---|
| `partial` | `utt`, `text`, `stable`, `audio_ms`, `behind`?, `over`? | Live text of the utterance so far. `stable` is the prefix that two readings agree on. It may still change until it has been sent as a clause. |
| `clause` | `utt`, `seq`, `text`, `final`, `end_ms`, `lag_ms`, `quiet_ms`?, `decode_ms`, `gate_ms`, `cut`?, `then`?, `whole`?, `behind`?, `over`? | A finished instruction, sent while the user may still be talking. `final` = the user stopped (with an empty `text` when all of it had been sent). `cut` = not a whole one, but what was certain when the core asked for it. `whole` = everything said in the utterance, only on the `final` one and only when reading it all once more showed that an earlier clause was misheard: it takes the place of all of them. `behind` = said much more quietly than what came within two seconds before it or straight after it: most likely somebody else, a television, another room; never carried out unread, and the model that listens is told, so that it judges whether it was for us. `partial` carries it too. `end_ms` = when its last word ended in the audio, `lag_ms` = now minus that. |
| | `over` | In both: by how many dB, at its best quarter of a second, the voice rises above what is left of the sound the computer plays. Absent while nothing plays or that can't be told. Under 0 it was that sound; from 2.5 on somebody clearly spoke, whosever voice it is. |
| `vad` | `speaking` | Speech started or stopped. |
| `level` | `v` (0–1) | Mic loudness, ~20/s, for the ripple. Silence (under 0.02) is sent once, as 0. |
| `clear` | `on` | Whether the user can be told apart from what the speakers play (the echo filter has settled). While `false`, words heard over sound may be the video's. |
| `sound` | `sound` | One of the wanted sounds was just heard: `finger snap`, `clap`, `knock`, `doorbell`. What a program asked for with `when(sound, …)` runs without the model. |
| `ready` / `error` | `detail` | |

## core → voice
`{"t":"hotwords","words":[≤25]}` names on screen now · `{"t":"mic","on":bool}` · `{"t":"duck","on":bool}` our own media is playing ·
`{"t":"cut","utt":n}` this utterance is meant for us and can be begun on: send what is certain of it now, as a `clause` with `cut` (`sure`: a whole command with only an "um" behind it, sent as if they had paused) ·
`{"t":"sounds","want":[…]}` the sounds to listen for, on connecting and whenever it changes; while it is empty none of that runs.

## core → speak (`voice/dive_speak.py`)
Answers said aloud. Off unless the user asks for it; the core starts the process when an answer is about to need it, and it ends itself after 5 idle minutes.
`{"t":"speak","text","start"?,"end"?}` the next piece of an answer as it is written; what may be said of it, and where it is parted, is decided there ·
`{"t":"hush"}` silence at once, and nothing more of what was given so far · `{"t":"soften"}` a quarter as loud for 2 s: the user is speaking ·
`{"t":"voice","name"}` · `{"t":"clone","do":"open"|"record"|"stop"|"play"|"use"|"delete"|"close"}` the panel for the user's own voice.

## speak → core
| `t` | Fields | Meaning |
|---|---|---|
| `ready` | `voices`, `detail` | On connecting, and whenever the voices change. `mine` is the user's own. |
| `saying` | `text` | This word (or a few) begins to be heard now. The core ignores it when the microphone brings it back at that time. |
| `quiet` | | The answer is over, or was hushed. |
| `voice` | `name` | The user took this one in the panel; the core remembers it. |
| `clone` / `clone_level` | as to the UI | Passed on to the panel. While `state` is `recording` or `playing`, the core switches the voice part's microphone off. |
| `error` | `detail` | |

Its sound is played as the client `computer-dive-speech`, not `computer-dive`, so that the core sees it as something the computer plays and the echo
filter takes it out of the microphone like a video's.

## core → ui
| `t` | Fields |
|---|---|
| `cursor` | `x`,`y`, `act`: `move`\|`click`\|`type`\|`scroll`\|`drag`\|`idle` |
| `predict` | `box`:[x,y,w,h] or `null`, `label` — what the agent expects to act on next, shown before the user finishes |
| `draw` | `id`, `shapes`: [Shape], `ttl`? (ms) — replaces the drawing with the same `id` |
| `erase` | `id`? (none = every drawing and the answer, `say` = the answer), `keep`? — the work is clearing its drawings, so an answer not yet read stays |
| `widget` | `id`, `html`, `x`?,`y`?,`w`?,`h`?, `title`?, `at`? [x,y] — model-made HTML in a sandbox, no network; the core puts it on free screen |
| `widget_close` | `id` |
| `say_delta` | `text`, `start`?, and with `start` the look below — the next piece of an answer as the model writes it; `start: true` begins a new answer |
| `say` | `text`, `tone`: `info`\|`done`\|`warn`\|`ask` — the whole answer (or a question: the user replies by voice or typing). If `say_delta` already showed it, it is only finished. Its look: `at` [x,y] where the cursor writes it, `plain` (the background is calm, so no bubble), `dark` (the background is dark), `color`, `size`. The same words again with another look are restyled in place. `n` numbers it for `note`. An answer that isn't read yet is not replaced: the next one waits, unless it has `now` (also on the first `say_delta`): the user has said something since the last one, or is being asked; then what still waits is dropped |
| `say_move` | `plain`: false — something has come up under the words, so they get a bubble. They stay where they are: once a letter can be seen, an `at` is only taken for the same words restyled |
| `dock` | `v`: `top`\|`bottom`, `h`: `left`\|`center`\|`right` — moves the bead |
| `sounds` | `on` — the sound as it drops down at the start, the only one it makes; remembered |
| `colors` | `orb`?, `liquid`?, `cursor`? — `#rrggbb`, or empty for its own colour: the bead's glass, what moves in it, the cursor (with its rings and its streak). A part that isn't named stays as it is; remembered |
| `state` | `mode`: `idle`\|`listening`\|`thinking`\|`acting` |
| `goal` | `text` — two or three words under the bead for what a longer job is after; empty takes them away. While the model thinks for long it says so there |
| `level` | `v` — moves the ripple while the mode is `listening` |
| `vad` | `speaking` — `false` ends `listening` |
| `clone` | `state`: `ready`\|`recording`\|`recorded`\|`playing`\|`making`\|`done`\|empty (closed), `text` to read out, `have` (there is a voice of theirs), `why` (what was wrong with the last try) — the panel for the user's own voice |
| `clone_level` | `v` (0–1) — how loud they are while they record |
| `pass` | `ms` — our windows let the pointer through for this long: the agent is about to click what lies under them |

The UI is one round bead that never opens up. What it does shows inside it (idle, listening, working for `thinking` and `acting`), and it never shows the transcript
or steps, only the `goal` of a longer job below it; `transcript` is ignored. There are no confirm cards or yes/no buttons. `cursor` with `act: "idle"` may
come without `x`,`y`: the cursor flies back into the bead. Answers may use **bold**, `code`, line breaks and short
lists; links show as their text.

Shape: `{"k":"path","d":"<svg path>"}` · `circle` `x,y,r` · `rect` `x,y,w,h,r?` · `arrow` `x1,y1,x2,y2` · `text` `x,y,text,size?` ·
`highlight` `x,y,w,h` · `step` `x,y,n` (numbered badge). All take `color?` (name or hex), `width?`, `fill?`. Strokes and handwriting animate
in as if drawn by the cursor (a small shape in under 250 ms). Ink is blue unless `color` says otherwise. Drawings with
different ids stay until erased or their `ttl` passes.

## ui → core
`{"t":"text","text"}` typed request · `{"t":"stop"}` cancel everything · `{"t":"mic","on"}` · `{"t":"quit"}` · `{"t":"clone","do"}` a button of that panel ·
`{"t":"takeover","by":"mouse"|"esc"}` · `{"t":"widget_event","id","data"}` · `{"t":"ui_bounds","rects":[[x,y,w,h]],"bead":[[x,y,w,h]],"controls":[{"id","widget"?,"panel","role","name","state","rect":[x,y,w,h]}]}` (`bead`: those of `rects` that are the icon; `controls`: what there is to press in widgets and the recording panel, which the model presses by name) · `{"t":"typing"}` the input was opened
where the bead, the answer and widgets are now, so the core knows when to send `pass` ·
`{"t":"note","n","box"}` where answer `n` is, so the next one knows whether it was read and what is under it.
A takeover by `esc` ends the job. One by `mouse` changes nothing where our extension is loaded: the agent and the user each have their pointer. Without it,
or with a copy too old for `Point`, the hands wait until the mouse has been still for 1.5 s, and then the job goes on.

## GNOME Shell extension (session D-Bus)
Name `org.computerdive.Shell`, path `/org/computerdive/Shell`, interface `org.computerdive.Shell`:
`GetWindows() → s` JSON `[{id,title,app,pid,x,y,w,h,focused,minimized,workspace,z,coming,held}]` (frame rect, stacking order; `coming`: made but not drawn yet; `held`: a view of the desktop's own has the keyboard) ·
`Now() → (t n, t input, s windows)`: the same with its number and when a keyboard or mouse was last used (ms, monotonic), and signal `Windows(t n, s windows)` whenever one of them
changes, so nobody has to ask again or wait a while and look; a copy without them is asked with `GetWindows` ·
`FocusWindow(t id) → b` · `OpenApp(s desktop-file, b another-window) → b`, as a click in the dock does it, so no "… is ready" message · `WindowAction(t id, s what) → b`, where id 0 is the focused window (never one of ours) and
`what` is `minimize`, `maximize`, `restore`, `close`, `fullscreen`, `center`, `left`, `right`, `top`, `bottom`, `top-left`,
`top-right`, `bottom-left`, `bottom-right`, `larger`, `smaller`, `next-workspace`, `previous-workspace`, `raise` or
`move:x,y,w,h`; it works on the monitor's work area and returns false if the window can't do that ·
`Tap(d x, d y, s button, u count) → b` and `Drag(a(dd) path) → b` press at a place and put the pointer back within the same picture, so nobody sees it move;
false while the user holds a button down. Without them (an older copy still loaded) the real pointer goes there ·
`Scroll(d x, d y, i steps, b across) → b` turns the wheel at a place the same way; without it, wherever the pointer is ·
`Point(d x, d y) → b` has apps take the pointer to be there for up to 5 s, for what shows only under it and for games, while it really stays with the user;
false while they hold a button down. What they do with the mouse happens where they see it, and once it has been still for 80 ms the agent's place is taken up
again. `Press(b down) → b` is the left button there, false if nothing is pointed at; `Rest()` ends it ·
`KeepPicture()`: what is about to be done may change the pointer's picture, and the user goes on seeing the one they had until they move ·
`Expect(d x, d y)` marks the next pointer motion as ours (`Expect(-1,-1)`: the next Esc) · `ExpectSession()`: the screen and pointer
session that starts next is ours, so GNOME's "Stop Screen Sharing" button isn't lit for it (others still light it) · signal `UserInput(s kind)` (`mouse`\|`esc`).

### The glass
Only the compositor has what is behind our windows, so it draws the glass: `shell-extension/glass.js` puts a lens just below the window titled
`Computer Dive bead`, `Computer Dive answer` or `Computer Dive overlay` (of wm_class `computer-dive`) and follows it.
`Glass(s name, d width, s lenses) → b` sets all the lenses of one window (`bead`, `answer`, `overlay`) in place of those it had: `lenses` is JSON
`[[id, x, y, w, h, radius, tone], …]` in the window's own units, `width` its width in them; `tone` is `clear` (the bead: nothing but the bending
and the rim) or `light` / `dark` (under text: frosted and toned). False while there is no such window yet. `[]` takes them away, and so does the caller
leaving the bus. `GlassPose(s pose, d from)` moves the bead's lens as its page moves the bead: `rest`, `hover`, `press`, `drag`, `arrive`, `leave`
(`from`: how far above, or below, it comes from).

A page asks for glass under an element by marking it `data-glass` (`ui/web/lens.js`): it sends the host `{"t":"glass","width","lenses"}`, the panel
also `{"t":"pose","pose"}`, and the host answers `{"t":"host","glass":true}` once the compositor draws it, `false` when the extension goes. Without
glass, pages draw their own backgrounds.

Every place in this protocol, in programs and in pictures is counted as windows are (logical pixels: 1536×864 on a 1920×1080 screen at 125%).
Only `core/src/desk.rs` knows the screen's own pixels, which Mutter wants for the pointer and gives for pictures.

## ctl → core (tests and the `dive` command)
One JSON line each; every answer ends with `{"t":"end"}` except `watch`.
`{"t":"text","text"}` a request, answered with its events · `{"t":"act","actions":[…]}` runs actions with no model ·
`{"t":"go","code"}` runs a program as the model's `go` would · `{"t":"look"}` ·
`{"t":"shot","path"}` · `{"t":"busy"}` · `{"t":"stop"}` ·
`{"t":"reflex","code","area","seconds"}` runs a screen program (`area` and `seconds` optional) ·
`{"t":"pointed"}` what the user's mouse is on and what they have selected, as a request would carry it ·
Anything else is answered with what is wrong.
`{"t":"watch"}` streams everything that happens: `heard` (`text`, `as`: You/Stop/Room/More, `ms`; `sure`: the second look at a whole sentence before a job is given up), `halted`, `ignored`, `instant` (done
without the model), `dropped` (halted before it began), `turn` (`acts`, `reply`, `given_ms` when the model was given the request, `first_act_ms`, `done_ms`, `halted`, `error`),
`listener` (`error`: nobody is listening for "stop").

## How a screen is told
First what it is (window or page, address, tabs, how far it is scrolled, `[still loading]`), then a line for each thing, in the order the app has them:
`# heading`, `- words`, `d12 button "Save" (disabled)`, `d13 textbox "To" = "Ama" (focused)`. What stands side by side or in one row is joined by ` | `, `[Name]` heads
a group whose lines are indented under it, a dialog comes first and the rest after `(behind that:)`, rows with nothing in them take one line together
(`- 5 to 26 (empty)`), and drawings are told with their place (`(canvas [20,215,562,562])`). `core/src/scene.rs` puts it together, both for what
`a11y.rs` reads of the user's browser and apps and for what `agent.js` reads of our own browser. A program (`see`) gets each thing on a line of its own.
After the first look only what changed is told: `+` lines, and `gone d12 button`.

## Engines (`core/src/engine/`)
An engine gets user messages (also while a turn runs), an interrupt and a clear, and reports in Claude Code's stream-json:
`system/init`, `stream_event` (`message_start` with `usage`, `content_block_start`/`delta`/`stop`) and `result`. Claude
passes through; Codex (`app-server`), Antigravity (`agy acp`) and OpenAI-compatible servers are translated. Claude and
Antigravity reach the tool through `dive mcp`; Codex and servers have it run inside the core. `Cmd::Seen` is a message with a picture of the
screen; only Claude gets one with each request: a WebP at half the screen's width beside the text, or a whole one where much of the window is drawn (a map, a
canvas, a film), a field with the keyboard says nothing of what is in it, or getting ready took long. Once nobody is waiting and a conversation has more than
30,000 tokens, `Cmd::Clear` empties it (its whole length, pictures included, is uploaded with every request), and the next request says what went before. The functions of `go` are explained in the system prompt, because Claude Code cuts a tool's own
description off after 4096 characters. When a program has ended the turn itself
(`Spec::over`), the engine stops there: Claude Code through a `PostToolUse` hook it asks the core about, servers by leaving their loop.

## mcp → core (`dive mcp`, started by Claude Code or Antigravity)
There is one tool, `go` (`{"code"}`, a live program; its functions are described in `core/src/prompt.rs` and defined in `core/src/live.js`).
`{"t":"call","id","name","args","use"}`: the model called it; `use` is the CLI's id for it, which ties it to the actions that
already started while it was being written. Answered with `{"id","content":[…],"error":bool}`.
