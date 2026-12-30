# Rules for working on Computer Dive

## Fix the cause, never the example
A problem somebody reports is one example of something that is wrong everywhere. Never build for the example.

1. **Find out why the AI did it that way.** Read the session log: what did it know at that moment, what was it told, and what did it have to guess?
2. **Correct that cause where it lies**, so that every app, page, desktop and task gains from it. Usually the AI lacked knowledge (what is installed, what is open, what this
   desktop or app can do by itself) or was told something that wasn't true.
3. **What the desktop, the app or the page can already do is used, not rebuilt.** No new command, tool or special case for the task that was reported.
4. **Test the cause, on several different things.** A test made of the reported example alone proves nothing. Check that the others have not become worse.

Example: "split screen is done by hand". Wrong: a split-screen command with a test of its own. Right: the AI was never told which desktop it is on, what is added to it, which
shortcuts it has, or which windows are open. Tell it that, and tell it to use the desktop's own way first.

## Also
- No name of an app, page, person or test from the logs in the code, the prompt or a saved note.
- Tests that use a desktop only run through `scripts/headless.sh`.
- `docs/WORK.md` has the list of work and the rest of the rules, `docs/MEASUREMENTS.md` what was measured.
