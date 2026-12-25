# Mote/AD

**M**achine-**O**perated **T**oolkit & **E**ngine for **A**gentic **D**evelopment

Motead is a game engine built for AI agents. An agent can look at a running game, play it, change it and test it
through text commands. Rust core, C# scripts, HTML and CSS for interfaces, and Godot's names for nodes,
properties and signals. While a person plays, they can talk to Claude in the game window; it changes the
game live and keeps notes about the test. The command and the files are called `mote` for short, and so is the
engine in its documents.

```
git clone https://github.com/GustafMos/motead.git engine && cd engine
cargo install --path crates/mote-cli                   # the `mote` command; scripts need the .NET 10 SDK
mote doctor                                            # what this computer still lacks
mote new my-game --template 2d && cd my-game           # 2d, 3d, ui or empty
mote play                                              # F1 opens the chat when Claude Code is installed
mote export web                                        # or linux, windows, macos, host
```

**Small updates by default.** Change one line and players download about that, not the whole game: on Steam, and from your
own web host with `mote publish`. `mote compare old/ new/` tells the size of an update and its causes before
it goes out. [docs/UPDATES.md](docs/UPDATES.md) says how, and what it cannot do.

Keep the clone: the command finds the C# library and builds releases from it. On Linux, building needs the
packages `libasound2-dev`, `libudev-dev` and `pkg-config`.

**Status: young.** Players can play together ([docs/MULTIPLAYER.md](docs/MULTIPLAYER.md)), but not on a
server of its own yet. There is no console port, and no graphical editor by design.
Names and file formats can still change. [docs/PLATFORMS.md](docs/PLATFORMS.md) says what was tried on which
system, [docs/ROADMAP.md](docs/ROADMAP.md) what comes next.

## Where things are

- [docs/ENGINE.md](docs/ENGINE.md): how the engine works. The other pages in `docs/` cover one part each.
- `games/`: Lantern (2D platformer), Relic (3D adventure), Saltmere (town management, in `harbour`).
- `samples/herbarium/`: an interface without a grid.
- `crates/`, `csharp/`: the engine, and the library for scripts.

## Optional: ready-made moves for people

Every human character can play the moves of an animation pack. The engine is made and tested for the **Universal
Animation Library** [1](https://quaternius.itch.io/universal-animation-library) and
[2](https://quaternius.itch.io/universal-animation-library-2) by [Quaternius](https://quaternius.com). They are not in
this repository, and nothing needs them. Get them from the author: a smaller Standard version is free, the complete
ones are paid. Then put the zip into `~/.mote/packs`; [docs/ANIMATION_PACKS.md](docs/ANIMATION_PACKS.md) tells the rest.

## Test

```
scripts/ci/setup-linux.sh       # once, on Ubuntu
scripts/ci/tests.sh all         # everything; `simulation` for the part that runs on every system
```

## Support my cats

If you want to support me and my projects, help me fund tasty anti-allergenic food for my two cats, **Carla-Mittersteig von Starhemberg** and **Rosa-Luxemburg von Starhemberg**. <3 Thank you!

**GitHub Sponsors:** <https://github.com/sponsors/GustafMos> · **Ko-fi:** <https://ko-fi.com/ripscorpy> · **Support page:** <https://fund.scorpy.rip>

## Licence

Everything here may be used under MIT OR Apache-2.0, at your choice where it names two, also in games that you sell.
[THIRD_PARTY.md](THIRD_PARTY.md) lists fonts and libraries by others with their own licences.

The engine is not connected with Godot, Claude or the other programs it works with. Godot's names are used so
that people and models find their way; none of its code is in here.
