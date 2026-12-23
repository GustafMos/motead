# Relic

A third person adventure on a small island. Three courts each hold a relic behind a machine: stones that have to be
weighed, a beam of light that has to be led, a boulder that has to be sent down the right lane. Walking statues guard
the paths between them. With all three relics the temple on the hill opens.

| | keyboard and mouse | gamepad |
|---|---|---|
| move, look | W A S D, mouse | left stick, right stick |
| jump, sprint | Space, Shift | A, right shoulder |
| use, talk, hold to drag | E | X |
| throw a pebble | Q | Y |
| pause | Esc or P | Start |

Statues see ahead of them and hear running feet. They do not look into reeds, do not enter courts, and walk to a pebble's noise.

- `main.scene` puts the parts together; the node `Game` holds state, menus, conversation and saved games.
- `scenes/`: `island` (ground, sea, plants), `weights`, `mirrors`, `boulder_run` + `boulder_court`, `temple`, `camp`,
  `player`, `guardian`, `relic`, `camera_rig`, `pebble`, two figures.
- `bench/crowd.scene`: how many moving characters fit into a tick; set `count` and `kind`, then `mote do perf`.
- `tools/build_assets.py` makes the terrain mesh, sea depth, map and plants. `tools/make_routes.py` writes the tests
  that walk the island. Both only when the island changes.
- `tests/`: each court alone, the whole journey by key presses, guardians, menus, saving. Run `mote stop` first: a game
  that runs in the background shares its saves and options with the tests.
- There are no sound or model files: everything is synthesised, or made of primitives and generated meshes.
