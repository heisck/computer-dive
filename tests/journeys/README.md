# Jobs that cross several pages

Each folder is one job for `tests/journeys.py`: `job.json` says what is asked and what has to be there afterwards, `index.html` (and whatever else) is the page or app.
Names, wordings and layouts here never go into the code or the prompt. Jobs with `"set": "held"` are kept aside: nobody tunes on them, or reads what went wrong in them, before the end.

`job.json`
- `ask`: what the user says, or a list of things said one after the other, each after the one before is done (then pages come back that were seen).
- `want`: `{key: value}` of the state afterwards. Compared as text without regard to case; `"re:…"` is a regular expression. Include what must *not* have happened (`"sent": "no"`).
- `fine`: regular expressions (case ignored, matched anywhere) for the names of controls that somebody doing this well might click. Any other click counts as a wrong one, and so does one on nothing.
- `open`: `chrome` (default), `firefox`, `phone` (412 wide, no address bar) or a command as a list, with `{here}`, `{docs}`, `{home}`, `{run}` filled in. A native app gets `JOURNEY` (address) and `JOB` in its environment and posts
  JSON to `$JOURNEY/$JOB/state` (merged into the state) and `$JOURNEY/$JOB/act` (`{"name": …}`, each thing pressed).
- `tabs`: further pages of the folder to open. `files`: `{name: text}` put into the documents folder; `read`: files there whose text counts as state under their name. `title`: part of the window's title.
- `set`: `tune` or `held`. `settle`: seconds before asking. `secs`: the limit.

A page has `<script src="/journey.js"></script>` first. It reports clicks by itself. `keep({key: value})` stores state for the whole job, across pages, and returns all of it (`keep()` only reads).
`await late(ms)` for what answers late. A canvas sets `drawnOnly = true` and calls `pressed(name)`, or `pressed(null)` where nothing was hit.
