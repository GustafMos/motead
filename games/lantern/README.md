# Lantern

A small action platformer in the dark. You carry the last flame to the beacon. The flame burns down, and
its light is what you see by, what keeps the shades away, and, thrown as a flare, your weapon.

Play: `mote play`. Tests: `mote test`. Check: `mote check`.

| | Keyboard and mouse | Gamepad |
|---|---|---|
| walk | A D or arrows | stick, d-pad |
| jump, wall jump | Space, W, up | A |
| flare (costs oil) | K, E, left click | X |
| close the lantern (hold) | Shift, L, right click | LB, RB |
| pause | Escape, P | Start |

Jump, flare and close can be rebound in the options. Lamps save the game; dying goes back to the last one.

## Scenes
- `menu.scene` start screen; `win.scene` the end with the totals; `again.scene` loads the last lamp after dying.
- `levels/level1` Kindling: jumps, embers, shades. `level2` The Cistern: closed lantern, moths, wall jumps,
  husks as steps. `level3` The Throat: the chase and the beacon.
- `player.scene`, `things/*.scene`: lamp, ember, mover, water, door, flare, moth, shade, husk, Dark, beacon.
- `backdrop.scene` parallax; `music.scene` five layers in step; `ui/hud.scene` HUD and pause; `settings.scene` options.

## How it is built
- Levels are designed in `tools/levels.py`, which writes the scenes and
  `tests/gaps.test` (every pit jumped early, at the edge and late). Edit there, not in `levels/`.
- `tools/art.py` draws all pictures. After it, run `tools/levels.py`.
- The lights cast shadows (`shadow_enabled`); the tiles of `Look` are what blocks them. Shaders: `fog`, `water` and `dark`.
- `tests/run.test` finishes each level by scripted keys.
