# The Mote engine

Read this first. It explains how the engine is put together and which file to open for what.

## Ideas

1. **Godot's words, not Godot's editor.** Node types, properties, signals, units and C# callbacks
   carry Godot 4 names, because models already know them. Differences are listed below.
2. **Everything is text or is reachable as text.** Scenes, resources, UI, styles, scripts and
   settings are files; the running game is a tree of named nodes with typed properties.
3. **No hidden state.** All state is a declared property, or is saved by its module. So any
   moment can be saved, compared, rewound and replayed exactly.
4. **Fixed ticks, one source of randomness, recorded input.** The same project, seed and input
   give the same state on every run. Rendering reads state and never changes it.
5. **One declaration.** `mote-core/src/nodes.rs` declares every node type. The scene checker, the
   agent protocol, `mote api` and the C# classes come from it.
6. **Errors say what to do.** File, line, the accepted form, and the closest valid name.

## Crates (`crates`)

| Crate | Job |
|---|---|
| `mote-core` | Node tree, node types, scene files, signals, input, timers, tweens, animation, snapshots. No IO. |
| `mote-physics` | 2D and 3D physics (Rapier), character movement, areas, rays, joints, navigation, mouse picking. |
| `mote-crowd` | Thousands of units on foot: shared paths, avoidance, sight, walls and gates. See `CROWD.md`. |
| `mote-land` | Landscapes of tens of kilometres from a recipe and a seed, loaded around people, and everyone in them. See `LAND.md`. |
| `mote-shroud` | Fog of war: what each side sees, has seen and remembers. See `SHROUD.md`. |
| `mote-collapse` | Wave function collapse: fills cells with tiles whose sides fit, tells what fits in one. See `COLLAPSE.md`. |
| `mote-text` | Fonts, shaping, wrapping, glyph atlas. |
| `mote-ui` | HTML and CSS game UI: parsing, cascade, layout, transitions, focus, input, draw list. |
| `mote-model` | glTF loading, primitive meshes, skeletal animation, moves for every human skeleton, hands that touch and heads that look (`HANDS.md`). |
| `mote-packs` | Turns bought animation packs (zip, glTF, FBX) into moves. Tools only, not in releases. |
| `mote-import` | Works out simpler versions and soft shade of models, in the background. Tools only; the results go into releases. |
| `mote-link` | Works with RSMPS, Blender, Aseprite and others: their files, their MCP tools, films. Tools only, not in releases. |
| `mote-update` | Small updates: what differs between two releases, and copies that fetch only that. For tools and launchers. See `UPDATES.md`. |
| `mote-render` | wgpu renderer: 2D, 3D, UI, post effects, screenshots, node picking. |
| `mote-audio` | Mixer, buses, positional sound, synthesised effects; output device optional. |
| `mote-steam` | Steam, optional: what scripts see of it, and the connection to Valve's library, which is loaded at run time. See `STEAM.md`. |
| `mote-script` | C# hosting: the one bridge function each way, CoreCLR, NativeAOT and browser hosts. |
| `mote-runtime` | A game: project folder or pack + world + modules. Hot reload, replay, rewind. |
| `mote-agent` | Commands for agents, MCP and HTTP server, project check, `.test` runner, playtest with in-game chat, editing scenes while they run (`SCENE_EDIT.md`). |
| `mote-server` | A game without picture, interface and sound: built without the `view` feature of `mote-runtime`. |
| `mote-player` | Window, gamepads, sound device; the browser entry point; speed and errors in test versions (`MEASURING.md`). |
| `mote-cli` | The `mote` command. |
| `csharp/` | `Mote.Sdk` (API for scripts), generator, hosts. |

Dependencies point downwards only: core ← modules ← runtime ← agent ← player and CLI.

## A project

```text
mote.toml            settings: name, main_scene, window, input actions, physics layers, buses
main.scene           scenes (format: mote-core/src/scene.rs)
ui/hud.html hud.css  interface
scripts/*.cs         one class per script; Game.csproj in the root is made by the first build
tests/*.test         scripted play with expectations; golden pictures in tests/golden
art/ audio/ models/ shaders/
```

`mote new <dir> --template 2d|3d|ui|empty` makes one, with a `CLAUDE.md` for the agent that works on
it. `.mote/` holds what can be made again: compiled scripts, pictures of failed tests, and
`live.json`, the address of the running game.

Games and samples to learn from: `games/lantern` (2D platformer with lights and shadows), `games/relic` (3D
adventure), `games/harbour` (Saltmere: town management, nearly all interface), `samples/herbarium` (an
interface without a grid: dragged cards, ring menu, skill tree), and the templates in `crates/mote-cli/templates`.

## Working in a game

`mote-agent` has one table of commands (`commands.rs` collects the tables of its modules). The help,
the MCP tools, `mote do` and [AGENT_TOOLS.md](AGENT_TOOLS.md) all come from it, so a new command is
one entry with name, parameters, doc and example. `mote api <name>` answers from the declarations,
these documents and the C# library.

Hosts own a `mote_agent::Session` and call `tick` instead of `Game::step` and `poll_files` instead of
`Game::poll_changes`, so that agents can add input, wait for conditions and hear of changed files.

## One tick (`World::step`)

input events → **Input** modules (UI, picking) → `_Input` → `_PhysicsProcess` → **Physics**
modules → `_Process` → timers, tweens, animation → **Late** modules (audio, navigation, UI
layout) → queued frees → scene change. Deferred signals run after every stage.

`_Process` and `_PhysicsProcess` both run once per tick with a constant delta. The renderer
interpolates between ticks, so motion is smooth on any display.

## Differences from Godot

- `CollisionShape2D/3D`, `MeshInstance3D` and others hold their shape in properties; there are no
  separate Shape or Mesh resources. Materials, animations, tile sets, sprite frames and
  environments are plain maps, inline or in a JSON file.
- Gravity is not added to `CharacterBody` velocity for you (as in Godot), and `RigidBody` contact
  signals need `contact_monitor`.
- Game UI is HTML and CSS in a `UILayer`, not Control nodes.
- 2D lights need a `CanvasModulate` in the scene. Their shadows need `shadow_enabled`, as in Godot;
  solid tiles are occluders without being told.
- `BoneAttachment3D` is a direct child of a `Model3D`; there is no Skeleton3D node.
- Animations of one human character fit all others without a retargeting step; see
  [ANIMATION_PACKS.md](ANIMATION_PACKS.md).
- Holes in meshes, flying debris, smoke and people thrown by a blast: [BREAKING.md](BREAKING.md).
- `mote-kit` makes houses, ruins, animals and clothed people with a skeleton from a small text: [KIT.md](KIT.md).
- Files of RSMPS, Blender and Aseprite in a project become pictures, sprite sheets, sound and models by
  themselves; see [OTHER_PROGRAMS.md](OTHER_PROGRAMS.md).
- Random loot is a `.loot` file and `Loot.Roll(path)`: rarity first, from the top down, then the item. See [LOOT.md](LOOT.md).
- `Timer`, `Tween` and animation run on game time and stop when paused.
- 2D shader and 3D shader code is WGSL.

## Rules for engine code

- `mote-core` and the modules must not read clocks, files, environment or OS randomness, and must
  not iterate a `HashMap` where the order can reach game state. Use `World::rand_u64`.
- Use `libm` for sin, cos, exp and atan2 in simulation code; results of std differ by platform.
- A module emits only through `World::defer_emit`. Its own state goes through `save`/`load`.
- A new feature starts as a declaration in `nodes.rs` with a doc line, then gets its
  implementation and a test.
- Property reads in engine code use index constants: `n.f32(nodes::Timer::time_left)`.
- Everything must build for `wasm32-unknown-unknown`, except device and process code, which sits
  behind features.
- No platform calls outside `mote-player`, `mote-script` hosts, `mote-steam`'s client and `mote-audio`'s device feature,
  so a console port replaces only those.

## Large worlds

Positions are 32 bit numbers. Their steps grow with the distance from the middle of the world: 0.06 mm at
1 km, 1 mm at 10 km, 2 mm at 20 km, 8 mm at 100 km.

- The picture stays still at any of these distances, because it is computed relative to the camera.
- Physics was measured with a walking character, a slope, a stack of boxes and a rolling ball. Up to
  100 km nothing falls through the floor, stacks stand and bodies fall asleep.
- What gets worse is slow movement, since every tick rounds to such a step. A character that walks
  1.5 m/s is off by 0.02 mm per tick at 1 km, 0.1 mm at 5 km, 0.4 mm at 10 and 20 km (2 % of its speed) and
  1.6 mm at 100 km (6 %). Its movement of 0.3 m/s sideways is 17 % too fast at 20 km and 56 % at 100 km.
  Below 0.06 m/s nothing moves at 20 km, and below 0.23 m/s at 100 km.
- Crowds (`CROWD.md`) count in 64 bits and are exact at any of these distances.
- So keep physics within 10 km of the middle. For larger worlds, move everything back towards the
  middle from time to time.

## Servers

`mote-server <project folder or game.pack>` runs a game without picture, interface and sound; the program
contains none of their code. Nodes and scripts behave as on a player's computer, but `UILayer` data stays as
the scene has it and sounds never play, so game logic must not wait for the `finished` of a sound.
`scripts/ci/server.sh` checks that. It does not host games yet; a player's computer does ([MULTIPLAYER.md](MULTIPLAYER.md)). Measured on one slow cloud core with a small 3D
game: 1 ms to start, 9 MB of memory, 2 % of the core at 60 ticks per second, which is mostly waking up; with C#
about 40 MB in development.
