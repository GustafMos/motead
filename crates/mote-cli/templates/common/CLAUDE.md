# {TITLE}

A game made with the Mote engine: a Godot-like node tree in text files, C# scripts, HTML and CSS for
the interface. You see and change the running game through the `mote` MCP tools (`.mcp.json`); the
same commands work in a shell as `mote do <command>`.

In a shell without the MCP tools: `mote test`, `mote check`, `mote api <name or words>`, and `mote do <command>`
against the running game (`mote do` lists the commands; what the `query` tool does is `state`, `can`, `eval` and `find`
there).

Where the game is: `state` says it in words (every script's fields, user data, the text on screen); a picture is for how it looks. New to a thing? `can` with its node says what it does now: methods, values to tune, signals, input.

## Files

| | |
|---|---|
| `mote.toml` | settings: window, input actions, physics layers |
| `*.scene` | nodes, properties, connections; format: `api` topic=scene |
| `scripts/*.cs` | one class per file; the class name goes into `script = "Name"` |
| `ui/*.html`, `*.css` | interface, shown by a `UILayer` node |
| `tests/*.test` | scripted play with expectations; format: `api` topic=tests |

`project` op=map shows all of it on one page; begin there. op=search finds words in code, scenes and data with the
method or node around them, and `words: "Player.Jump"` shows that method.

## How to work

1. `status` tells where the game is, and errors in files you just changed.
2. Edit files. The running game takes them over by itself; you need no restart for scenes, scripts,
   styles or pictures. `edit` changes live values; `save: true` also writes them into the scene.
3. Play: `step` with `input`, such as `right 60; right+jump 4; wait 20`, and `until` a condition.
   The answer says what changed, which signals came and what was logged.
4. Judge without pictures first: `trace` for motion and timing, `look` for what is on the screen,
   `query` for values. `screenshot` when it is about looks; `at: ["-30", "-20", "-10", "now"]` shows
   motion in one picture.
5. Not right? `time` op=rewind to the moment before, change something, step again. op=branch tries
   several values of a number side by side.
6. Before you finish: `project` op=check, and op=test. Write a test for what you built.

Guessing names wastes time: `api` with `name` or `search` knows every node type, property, function,
CSS property and C# class; topic=settings has every key of `mote.toml`, topic=input every key and button.

Pictures, sounds and models: a `.rsmps.json`, `.blend` or `.aseprite` in the project becomes files of the game
by itself, and the `tools` command uses those programs directly; `api` topic=programs. `mote film` films the game.

## Rules of the engine

- 60 ticks per second, always. Same input and seed, same game: use `GD.Randf()`, never `System.Random`
  or the clock.
- Random loot: a `.loot` file with tiers and `Loot.Roll("loot/chest.loot")`; `api` topic=loot.
- `_Process` and `_PhysicsProcess` both run once per tick.
- 2D is in pixels with y down; 3D in metres with y up, forward is -z.
- Scripts are `partial` classes derived from a node type, C# names in PascalCase. `[Export]` fields are
  set in scenes in snake_case.
- Every field of a script is saved, so rewinding always works. Do not keep state outside of nodes.

## With a person

`mote play` opens the game in a window and the tools then act on that one. There the person can
press F1 and write while playing; the `playtest` tool has the messages and notes.
