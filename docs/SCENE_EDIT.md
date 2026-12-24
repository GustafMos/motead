# Editing scenes while they run

Start with `mote play` and press F6. The game stands still, you look around freely, and what you change is written
into the scene files at once. F6 again, and you play on in the changed scene. There is no editor besides the game.

It is part of the tools: `mote play` and developer builds have it, exported games do not. A game that uses F6 itself keeps
it; Control+F6 then opens the editor.

## Looking around

W A S D fly, Q and E go down and up (up to 600 m above the ground), Shift is faster. The right button looks around (in 2D it moves the picture), the
middle button slides, the wheel goes to what the mouse points at. **Game's view** goes back to the game's camera. Space
lets the game run while you edit.

## Changing what is there

| | |
|---|---|
| Click | Select. A second click on the same place goes further into it, as from a house to its roof. |
| Drag | Move along the ground. The arrows (on the thing itself only their ends) move along one axis, the ring turns. |
| R, T | Turn by 15°, with Shift by 45° |
| `[` `]` | Smaller, larger |
| Page up, Page down | Higher, lower; G puts it on the ground |
| Control+D, Delete | Copy, remove |
| F | Look at it |
| Control+Z, Control+Y | Undo, again |

The panel on the right shows the values that matter; **Show everything** shows all. **Scene** on the left lists
the nodes. The line below the name says which file is changed: what belongs to an instanced scene changes everywhere
that scene is used. One copy in a `MultiMeshInstance3D` can be moved like a node.

F1 still talks to Claude while you edit. Undo leaves a file alone that somebody else has changed since.

## Putting things down

**Things** on the left lists the project's scenes and models. Choose one and click where it belongs; **Strew** puts down
many in one stroke, each turned and sized a little differently.

A file `shelf.json` in the project makes a list of your own:

```json
{
  "into": "Placed",
  "things": [
    {"group": "Yard", "name": "barrel", "what": "MeshInstance3D", "props": {"mesh": "cylinder", "position": [0, 0.5, 0]}},
    {"group": "Cars", "files": "models/car_*.glb", "what": "Model3D", "props": {"model": "$file", "meta": {"kind": "$name"}}}
  ]
}
```

- `into` is the node that takes new things. If it is an instanced scene, they are written into that scene's file, so one
  file can hold what was placed for several scenes.
- `what` is a node type or a `.scene` file. `position` lifts it above the ground.
- `files` makes a thing of every file with such a name; `$file` and `$name` stand for it.

List the file under `[export]` `exclude` in `mote.toml`; a game does not need it.

## Painting towns

A tile set (`*.tiles`, see `COLLAPSE.md`) appears under **Paint an area**. Hold the button and draw: tiles that fit
each other fill the area, and streets go on from what is already there.

- **Another one** (R) fills the last area differently. Drawing over an area does so too.
- Click a tile to choose what stands there. The pale ones do not fit as it is; then what is around gives way. A tile chosen by
  hand stays when you draw over it.
- `[` and `]` change the width, X erases, Esc ends it.

The area is one node. Its `meta` lists the cells, and it has a child for every tile with a model or scene. On land each tile
stands at the height of its middle.

## Things that scripts make

What a script builds is in no file, so changes to it last only until it is built again. A script can let go of such a
thing: give it, or any node above what it builds, the method

```csharp
public Dictionary<string, Variant> EditTake(Node node, int copy, Vector3 at)
```

It is called when something below is clicked. `copy` is the number in a `MultiMeshInstance3D` or -1, `at` the place. It
must not change anything. Return an empty map for "not mine", or:

| | |
|---|---|
| `what`, `name`, `props` | The node that shall take its place; `position` is in the world. |
| `into` | Path of its parent; without it `into` of the shelf. |
| `also` | List of maps with `node`, `prop`, `value`: exports of nodes in scene files that make the script leave the thing out from now on. |

Only when somebody moves, turns or removes it is this written: the thing becomes a node, `also` is set, and the script
builds without it.

A game that stands still does not notice changes. If the script at the root of the scene has a method
`public void EditChanged()`, it is called after every change and after undo, for what the game derives from the scene:
houses that can be entered, ground under them (`Land.Build`), blocked cells.

## For tests

`mote_player::play::Play` runs the player without a window; `crates/mote-player/tests/scene_edit.rs` shows how to click and
drag in it.
