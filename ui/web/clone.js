// The panel in which the user records their own voice (voice/dive_speak.py does the recording and knows the states; this only shows them).
// It stands under the bead, in the one page nothing model-made is drawn in; programs may press its buttons by name.
(() => {
  /** Every id used here is in this page's HTML. @returns {any} */
  const $ = (id) => document.getElementById(id);
  const card = $('clone'), rec = $('clone-rec'), bar = $('clone-level'), after = $('clone-after'), listen = $('clone-listen'), use = $('clone-use'), note = $('clone-note'), del = $('clone-delete');
  const Dive = window.dive;
  const ask = (what) => Dive.core({ t: 'clone', do: what });
  const LINE = 'Only for your own voice. It never leaves this computer.';
  let state = '';

  Dive.on('clone', (m) => {
    const was = state;
    state = String(m.state ?? '');
    card.dataset.state = state;
    if (!!was !== !!state) Dive.host({ t: 'tall', on: !!state }); // the window makes room for it first
    card.hidden = !state;
    if (!state) return;
    $('clone-title').textContent = state === 'making' || state === 'done' ? 'Your own voice' : 'Read this aloud, as you usually talk';
    $('clone-text').textContent = String(m.text ?? '');
    const busy = state === 'recording' || state === 'making';
    const have = state === 'recorded' || state === 'playing';
    rec.hidden = state === 'making' || state === 'done';
    $('clone-word').textContent = state === 'recording' ? 'Done reading' : have ? 'Again' : 'Record';
    after.hidden = !have;
    listen.textContent = state === 'playing' ? 'Stop' : 'Listen';
    use.disabled = !have;
    note.textContent = m.why || (state === 'making' ? 'Learning your voice…' : state === 'done' ? 'This is your voice now. Say “talk to me” to hear it.' : LINE);
    note.classList.toggle('wrong', !!m.why);
    del.hidden = !m.have || busy;
    level(0);
  });
  const level = (v) => { bar.style.transform = `scaleX(${v})`; };
  Dive.on('clone_level', (m) => { if (state === 'recording') level(Math.min(1, Math.max(0, +m.v || 0))); });

  rec.onclick = () => ask(state === 'recording' ? 'stop' : 'record');
  listen.onclick = () => ask(state === 'playing' ? 'stop' : 'play');
  use.onclick = () => ask('use');
  del.onclick = () => ask('delete');
  $('clone-close').onclick = () => ask('close');
})();
