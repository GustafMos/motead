# Tools for agents

Generated from the command table in `crates/mote-agent`; do not edit by hand.
`MOTE_UPDATE_DOCS=1 cargo test -p mote-agent --test docs` renews it.

One set of commands reaches a game in three ways:

- **MCP**: `mote mcp <project>`, as `.mcp.json` of every new project starts it. Commands are grouped
  into the tools below; `op` chooses one. While a window from `mote play` is open the tools act on
  that game, otherwise on one that runs without a window. When a window opens or closes they move
  over, and the next answer says so.
- **Shell**: `mote do <command> name=value ...`. The first call starts the game in the background and
  later calls continue it, because a process keeps the exact state, the recording and the compiled
  scripts; replaying a file of earlier calls would be slower with each one. It ends by itself after
  30 minutes, or with `mote stop`. With an open window the calls go there.
- **HTTP**: a running game listens on 127.0.0.1. `.mote/live.json` has its address and token.
  `POST /mcp` speaks MCP, `POST /call` takes `{"cmd": "eval", "params": {"exprs": "tick"}}`. Requests
  without the token, with a foreign `Host` or with an `Origin` are refused.

A headless game stands still between commands; only `step` and `trace` move it. In a window that is
running they wait while it plays on, unless `hold` stopped it. An answer begins with what changed
files did to the running game.

## status

Where the game is now: scene, tick, players' input, script build, new errors, file changes applied since the last call. Start here. 

```json
{}
```

## tree

The running node tree as an indented outline with non-default properties. One line per node: name, type, script, groups, instanced scene, properties that are not default.

One line per node: name, type, script, groups, instanced scene, properties that are not default.

| parameter | type | |
|---|---|---|
| `node` | string | Start here instead of at the root. |
| `depth` | int | Levels below the start. |
| `filter` | string | Only nodes whose name, type, script or group contains this, with their parents. A type includes its descendants. |
| `all` | bool | Do not fold long rows of similar nodes. |
| `max` | int | Most lines; default 100. |

```json
{"node": "Player", "depth": 2}
```

## inspect

Everything about one node: properties with the scene file line that sets each, script fields (private too), connections, screen position. 

| parameter | type | |
|---|---|---|
| `node` | string, required | Node: `Player/Sprite`, a unique name, or `/root/...`. |
| `all` | bool | Also properties that have their default value. |
| `docs` | bool | Explain each property. |

```json
{"node": "Player"}
```

## query

Ask about the running game: what it is now in words (`state`), what can be done with a node (`can`), evaluate an expression, or find nodes.

### state

`op`: `state`. What the game is now, in words: every scripted node and body with where it is and its script's fields (those that hold something first), groups, user data and the text on screen. A script with a method `string GetStateForAgents()` says there in its own words what matters, instead of its fields. Ask this before taking a picture; pictures are for how it looks.

| parameter | type | |
|---|---|---|
| `node` | string | Only this node and what is below it. |
| `all` | bool | Also private script fields, which start with `_`. |
| `json` | bool | Everything as JSON, nothing counted or cut. |
| `max` | int | Most lines of nodes; default 60. |

```json
{}
```

### can

`op`: `can`. What can be done with a node now: the methods to call (its script's first), the values to tune, the signals to emit and who hears them, and the player's input actions.

| parameter | type | |
|---|---|---|
| `node` | string, required | Node: `Player`, a path, or `/root/...`. |
| `filter` | string | Only methods whose name or description has this. |
| `max` | int | Most script methods; default 40. |

```json
{"node": "Player"}
```

### eval

`op`: `eval`. Values of expressions. `api topic=expressions` explains the language.

| parameter | type | |
|---|---|---|
| `exprs` | strings, required | One expression or a list of them. |
| `json` | bool | Whole values as JSON, however long. |

```json
{"exprs": ["Player.velocity", "count(\"enemies\", health < 3)", "distance(Player, Boss)"]}
```

### find

`op`: `find`. Nodes that match all the given conditions.

| parameter | type | |
|---|---|---|
| `name` | string | Part of the name, or a pattern with `*`. |
| `type` | string | Node type, with its descendants. |
| `group` | string | Group. |
| `script` | string | Script class. |
| `where` | string | Expression over each node's own properties: `health < 3 && distance(self, Player) < 200`. |
| `near` | string | Sort by distance from this node or position: `Player` or `[100, 200]`. |
| `under` | string | Only below this node. |
| `show` | strings | Properties or expressions to show for each. |
| `max` | int | Most lines; default 40. |

```json
{"group": "enemies", "near": "Player", "show": ["health", "position"]}
```

## step

Advance the game while playing input, then report what changed and what happened. The main way to play and test. Advance the game, optionally playing input, and report what changed, events, sounds and new log entries. In lists and maps `[*]` is any place, `[+]` a new item, `[-]` one that is gone, `(x5)` five such changes. Stepping after a rewind replaces the old future.

Advance the game, optionally playing input, and report what changed, events, sounds and new log entries. In lists and maps `[*]` is any place, `[+]` a new item, `[-]` one that is gone, `(x5)` five such changes. Stepping after a rewind replaces the old future.

| parameter | type | |
|---|---|---|
| `input` | string | What to press, in the play language: `right 60; right+jump 4; wait 20; click #play`. `api topic=input` explains all of it. |
| `ticks` | string | How long: ticks (`60`) or seconds (`1.5s`). Default: as long as the input, or 1 tick. |
| `until` | string | Stop as soon as this expression is true, after at most `max` ticks. |
| `max` | string | Longest time to wait for `until`; default 600 ticks. |
| `show` | strings | Expressions to report at the end. |
| `node` | string | Report changes of this node and its children only, but all of them. |
| `shot` | bool | Add a screenshot of the end. |

```json
{"input": "right 60; right+jump 4; right 30", "until": "Player.is_on_floor() && Player.position.x > 300"}
```

## trace

Watch expressions over time as a table: jump arcs, speeds, timing. Works on the future (plays input) or on recorded past ticks. Values over time as a table with minimum, maximum and first change.

Values over time as a table with minimum, maximum and first change.

| parameter | type | |
|---|---|---|
| `exprs` | strings, required | Expressions, one column each. |
| `input` | string | Input to play meanwhile, as in `step`. |
| `ticks` | string | How long; default as long as the input, or 60. |
| `until` | string | Stop when this is true. |
| `every` | int | Show every n-th tick; default about 30 rows. Extremes always count all ticks. |
| `from` | int | Look at recorded ticks from this one instead of playing; negative counts back from now. The game stays where it is. |

```json
{"exprs": ["Player.position.y", "Player.velocity.y", "Player.is_on_floor()"], "input": "jump 10; wait 40"}
```

## edit

Change the running game at once; with `save` also in the scene file.

### set

`op`: `set`. Set properties of live nodes. Recorded: rewinding before the change undoes it.

| parameter | type | |
|---|---|---|
| `changes` | map, required | Values by `Node.property`, also script fields, private ones too, and components such as `Player.position.x`. A text that starts with `=` is an expression: "=Player.speed * 1.2". |
| `save` | bool | Also write it into the scene file; the reply says file:line. |

```json
{"changes": {"Player.speed": 320, "Player/Body.modulate": "#ff8800"}, "save": true}
```

### call

`op`: `call`. Call a method of a node.

| parameter | type | |
|---|---|---|
| `node` | string, required | Node. |
| `method` | string, required | Engine or public script method. |
| `args` | args | The arguments as a list; a single one may stand alone, unless it is a list itself: [[1, 2]]. A node is {"node": "Player"}; "=Player.position" is evaluated. |

```json
{"node": "Player", "method": "take_damage", "args": [5]}
```

### global

`op`: `global`. Call an engine function that needs no node.

| parameter | type | |
|---|---|---|
| `func` | string, required | Such as `tree.change_scene`; `api` lists them. |
| `args` | args | The arguments as a list; a single one may stand alone, unless it is a list itself: [[1, 2]]. A node is {"node": "Player"}; "=Player.position" is evaluated. |

```json
{"func": "tree.set_time_scale", "args": [0.5]}
```

### emit

`op`: `emit`. Emit a signal of a node, to test what listens.

| parameter | type | |
|---|---|---|
| `node` | string, required | Node. |
| `signal` | string, required | Signal. |
| `args` | args | The arguments as a list; a single one may stand alone, unless it is a list itself: [[1, 2]]. A node is {"node": "Player"}; "=Player.position" is evaluated. |

```json
{"node": "Player", "signal": "died"}
```

### spawn

`op`: `spawn`. Add a node or a scene.

| parameter | type | |
|---|---|---|
| `what` | string, required | Node type or `.scene` file. |
| `parent` | string | Parent node; default the scene root. |
| `name` | string | Name; made unique when taken. |
| `props` | map | Properties, as in a scene file. |
| `save` | bool | Also write it into the scene file; the reply says file:line. |

```json
{"what": "coin.scene", "parent": "Coins", "props": {"position": [400, 200]}, "save": true}
```

### free

`op`: `free`. Remove a node.

| parameter | type | |
|---|---|---|
| `node` | string, required | Node; its children go too. |
| `save` | bool | Also write it into the scene file; the reply says file:line. |

```json
{"node": "Coins/Coin3"}
```

### reparent

`op`: `reparent`. Move a node under another parent without moving it on the screen.

| parameter | type | |
|---|---|---|
| `node` | string, required | Node to move. |
| `parent` | string, required | New parent. |
| `save` | bool | Also write it into the scene file; the reply says file:line. |

```json
{"node": "Sword", "parent": "Player/Hand"}
```

### save_node

`op`: `save_node`. Compare live values with the scene file and write the ones you want to keep, after tuning by hand.

| parameter | type | |
|---|---|---|
| `node` | string, required | Node. |
| `props` | strings | Properties to save, or "*" for all that differ. Without it, only list them. |
| `children` | bool | Include its children. |

```json
{"node": "Player", "props": ["jump_speed"]}
```

## time

Move through the recording: rewind, marks, compare moments, try variants of one moment, replays, restart, pause or run a live window.

### rewind

`op`: `rewind`. Go to a recorded moment, exactly as it was, but with the project's present files. Then `step` tries again.

| parameter | type | |
|---|---|---|
| `to` | string, required | Tick, `-60` or `-1.5s` back from now, a mark, `start` or `end`. |

```json
{"to": "-2s"}
```

### mark

`op`: `mark`. Name the present moment for op=rewind, diff and branch.

| parameter | type | |
|---|---|---|
| `name` | string, required | Name for this moment. |

```json
{"name": "before_jump"}
```

### marks

`op`: `marks`. List marks and the recorded range.

```json
{}
```

### diff

`op`: `diff`. What differs between two moments.

| parameter | type | |
|---|---|---|
| `from` | string, required | Tick or mark, as in op=rewind. |
| `to` | string | The same; default now. |
| `node` | string | This node and its children only. |

```json
{"from": "before_jump"}
```

### branch

`op`: `branch`. Try the same moment several ways and compare, for tuning numbers or finding inputs that work. The game returns to the present.

| parameter | type | |
|---|---|---|
| `variants` | map, required | By name: an input text, or {"changes": {"Player.jump_speed": 450}, "input": "..."}. |
| `exprs` | strings | What to compare; value at the end, minimum and maximum. |
| `input` | string | Input for variants without their own. |
| `ticks` | string | How long each runs; default as long as the input, or 60. |
| `until` | string | End a variant when this is true. |
| `from` | string | Moment to start from; default now. |
| `keep` | string | Go on with this variant afterwards. |

```json
{"variants": {"400": {"changes": {"Player.jump_speed": 400}}, "500": {"changes": {"Player.jump_speed": 500}}}, "input": "jump 20; wait 40", "exprs": ["Player.position.y"]}
```

### saves

`op`: `saves`. Saved games of the project, which hold the whole running game, and the user data beside them. Loading one made before scenes or scripts changed shows what an update does to players' saves.

| parameter | type | |
|---|---|---|
| `action` | string, required | list, write, load or delete. |
| `slot` | string | Name; default `quick`. The engine's own autosave is `auto`. |

```json
{"action": "write", "slot": "before_boss"}
```

### replay

`op`: `replay`. Keep the session as a file, play one, or check that the game still behaves exactly as recorded.

| parameter | type | |
|---|---|---|
| `action` | string, required | save, load or verify. |
| `file` | string, required | File name; `replays/` and `.replay` are added. |

```json
{"action": "save", "file": "boss_bug"}
```

### restart

`op`: `restart`. Start again from the files.

| parameter | type | |
|---|---|---|
| `scene` | string | Start in this scene, also at later restarts; `main` is the one in mote.toml. |
| `seed` | int | Random seed. |

```json
{}
```

### hold

`op`: `hold`. Pause a running window, so that you can step and edit.

```json
{}
```

### run

`op`: `run`. Let a held window go on.

| parameter | type | |
|---|---|---|
| `speed` | number | 1 is normal; 0.25 is slow motion. |

```json
{"speed": 1}
```

## screenshot

A picture of the game: whole, cropped to a node, annotated, from a free camera, a sheet of several moments, or compared with another moment. Draw the present moment. Positions in a full picture times (window width / picture width) are the ones that `click` takes.

Draw the present moment. Positions in a full picture times (window width / picture width) are the ones that `click` takes.

| parameter | type | |
|---|---|---|
| `node` | string | Show only this node and a margin, enlarged. |
| `annotate` | bool | Draw numbered boxes and list what they are. |
| `ui` | bool | false leaves the interface out. |
| `debug` | strings | Overlays: collision, names, rays, cameras, navigation, wireframe, all. |
| `at` | strings | Several recorded moments in one picture, as ticks, `-30` or marks: shows motion. |
| `compare` | string | Mark the pixels that differ from this tick or mark. |
| `eye` | json | Free 3D camera: position [x, y, z] or a node. |
| `target` | json | What the free 3D camera looks at: position or node. Alone, it finds a good place by itself. |
| `fov` | number | Field of view of the free camera in degrees. |
| `center` | json | Free 2D camera: world position [x, y] or a node. |
| `zoom` | number | Zoom of the free 2D camera; 0.25 shows four times as much. |
| `width` | int | Width of the picture in pixels; default 960 or the size of the window. |
| `file` | string | Also write it to this .png in the project. |

```json
{"node": "Player", "debug": ["collision"]}
```

## look

The screen in words, cheaper than a picture: what is visible, where, how large, what is covered, what is off screen; or what is under a point.

What is on the screen, with position, size and share of the picture; what is hidden and by what; what is just outside; the texts of the UI.

| parameter | type | |
|---|---|---|
| `max` | int | Most things to list; default 25. |

```json
{}
```

### hands

`op`: `hands`. Every hand that lies on somebody or something (`crowd.touch`, `crowd.reach`, `hands` of a held thing), the worst first: how far palm and fingers are from the surface and how deep they went in, in millimetres. Tells what a picture hides.

| parameter | type | |
|---|---|---|
| `unit` | int | Only this unit. |
| `eye` | json | Free 3D camera, as for `screenshot`: hands of those who are small in the picture are not laid anywhere. |
| `target` | json | What the free 3D camera looks at. |
| `fov` | number | Field of view of the free camera in degrees. |
| `max` | int | Most hands to list; default 20. |

```json
{}
```

### pick

`op`: `pick`. What is at a point of the screen: UI element, node, world position.

| parameter | type | |
|---|---|---|
| `x` | number, required | Pixels from the left, in window size. |
| `y` | number, required | Pixels from the top. |

```json
{"x": 640, "y": 360}
```

## ui

The HTML interface: elements, computed styles with their source, layout problems.

### ui_tree

`op`: `tree`. Elements with text, value, place on the screen and state.

| parameter | type | |
|---|---|---|
| `selector` | string | List only what this CSS selector matches. |
| `layer` | string | One UILayer node; default all that are shown. |
| `depth` | int | Levels to show. |
| `hidden` | bool | Look inside hidden elements too. |
| `max` | int | Most lines; default 120. |

```json
{"selector": "#hud .slot"}
```

### ui_style

`op`: `style`. Computed style of an element, and which rule in which file and line gave each value.

| parameter | type | |
|---|---|---|
| `selector` | string, required | Element; the first match counts. |
| `property` | string | One CSS property, also when it has its initial value. |

```json
{"selector": "#play", "property": "color"}
```

### ui_check

`op`: `check`. Layout and CSS problems of the interface as it is now: cut text, overflow, low contrast, unknown properties.

| parameter | type | |
|---|---|---|
| `layer` | string | One UILayer node; default all that are shown. |

```json
{}
```

### click

`op`: `click`. Click in the middle of an element and report what happened, as `step` does.

| parameter | type | |
|---|---|---|
| `selector` | string, required | Element, or a node of the scene. |

```json
{"selector": "#play"}
```

## log

What the game reported: log, events, sound, performance.

Messages of scripts and engine.

| parameter | type | |
|---|---|---|
| `level` | string | At least debug, info, warning or error. |
| `filter` | string | Text in message, source or node. |
| `since` | int | From this tick; negative counts back. |
| `max` | int | Most entries, the newest; default 50. |

```json
{"level": "warning"}
```

### events

`op`: `events`. Signals, spawns, frees and scene changes, equal ones counted.

| parameter | type | |
|---|---|---|
| `filter` | string | Such as `spawn`, `Player` or `body_entered`. |
| `since` | int | From this tick; negative counts back. |
| `max` | int | Most lines; default 60. |

```json
{"filter": "died", "since": -600}
```

### sound

`op`: `sound`. What could be heard: sounds, buses, levels and mistakes such as silent buses or clipping.

| parameter | type | |
|---|---|---|
| `ticks` | int | How far to look back; default 300. |
| `analyze` | json | Instead: a sound file, or a synth sound as an object. Loudness, pitch, length, clipping. |
| `picture` | bool | With `analyze`: a spectrogram. |

```json
{"ticks": 120}
```

### perf

`op`: `perf`. Time per tick and picture, draw calls, lights, node counts.

| parameter | type | |
|---|---|---|
| `reset` | bool | Forget the times so far: reset, play, then ask again. |
| `gpu` | bool | Also draw 20 pictures of this moment and wait for the graphics device. |

```json
{}
```

## api

Engine reference: node types, properties, signals, functions, resources, CSS, C#. Search here instead of guessing or using the web. 

| parameter | type | |
|---|---|---|
| `name` | string | Exact name: `CharacterBody2D`, `Sprite2D.frame`, `physics2d.raycast`, `material`, `flex-wrap`, or a C# class: `Input`, `GD`, `Mathf.Lerp`. |
| `search` | string | Words that must all occur in names, descriptions, C# library or docs. |
| `topic` | string | input, settings (every key of mote.toml), expressions, tests, scene, types, functions, resources, scripting, csharp, css, rendering, shaders (what WGSL code can call), audio, loot, engine, programs (RSMPS, Blender and others). |
| `all` | bool | With a type: explain inherited members too. |
| `max` | int | Most hits; default 30. |

```json
{"name": "CharacterBody2D"}
```

## project

The project's files: check everything for mistakes, run tests, get a one-page map, describe a 3D model.

### check

`op`: `check`. Check all files without running them: scenes, connections, resources, missing assets, C#, UI, shaders, tests, unused files. `status` does it by itself after changes.

| parameter | type | |
|---|---|---|
| `json` | bool | As a list of {file, line, level, message}. |

```json
{}
```

### test

`op`: `test`. Run `tests/*.test` in a game of their own. `api topic=tests` explains the format.

| parameter | type | |
|---|---|---|
| `filter` | string | Only tests whose file or name contains this. |
| `update` | bool | Write golden pictures instead of comparing. |

```json
{"filter": "jump"}
```

### map

`op`: `map`. The project on one page: settings, input, scripts with what they do, exports, signals and who uses them, the nodes that matter in each scene, interface, tests, other files. Read it first in a project you do not know.

| parameter | type | |
|---|---|---|
| `full` | bool | List all nodes and files instead of counting the plain ones. |
| `files` | string | Instead: one line per script file whose path or first comment has this, with its length and that comment. |
| `max` | int | Most lines; default 250, with `files` 100. |

```json
{}
```

### search

`op`: `search`. Where something is written: lines of scripts, scenes, settings, interface, data and tests with their class and method or node.

| parameter | type | |
|---|---|---|
| `words` | string, required | Words of the line, best all of them: if no line has all, those with most are listed. Upper and lower case do not matter. `Player.Jump` alone shows the code of that method. |
| `file` | string | Only files whose path has this, such as `scripts/` or `Player`. |
| `max` | int | Most lines; default 60. |

```json
{"words": "jump"}
```

### model

`op`: `model`. What a 3D model contains: size, meshes, materials, animations, problems. With `save`, a rigged character for Blender, RSMPS and others.

| parameter | type | |
|---|---|---|
| `file` | string, required | A .glb or .gltf file. |
| `save` | string | Write it for other programs: a `.glb` with everything in it, or `.rsmps.json` for that and a graph of RSMPS that shows it. |
| `moves` | strings | With `save`: moves from packs that it gets as its first animations. |

```json
{"file": "models/hero.glb"}
```

### packs

`op`: `packs`. Animation packs in the engine's folder, and their moves, which every human character can play. Finds packs that were added meanwhile.

| parameter | type | |
|---|---|---|
| `filter` | string | Part of a move's name, such as `walk`; shows length, loop and speed. |

```json
{"filter": "walk"}
```

### tools

`op`: `tools`. Other programs on this computer, such as RSMPS for pictures, video and sound, Blender or Aseprite. Without `name`: which there are and which of their files become files of the game. With `name`: the tools of its MCP server, what one of them takes, or a call.

| parameter | type | |
|---|---|---|
| `name` | string | `rsmps` lists its tools, `rsmps.build_graph` describes one; with `args` it is called. |
| `args` | map | Parameters of the tool; {} for none. |
| `save` | string | File in the project for the answer: a picture, text, or as `.rsmps.json` the graph that RSMPS made, which is then rendered into the game. |

```json
{"name": "rsmps.find_nodes", "args": {"query": "fire"}}
```

## playtest

A person plays in a window and talks with you: read and answer messages, take notes.

### playtest_status

`op`: `status`. What goes on in the playtest: who is connected, waiting messages, marks, changes with their ids, open points, recent timeline.

```json
{}
```

### playtest_wait

`op`: `wait`. Get the player's next message with its moment and picture; waits until there is one. Then make the change, answer with op=say, and wait again. While you do this, messages come to you instead of the Claude that the game starts itself.

| parameter | type | |
|---|---|---|
| `timeout` | number | Seconds to wait; 50 if left out. |

```json
{"timeout": 50}
```

### playtest_say

`op`: `say`. Say something to the player; it appears over the game.

| parameter | type | |
|---|---|---|
| `text` | string, required | One or two plain sentences in the player's language. |
| `working` | bool | true: you go on working on the same message. |

```json
{"text": "Jumps go a third higher now. Try the gap again."}
```

### playtest_note

`op`: `note`. Write into the playtest's notes. Answers with the id of the note.

| parameter | type | |
|---|---|---|
| `kind` | string, required | summary, bug, wish, feeling, decision, open, note, or done. |
| `text` | string | One sentence; for `summary` a short paragraph. |
| `id` | int | With `done`: number of the bug, wish or open point that is settled. |

```json
{"kind": "bug", "text": "The player gets stuck on the edge of the second platform."}
```

### playtest_undo

`op`: `undo`. Take a set of changes back, files and live values together.

| parameter | type | |
|---|---|---|
| `id` | int | Number of the change; the last one if left out. |

```json
{}
```

### playtest_retry

`op`: `retry`. Put the player back to a marked moment, with all changes in force. Only when they want to try again.

| parameter | type | |
|---|---|---|
| `mark` | int | Number of the mark; the last one if left out. |

```json
{}
```

### playtest_report

`op`: `report`. Read the notes of earlier playtests, to build on them. A recorded test answers with a short summary first: what the player said and did, their answers at the end and pictures from random moments.

| parameter | type | |
|---|---|---|
| `session` | string | Name of a session's folder, or `last`; without it, all sessions are listed. |
| `from` | string | Recorded tests: every line from this moment, as `1:20`. |
| `to` | string | Up to this moment; a minute after `from` if left out. |
| `at` | string | Recorded tests: the tick of this moment and how to see the game as it was. |

```json
{"session": "last"}
```

## Input

```text
Input is a list of steps separated by `;` or new lines. Times are ticks, or seconds as `0.5s`.
  right 60                    hold the action `right` for 60 ticks; without a time: 1 tick
  right 60; right+jump 4      `right` stays down across both, `jump` is pressed at tick 61
  right*0.5 30                half strength
  Space 2, key:A 10, mouse:left 5, pad:south 2     keys, mouse buttons and pads directly; all names are listed below
  right until Player.position.x > 300              hold until it is true, at most 600 ticks; `max 120` after it sets another limit
  wait 20                     nothing pressed; `wait until exists(Boss)`
  press sprint ... release sprint                  stays down over later steps; `release all`
  click 640,360   click #play   click Enemy right  screen position, UI selector or node, and button; 2 ticks
  click Menu #play            the element in the UILayer `Menu`, when several layers have that id
  move nearest("enemies", Player)               any target may be an expression, taken at that moment; `move` to nothing does nothing
  move 100,200   drag 10,10 200,80 20   wheel -1   aim -30,5 10     mouse; `aim` is relative motion, shared over its ticks
  stick left 1,0 30           pad stick, y down
  screen 1600x720             another window size; only stretch `expand` shows more or less of the game then
  type hello world            text for the focused field
  touch 100,200 10            finger on the screen
  steam {"name": "Ada", "achievements": {"ACH_1": false}}     play Steam: what the game knows of it from now on
  steam join {"lobby": "7"}  something that `Steam.Events()` has in this tick; both only where Steam is off
  (jump 2; wait 20) x3        repeat
Whatever is held at the end of a call is released by the next one, unless that one goes on holding it.

key:     A to Z, Digit0 to Digit9, F1 to F35, Space Enter Escape Tab Backspace Delete Insert Home End PageUp PageDown
         ArrowLeft ArrowRight ArrowUp ArrowDown ShiftLeft ShiftRight ControlLeft ControlRight AltLeft AltRight MetaLeft MetaRight
         Minus Equal Comma Period Slash Semicolon Quote Backquote BracketLeft BracketRight Backslash CapsLock
         Numpad0 to Numpad9, NumpadAdd NumpadSubtract NumpadMultiply NumpadDivide NumpadDecimal NumpadEnter
         and the rarer W3C codes. A key is its place on a US keyboard, whatever is printed on it.
mouse:   left right middle
wheel:   up down
pad:     south east west north (A B X Y on an Xbox pad), l1 r1 (shoulders), l2 r2 (triggers), l3 r3 (sticks pressed),
         select start, up down left right (the cross)
axis:    left_x- left_x+ left_y- left_y+ right_x- right_x+ right_y- right_y+; y+ is down
```

## Expressions

```text
Expressions read the running game and never change it.
  Player.position.x > 300 && Player.is_on_floor()     nodes by path or unique name, properties, methods that return something
  Player._combo, Player.Score                         script fields, private ones too
  Level/Door.visible, %Door.visible, node("a-b")      paths; put spaces around / to divide
  count("enemies") == 0, count("RigidBody2D")         nodes of a group, or of a type and its descendants
  count("enemies", hp < 3), any(...), all(...), sum("coins", value), list("enemies", position)     per node, with its properties by name
  nearest("enemies", Player).hp                      the closest node of a group or type
  distance(Player, Boss) < 100, length(Player.velocity), near(Player.position.y, 200, 2)
  exists(Boss), on_screen(Boss), screen(Boss)         position on the screen in pixels
  ui("#score").text == "3", ui("#play").visible, .focused .hovered .disabled .checked .value; ui_all(".row").length; ui("Menu #play") in the layer Menu
  Town._stock["wood"], Town._roads[3], Town._list[-1]  dictionaries by key, lists by number, from the end when negative
  event("died") > 0, event("Coin.body_entered"), event("spawn"), errors() == 0     since the step, trace or test began
  Input.pressed("jump"), Input.strength("right"), Input.mouse, tick, time, paused, scene
  physics2d.raycast([0, 0], [100, 0]).collider, abs min max round floor ceil sqrt clamp
  && || ! == != < <= > >= + - * / %, ( ), [x, y], "text", true, false, null; also and, or, not
A node that does not exist counts as null in `until` and `trace`, so waiting for one works: exists(Boss).
```

## Tests

```text
Files `tests/*.test`. Each test starts the game afresh. One instruction per line; `//` begins a comment.
  test "lands on the platform"        begins a test
  scene levels/one.scene              instead of main_scene
  seed 7                              instead of the seed in mote.toml
  set Player.position = [100, 200]    any property; the value is JSON or `=expression`
  call Player.take_damage(1)          any method
  global tree.reload_scene()          an engine function that needs no node; `call tree.reload_scene()` does the same
  reopen                              close the game and open it again: saved games and user data stay
  show Player.position                print a value, also when the test passes: no need for an expectation that fails
  track h = Player.position.y         from now on follow a value: h.min h.max h.start h.end h.changes
  never Player.health < 0             must stay false during every `play` and `until` that follows
  play right 60; right+jump 4         play input, see `api topic=input`; stops the test when it cannot
  until Player.is_on_floor() max 120  let time pass until it is true; default at most 600 ticks
  expect near(Player.position.x, 300, 5) && h.min > 100
  shot start                          compare with tests/golden/<test>-start.png; `shot start 0.5%` allows that many pixels
  replay replays/bug.replay           plays it and compares every fingerprint
  allow "no path"                     log errors with this text are expected; any other error fails the test
Expressions are those of `query`; `event("died")` counts since the last `play` or `until`.
```
