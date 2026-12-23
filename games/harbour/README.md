# Saltmere (harbour)

A small town, ten days, and an interface that is not a grid. Bring the harbour to 500 inhabitants before
day ten ends; when everyone has left, it is over. Everybody has a name, a mood and reasons for it.

| | Mouse | Keyboard | Gamepad |
|---|---|---|---|
| choose, confirm, back | click, right click | arrows, Enter, Esc | stick or cross, south, east |
| next panel | – | Q, E | L1, R1 |
| map | drag, wheel | WASD, Z, X | right stick, L2 (out) |
| hold time, faster, menu | buttons at the right | P (can be changed), F, F10 | north, R2, start |

Drag goods from the stores onto buildings or people, and portraits onto workplaces.

**How it is built.** `scripts/Town.cs` is the simulation: hourly steps, its own random numbers, no engine calls, so
a saved town goes on identically. `Game.cs` holds time, camera, windows, focus and dragging. Every panel is its own
`UILayer` (base `Ui0.cs`, windows `Win.cs`) with markup in `ui/`; a change in one does not lay out the others. Curves
are `Line2D` nodes on canvas layers between them. Looks are CSS variables in `ui/theme.css`, texts in `ui/lang/`.
Pictures come from `tools/art.py`, sounds are synthesised (`Snd` in `Win.cs`, `art/song.json`).

**Scenes.** `main.scene` is the whole game. `tests/robot.scene` is the game with a robot that presses its buttons.

**Tests.** `game.test`: a robot wins, a robot loses, saving and loading goes on identically. `hands.test`: mouse,
keyboard and gamepad by raw input, window shapes, options. `tools/sample.py` renews the sample data in the scene.

Font: Caladea, SIL Open Font License 1.1 (`fonts/LICENSE-Caladea.txt`).
