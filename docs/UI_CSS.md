# UI in HTML and CSS

A `UILayer` node shows an HTML file. There is no browser and no JavaScript: markup shows the layer's
`data`, scripts react to its signals. Unknown tags, attributes, properties and values are logged with
`file:line` and a suggestion. The page is as large as the design size in `mote.toml` (`[window]`).

```
[UILayer] Hud
  document = "ui/hud.html"
  stylesheets = ["ui/theme.css"]      # optional; applied after the document's own styles
  data = {"hp": 80, "items": [{"name": "Rope", "count": 2}]}
  layer = 10                          # higher is in front and gets input first
  focus = "resume"                    # id that gets focus when shown; needed for gamepad and keys
  on clicked -> .OnClicked            # (id)
  on changed -> .OnChanged            # (id, value), by the player only
  on dropped -> .OnDropped            # (id, target, event)
```

Methods (targets are CSS selectors): `set_data(key, value)` with dots for nested values,
`set_text`, `set_class(target, name, on)`, `set_style(target, property, value)` (empty value undoes),
`set_attribute` (`disabled`, `hidden`, `checked`, `readonly`, `open`: `"false"` removes), `get_value`, `set_value`,
`grab_focus` (empty target drops focus), `click`, `show`, `hide`. Prefer `set_data`; the rest are overrides
kept by element id, and win over the markup. Signals also include `submitted(id, value)` and `focus_changed(id)`.
For positions there are `get_rect(target)` (`[x, y, width, height]` on the screen), `element_at(point)` (an id), `get_scroll`, `set_scroll`,
`scroll_into_view`, and `get_offset`, `set_offset(target, offset)`, which move an element without a new layout. All positions are in design pixels.

## Markup

- Containers: `div span p h1`-`h6 header footer main section nav aside article ul ol li pre br hr`;
  text: `b strong i em u s small code sub sup mark`; `img src alt width height` (png, jpg, webp, svg).
- `<details open><summary>Title</summary>...</details>` folds. `<dialog id="d" open>` is centered over a `::backdrop`, takes the focus and
  all input, and closes on `ui_cancel`; `set_attribute("d", "open", "true")` opens it. Both report `changed(id, open)`.
- Drawings: `<svg viewBox="0 0 100 100">` with `g path circle ellipse line rect polygon polyline`, their `transform`, and `fill stroke stroke-width
  stroke-linecap stroke-dasharray stroke-dashoffset fill-rule opacity` as attributes or CSS. Attributes take data: `<line x1="{{a.x}}" .../>`.
  A shape can have `id`, `class`, `tabindex`, `:hover` and transitions, and takes the pointer only where it is drawn. Colors are plain,
  corners of lines are round, and there is no text inside: put a `div` over it. Files with gradients work as `<img>`.
- Controls: `button`, `input type="text"` (`value placeholder maxlength readonly`; with `white-space: pre-wrap` it grows over several lines), `input type="range"`
  (`min max step value`; without `step` it is continuous), `input type="checkbox"` (`checked`),
  `select value` with `option value`, `progress value max`, `label for`.
- Every element: `id class style disabled hidden tabindex title data-if data-for data-drag data-drop data-handle`. `title` shows a tooltip
  (`::tooltip`) after half a second under the mouse or with focus. `tabindex="0"` makes any
  element focusable and clickable. Give every control an `id`: signals name it.
- `<style>`, `<link rel="stylesheet" href="ui/a.css">`; `html head body title meta` are accepted.
- `<component src="ui/slot.html" item="{{it}}" big="{{true}}">inner</component>`: another file. Inside it, attributes
  are variables (`-` becomes `_`) and `<slot></slot>` is the inner markup. `<include src="...">` is the same.
- Files are looked up from the project root, then beside the file that names them.

**Data.** `{{expr}}` works in text and attributes. `data-if="expr"` keeps an element only when true (not 0, empty or
missing). `data-for="item in items"` or `"item, i in items"` repeats it for a list, a count or a map (`item.key`,
`item.value`). Expressions: paths `player.hp`, `items[i].name`, literals `1 'text' true null`,
`+ - * / % == != < <= > >= && || ! ?:`, and `round floor ceil abs min max fixed(x, digits) pad(x, width) len upper lower
time(seconds)`. A boolean attribute such as `disabled="{{gold < 5}}"` is left out when false.
A control's `value="{{volume}}"` sets it whenever the data changes; in between, the player's input counts.

## CSS

- Selectors: type, `.class`, `#id`, `*`, `[attr]` with `= ^= $= *= ~=`, descendant, `>`, `+`, `~`, lists;
  `:hover :active :focus :focus-within :disabled :enabled :checked :first-child :last-child :only-child
  :nth-child() :nth-last-child() :first-of-type :last-of-type :nth-of-type() :nth-last-of-type() :not() :is() :where() :has() :empty :root`,
  and for drags `:dragging :drop-ready :drop-over`; rules inside rules, with or without `&`; `::before ::after`, and parts of controls:
  `::value` (filled part of range and progress, label of select), `::thumb`, `::mark`, `::placeholder`,
  `::selection`, `::options` and `::arrow`; `::backdrop` and `::tooltip`.
- Cascade: specificity, order, `!important`, inheritance, `inherit initial unset`, `--x` with `var(--x, fallback)`.
- `@media (min-width: 900px) and (orientation: landscape)` (also `max-`, `height`, `(width < 600px)`, lists with commas), `@media (prefers-reduced-motion:
  reduce)` (the layer's `reduced_motion`), `@container name (max-width: 300px)` for what is inside `container-type: inline-size`, `@keyframes`,
  `@import "a.css"`, `@font-face { font-family: Title; src: url("fonts/title.ttf") }` (ttf, otf). `font-family`
  also takes a font file directly. Built in: Inter (default, `sans-serif`) and JetBrains Mono (`monospace`).
- Units `px % em rem vw vh`, `fr` in grids, `s ms`, `deg turn rad`; `calc() min() max() clamp()`, also with `%`; `calc()` also for angles, times and numbers, with `sin()` and `cos()`; `color-mix(in srgb, red 30%, blue)`; all CSS color names, `#rgb #rrggbb
  #rrggbbaa rgb() rgba() hsl() transparent currentcolor`.
- Layout: `display: block inline inline-block flex inline-flex grid inline-grid none`, `position: static relative absolute
  fixed sticky` with `top right bottom left inset`, `z-index`, `width height min-* max-* aspect-ratio box-sizing` (**`border-box` is the
  default**), `margin padding`, `flex flex-direction flex-wrap flex-flow flex-grow flex-shrink flex-basis order`,
  `align-* justify-* place-*`, `gap row-gap column-gap`, `grid-template-columns/rows/areas grid-auto-columns/rows/flow
  grid-column grid-row grid-area` (`repeat() minmax() auto-fill auto-fit span`; no named lines, no `grid` shorthand),
  `overflow(-x, -y): visible hidden scroll auto`, `scrollbar-width`, `scrollbar-color`.
- Boxes: `background(-color, -image, -size, -position, -repeat)` with `url()`, `linear-gradient() radial-gradient(circle 40px at 20% 50%, ...)
  conic-gradient(from 90deg, ...)` and their `repeating-` forms (up to 32 stops); `border(-side)(-width, -style, -color)` (solid, dashed, dotted), `border-radius`,
  `border-image: url("art/frame.png") 12 fill` (9-slice), `box-shadow` (also `inset`), `outline outline-offset`, `opacity`,
  `transform: translate() scale() rotate() skew() matrix() perspective() rotateX() rotateY() translateZ()`, `transform-origin`, `perspective` and
  `perspective-origin` for the children, `clip-path: circle() ellipse() inset() polygon() path()`, `filter: blur() drop-shadow() brightness()
  contrast() saturate() grayscale() sepia() invert() hue-rotate() opacity()`, `mix-blend-mode: multiply screen plus-lighter lighten`, `isolation`, `backdrop-filter: blur()`,
  `object-fit`, `image-rendering: pixelated`, `visibility`, `cursor`.
- Text: `color font font-family font-size font-weight font-style font-variant-numeric: tabular-nums line-height letter-spacing
  text-align text-transform text-decoration white-space text-overflow: ellipsis line-clamp vertical-align: sub super text-shadow -webkit-text-stroke content`.
- Motion: `transition`, `animation` and their longhands, with `ease linear ease-in ease-out ease-in-out cubic-bezier() steps()`. They
  run on game ticks, also while the game is paused, and are part of snapshots.

Different from browsers: text is white and unselectable; positioned elements always form their own stacking group;
`opacity` fades each element of a group by itself, unless `isolation: isolate` or a `filter` makes it one picture; `top`/`left` without a positioned ancestor count from the page; an element that is turned in
space is flat for its own children, and its back is drawn too; no floats, tables, inline padding across line breaks or `::before` on controls without children.

## Input

The mouse reaches only what is visible: controls, labels, images, scrolling boxes and anything with a background or border. Empty
containers and bare text let it through to the game; `pointer-events: auto` or `none` decides otherwise. Clips, `border-radius`, `clip-path` and transforms count: a round
button is pressed only inside its circle. A layer ignores input while its `process_mode` stops it: give pause menus `process_mode = "always"`.

**What the game still sees.** A press that lands on the UI belongs to the UI until it is released, wherever that happens: `_Input` and actions see
neither the press, nor the moves in between, nor the release. The same holds for a finger, and for the wheel over the UI. A press beside the UI is the game's in
the same way. Mouse moves without a press reach both. There is no `_UnhandledInput`, because `_Input` is already what the UI left over.

**Keys and gamepad** steer the topmost layer that has a focused element. `ui_up/down/left/right` go to the nearest control in that direction, also in
another layer when this one has nothing there (they move a range), `ui_accept` clicks, `ui_cancel` closes a drop-down or dialog, gives up a drag, and is otherwise left to the
game, `ui_focus_next` (Tab) goes through all. A layer that covers everything keeps the focus to itself. Where the nearest is not the right one, for example on a wheel or in a tree, name it:
`nav-up: #play`, `nav-left: none` (also `nav-right`, `nav-down`). While a layer has focus, keys bound to these actions do not reach the game. The wheel, touch and
right stick scroll.

## Free placement and dragging

Nothing has to be in a grid; `samples/herbarium` is a whole screen without one. `position: absolute` with `left`, `top` or a `transform` from data puts an element anywhere, and `<svg>` draws what connects them:

```html
<svg viewBox="0 0 800 600"><path data-for="l in links" d="M{{l.x1}} {{l.y1}} C{{l.x1}} {{l.y2}} {{l.x2}} {{l.y1}} {{l.x2}} {{l.y2}}"/></svg>
<button data-for="n in nodes" id="{{n.id}}" style="left: {{n.x}}px; top: {{n.y}}px">{{n.name}}</button>
<button data-for="t, i in tools" id="{{t}}" style="--i: {{i}}; left: calc(400px + cos(var(--i) * 60deg) * 120px); top: calc(300px + sin(var(--i) * 60deg) * 120px)">{{t}}</button>
```

Dragging is declared in the markup and needs an `id`:

- `data-drag`: follows the pointer in front of everything, and returns when let go. The game moves it by changing the data on `dropped`.
- `data-drag="move"`: stays where it is let go, inside its frame. Something larger than its frame, such as a map, always covers it. For windows,
  put `data-handle` on the title bar: then only that takes hold.
- `data-drag="none"`: stays in place and only reports. `draggable="true"` is the same as `data-drag`.
- `data-drop`, or `data-drop=".card.red"` with a selector for what it takes: a target in the same document.
- `:dragging` styles what is dragged, `:drop-ready` the targets that take it, `:drop-over` the one under the pointer.

A press that moves less than 4 pixels (8 with a finger) is still a click, and buttons inside keep their presses. Drags are part of snapshots.

| Signal | Sent |
|---|---|
| `pressed(id, event)`, `released(id, event)` | Any mouse button or finger. `released` names the element that was pressed. |
| `wheel(id, event)` | Nothing there scrolls. `event.delta` is in pixels. |
| `drag_started(id, event)` | Once, when the pointer has moved far enough. |
| `dragged(id, event)` | On every move. |
| `dropped(id, target, event)` | At the end. `target` is empty beside all targets. `event.cancelled` is true after `ui_cancel`, or when the element went away. |

`event` has `position` on the screen, `local` in the element (also when it is turned or scaled), `size` of the element, `pointer` (`mouse` or a finger's number)
and `button`. While dragging it also has `start`, `offset` (from the start), `delta` (since the last move) and `target`. `pressed`, `released`, `wheel` and
`dragged` are only made when connected.

## Speed

Only what a change touches is done again. Changing `transform`, `opacity`, colors or an offset does no layout; a changed text measures that text and what
contains it. Changing `data` compares the whole markup, so keep fast-moving numbers in a small layer, or use `set_text` and `set_offset` for them.

## Example

Tested by `mote-ui/tests/ui.rs`. A HUD, and a pause menu with settings and an inventory.

`ui/theme.css`
```css
:root {
  --accent: #ffb648;
  --panel: #14161df2;
  --line: #ffffff24;
  font-size: 18px;
}
.panel { background: var(--panel); border: 1px solid var(--line); border-radius: 14px; box-shadow: 0 12px 40px #00000080; }
.dim { color: #aab0c0; font-size: 0.8rem; }
```

`ui/hud.html`
```html
<link rel="stylesheet" href="ui/theme.css">
<style>
  .stats { position: absolute; left: 24px; top: 24px; width: 280px; display: grid; gap: 8px; padding: 14px 16px; }
  .row { display: flex; justify-content: space-between; align-items: baseline; }
  .bar { width: 100%; height: 12px; border-radius: 6px; background: #ffffff1f; }
  .bar::value { background: linear-gradient(90deg, #e5484d, #ff8a5c); border-radius: 6px; transition: width 0.25s ease-out; }
  .bar.low::value { animation: pulse 0.6s infinite alternate; }
  @keyframes pulse { to { opacity: 0.4; } }
  .score { position: absolute; right: 24px; top: 24px; font-size: 40px; font-weight: 700; font-variant-numeric: tabular-nums;
           -webkit-text-stroke: 3px #00000099; text-shadow: 0 3px 6px #000000b0; }
  .hint { position: absolute; left: 50%; bottom: 40px; transform: translate(-50%, 0); padding: 8px 16px; }
  .key { display: inline-block; border: 1px solid var(--accent); color: var(--accent); border-radius: 5px; padding: 0 8px; font-weight: 600; }
</style>
<div class="stats panel">
  <div class="row"><b>{{name}}</b><span class="dim">Level {{level}}</span></div>
  <progress id="hp" class="bar {{hp < 30 ? 'low' : ''}}" value="{{hp}}" max="{{max_hp}}"></progress>
  <div class="row dim"><span>Health</span><span>{{hp}} / {{max_hp}}</span></div>
</div>
<div id="score" class="score">{{pad(score, 6)}}</div>
<div class="hint panel" data-if="hint">Press <span class="key">E</span> to {{hint}}</div>
```

`ui/menu.html`
```html
<link rel="stylesheet" href="ui/theme.css">
<style>
  .shade { width: 100vw; height: 100vh; display: grid; place-items: center; background: #05060a99; backdrop-filter: blur(6px); }
  .menu { display: grid; grid-template-columns: 260px 420px; gap: 28px; padding: 32px; animation: enter 0.25s ease-out; }
  @keyframes enter { from { opacity: 0; transform: translate(0, 24px); } }
  h1 { grid-column: 1 / -1; letter-spacing: 1px; }
  .list { display: flex; flex-direction: column; gap: 10px; }
  .list button { text-align: left; padding: 12px 18px; background: #ffffff12; border: 1px solid transparent; border-radius: 9px; transition: background 0.15s, transform 0.15s; }
  .list button:hover, .list button:focus { background: var(--accent); color: #1a1206; transform: translate(6px, 0); outline: none; }
  .setting { display: grid; grid-template-columns: 110px 1fr 48px; align-items: center; gap: 12px; margin-bottom: 12px; }
  .setting input[type=range] { width: 100%; }
  .bag { display: grid; grid-template-columns: repeat(5, 1fr); gap: 8px; max-height: 240px; overflow-y: auto; padding: 4px 14px 4px 4px; }
  .slot { aspect-ratio: 1; position: relative; padding: 6px; font-size: 13px; background: #ffffff0d; border: 1px solid var(--line); border-radius: 8px; }
  .slot:focus, .slot:hover { border-color: var(--accent); outline: none; }
  .slot .count { position: absolute; right: 6px; bottom: 4px; font-weight: 700; color: var(--accent); }
</style>
<div class="shade">
  <div class="menu panel">
    <h1>Paused</h1>
    <div class="list">
      <button id="resume">Resume</button>
      <button id="restart">Restart level</button>
      <button id="save" disabled="{{!can_save}}">Save</button>
      <button id="quit">Quit</button>
    </div>
    <div>
      <div class="setting"><label for="volume">Volume</label><input id="volume" type="range" min="0" max="100" step="5" value="{{volume}}"><span class="dim">{{volume}}%</span></div>
      <div class="setting"><label for="shake">Screen shake</label><input id="shake" type="checkbox" checked="{{shake}}"><span></span></div>
      <div class="setting"><label for="quality">Quality</label><select id="quality" value="{{quality}}"><option value="low">Low</option><option value="high">High</option></select><span></span></div>
      <div id="bag" class="bag">
        <button class="slot" data-for="item, i in items" id="slot-{{i}}">{{item.name}}<span class="count" data-if="item.count > 1">{{item.count}}</span></button>
      </div>
    </div>
  </div>
</div>
```

```csharp
void OnClicked(string id) {
    if (id == "resume") { Menu.Call("hide"); Tree.Paused = false; }
}
void OnChanged(string id, object value) {
    if (id == "volume") Menu.Call("set_data", "volume", value);   // keeps the "%" label in step
}
```

## For agents

`mote-ui` answers questions about the running UI: the tree with rects, text and state; `find` by selector; `element_at(x, y)`; `computed_style`
with the `file:line` that won for each property; and `check`, which lists unused rules, unstyled classes, text that does not fit,
elements off screen or covered, controls without an id, and low contrast. Changed files are reloaded with data, focus and scrolling kept.
