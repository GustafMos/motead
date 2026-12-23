# Other programs

Mote is the game engine; pictures, video, sound and models are often made elsewhere. Mote works with
other programs in three ways, without being told: their files become files of the game, their tools can
be called, and the game can be filmed for them. RSMPS, Blender, Aseprite and FFmpeg are known; any
other can be added.

`mote do tools` tells which programs were found, and what to do for the others.

RSMPS comes with its command line: install its [desktop app](https://github.com/GustafMos/rsmps/releases),
0.90.0-beta.55 or later. On Windows that is all. On macOS and Linux also press Install at Settings > AI
assistant > Command line. Mote finds it by itself, and it needs no Node.js and no window. Films, sound and GIFs
going into a graph need FFmpeg.

## Their files in the project

Save the program's own file in the project and use what comes of it:

| In the project | Becomes | Made by |
|---|---|---|
| `art/torch.rsmps.json` | `art/torch.png`; when it moves, a sprite sheet with `art/torch.frames`; sound as `art/torch.flac`; or its 3D as `art/torch.glb`, see below | [RSMPS](https://github.com/GustafMos/rsmps) |
| `art/hero.aseprite`, `.ase` | `art/hero.png` and `art/hero.frames` with its tags as animations | Aseprite |
| `art/house.blend` | `art/house.glb` | Blender |

```text
[AnimatedSprite2D] Torch
  frames = "art/torch.frames"
```

- They are made when a game opens, and again whenever the file is saved while the game runs: save in Blender,
  see it in the game. `mote do check` and tests do not need the program.
- Several results of one kind go into a folder, such as `art/torch/`.
- `made.json` in the project remembers what was made from what. Commit it together with the results, so
  that the project works on computers without the program.
- A file that something else made, or that you changed by hand, is never replaced; Mote says so instead.
- Releases hold the results and not the sources.
- Mote plays no films. An RSMPS graph becomes a sprite sheet of at most 256 frames.

RSMPS files hold no media. What goes into their Media In nodes, and other wishes, stand in `mote.toml`:

```toml
[make."art/portrait.rsmps.json"]
input = { "" = ["art/src/photo.png"], "Mask" = ["art/src/mask.png"] }   # "" is the first Media In
args = ["--size", "256x256"]

[make."art/scrap.blend"]
off = true
```

A node of an RSMPS graph that is named after a file, such as `hero.glb` or `art/src/photo.png`, gets that
file, from next to the graph or from the project. Then nothing needs to stand in `mote.toml`, and a person
who opens the graph sees what to drop where.

### 3D from RSMPS

```toml
[make."art/street.rsmps.json"]
model = true                      # everything in its 3D Scene: art/street.glb
# model = ["Car", "Old lamp"]     # or a file for each of these parts, named as in the request: art/street/Car.glb ...
```

RSMPS writes such files from 0.90.0-beta.55 on, and needs a graphics device for it. Names, a character's own
pictures, wear and `--own-size` came with beta.56. What Mote does with them:

- **Size**: metres, if the scene has a unit (`"unit"` in `make_scene`, "Unit in metres" on a Group 3D). Otherwise
  Mote passes on that it has none; add `args = ["--scale", "0.5"]`.
- **Parts** are the nodes of the model: `Model3D` shows all of it, `mesh_file = "art/street.glb#Car"` one part,
  and a `BoneAttachment3D` can follow a part. Put `"separate": true` into the request, or parts are joined.
  Copies are counted: `Wheels 1`, `Wheels 2`.
- **Movement** is one animation named after the graph. A part that is not there yet has no size and is not drawn.
- **Characters** keep their bones and face shapes. Human ones also play the moves of
  [packs](ANIMATION_PACKS.md), even if RSMPS saved them in the middle of a step.
  A single character from a file keeps its size and stands on the ground with `args = ["--own-size"]`; without it,
  it comes back in the scene's units with its middle at the origin. Its own pictures come back as they were.
- **Wear**: rust, dirt, moss and snow of still parts are in their pictures. Posed characters and rigged models come without.
- **Materials**: color, metal, roughness, relief, glow and glass. Lacquer (clearcoat), velvet (sheen), soap film,
  brushed metal and the strength of reflections (specular) are left out: Mote draws these materials without them.
  Materials are named after their node or preset. Two different ones of one name become `Paint` and `Paint 2`,
  and that number can change with the scene: name the ones you want to find again.

## Characters for them

```sh
mote do model file=models/hero.glb moves='["Walk_Loop", "Zombie_Bite"]' save=art/hero.glb
mote do model file=models/hero.glb moves='["Walk_Loop"]' save=art/hero.rsmps.json
```

The first writes one `.glb` with everything in it for Blender, RSMPS and others: the moves from
[packs](ANIMATION_PACKS.md) are ordinary animations, in this order and before its own, and the whole character,
hat and sword included, has a single skin in metres. The second also writes a graph for RSMPS whose 3D
Character plays the first move, and brings the result back as a sprite sheet. In the RSMPS app, open the
graph and drop the `.glb` on the node of the same name; then a camera, a video or a face can move the
character instead. On its own command line name the file, `rsmps model save hero.rsmps.json --input
hero.glb=hero.glb --own-size --out out.glb`: without `--input` RSMPS saves a figure of its own. Mote names
the file by itself. Old command lines of RSMPS, up to version 1c5d23c, take no 3D files, and Mote says so.

## Their tools

`tools` calls the MCP server of another program, also in the middle of a game:

```sh
mote do tools name=rsmps                         # its tools
mote do tools name=rsmps.find_nodes 'args={"query": "fire"}'
mote do tools name=rsmps.build_graph args='{...}' save=art/fire.rsmps.json
```

`save` puts the answer into the project. For RSMPS it takes the graph out of the link that the answer
holds, so the picture is in the running game a moment later, and a person can open the same file in RSMPS
and go on by hand. If the RSMPS app is open and allows it, Mote talks to that one. `save_to` in `args` is the
business of RSMPS: it saves in the folder that was chosen in its settings and not in your project. It may
pick another name there, which its answer tells.

## Films

`mote film` plays a recording again and writes every picture and the sound, smooth and in time however slow
the computer is:

```sh
mote film                                        # what the running game just played
mote film replays/boss.replay --from 12 --to 40 -o boss.mov
mote film --scene levels/level1.scene --input "right 60; jump+right 20" -o jump.mp4 --width 1280
mote film playtests/2026-12-23-1/replay.json -o trailer.mp4 --look art/night.rsmps.json
```

- `.mp4` is small and plays everywhere, `.mov` is ProRes for cutting, any other name is a folder of PNG
  pictures and `sound.wav`, which needs no FFmpeg.
- `--look` sends the film through an RSMPS graph with a Media In and an Output node: grades, old film, a CRT.
- Recordings come from `mote do replay action=save file=boss` and from every playtest.

## Adding a program

`~/.mote/tools.toml` (Windows `%USERPROFILE%\.mote\tools.toml`) is yours and not part of a project. A
project cannot name programs to run, so opening somebody's game starts nothing but what you listed here.

```toml
[krita]
doc = "Krita, painting"
files = [".kra"]
run = ["krita"]
make = ["--export", "--export-filename", "{out}/{name}.png", "{in}"]

[blender]
mcp = ["uvx", "blender-mcp"]                     # or "http://127.0.0.1:9000/mcp"

[rsmps]
run = ["node", "/path/to/rsmps/dist-cli/rsmps.mjs"]    # only for a copy of its source
```

`{in}` is the file, `{out}` an empty folder, `{name}` its name without the ending. Whatever is in the folder
afterwards becomes part of the game; a sheet with JSON as Aseprite writes it also gets its `.frames`. MCP servers
are reached over standard input or on this computer over HTTP. `MOTE_TOOLS` names another file, and the
environment variable `RSMPS` another command of RSMPS or its `rsmps.mjs`. A `.cmd` for Windows needs its whole path.
