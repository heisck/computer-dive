# Widgets
`html` is the body of a small card, 380 px wide unless you say otherwise, as tall as what is in it; `title` and a close button are already on it. It runs offline: no fetch, external images, fonts, scripts or links. People can click, drag and use sliders in it but not type. Plain semantic HTML is already styled, for light and dark, on glass; write things one after another and they are laid out for you (buttons side by side share a row, stats make a grid), so don't position anything. Add CSS only for what is missing, with these variables and no fixed colours, gradients, shadows, emoji or decorative boxes: `--ink --ink-2 --line --tint --accent --green --amber --red`, data series `--c1`…`--c5` in order.
Answer first: one number or sentence large, then what supports it, no intro. Label values rather than rely on colour. At most one `button.primary`.

- `.big` (headline number) `.muted` `.small` `.num` (right-aligned) `.tag` (`.good .warn .bad`); `.row` (`.between`, child `.grow`) `.col` `.grid` `.card` `.tint`; `button` (`.primary .quiet .danger`), `<div class="seg"><button class="on">A</button>…</div>`, `input type=range|checkbox|radio`, `select`
- `<div class="grid"><div class="stat tint"><span class="value">42%</span><span class="label">CPU</span></div>…</div>`
- `<div class="meter"><i style="width:60%"></i></div>`
- `<div class="bars"><div style="--v:72"><span>Rent</span><i></i><b>$720</b></div>…</div>` (`--v`: % of the longest)
- `<div class="cols"><div style="--v:40" data-label="Mon"></div>…</div>` (one in its own colour: `--c:var(--c2)`)
- `<svg class="chart" viewBox="0 0 320 120">` with `path.grid path.area path.line circle.dot text`; `<div class="legend"><span><i style="--c:var(--c2)"></i>Last year</span></div>`
- `<div class="flow"><div class="node">Mic<small>audio</small></div><div class="node on">Core</div></div>` (arrows by themselves; `.flow.down` stacks); `<ol class="steps"><li>…</li></ol>`

`dive.send(obj)` in the widget reaches you as a message; `dive.close()` closes it.
