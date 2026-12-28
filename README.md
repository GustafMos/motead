# Mote/AD

**M**achine-**O**perated **T**oolkit & **E**ngine for **A**gentic **D**evelopment

Motead is a game engine built for AI agents. An agent can look at a running game, play it, change it and test it
through text commands. Rust core, C# scripts, HTML and CSS for interfaces, and Godot's names for nodes,
properties and signals. The command and the files are called `mote` for short, and so is the engine in its documents.

![Four scenes: a platformer in the dark, a 3D island with mirrors and light, a harbour town seen from above, and an interface with cards and pots](docs/games.jpg)
*Lantern, Relic, Saltmere and Herbarium, all in this repository.*

## First steps

You need [Rust](https://rustup.rs), the [.NET 10 SDK](https://dotnet.microsoft.com/download) for scripts, Git, and a C compiler:

- **Windows**, in PowerShell or the Terminal. Open a new window afterwards, so that it finds the programs.
  ```
  winget install Git.Git
  winget install Rustlang.Rustup
  winget install Microsoft.DotNet.SDK.10
  winget install Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
  ```
- **macOS**: `xcode-select --install`, Rust from [rustup.rs](https://rustup.rs), and `brew install --cask dotnet-sdk`.
- **Ubuntu 24.04**: Rust from [rustup.rs](https://rustup.rs), and
  `sudo apt install git build-essential pkg-config libasound2-dev libudev-dev dotnet-sdk-10.0`.

Then, one line after the other:

```
git clone https://github.com/GustafMos/motead.git
cd motead
cargo install --locked --profile quick --path crates/mote-cli
mote doctor
```

The third line compiles the engine: five to ten minutes on a computer with four cores, and 4 GB with Rust itself. `mote doctor` says what is
still missing. Keep the folder: the command finds the C# library there and builds releases from it.

Now play one of the games, or start your own:

```
cd games/lantern
mote play
```
```
cd ../../..
mote new my-game --template 2d
cd my-game
mote play
```

There are the templates `2d`, `3d`, `ui` and `empty`. `mote export host` makes a release for your system, and
`mote export web` one for browsers, after `rustup target add wasm32-unknown-unknown`; `--serve` shows it on your computer. The first release of
each kind compiles the engine again, for about five minutes.

## Working with an agent

There is no graphical editor, by design. A new game has a `.mcp.json` and a `CLAUDE.md`, so start `claude` in its folder and say
what you want. Any other agent that speaks MCP can use the same tools, and every one of them works in a shell too.

- **The agent plays by itself**, without a window: it steps through time, looks at what is there, takes pictures, goes
  back and tries again. Try it yourself: `mote do step "right 60; jump 4"`, then `mote shot`. All commands: [docs/AGENT_TOOLS.md](docs/AGENT_TOOLS.md).
- **You talk while you play**: in `mote play`, press F1 and write what you would like to be different. Claude changes the game
  while it runs and keeps notes about the test. This needs [Claude Code](https://claude.com/claude-code), signed in. [docs/PLAYTEST.md](docs/PLAYTEST.md)
- `mote play --record` writes a test down: every action, the player's voice, pictures at random moments and answers at
  the end, with a short summary for agents.
- **You change things by hand**: press F6 in `mote play`, then click, drag and paint. It is written into the scene files at
  once. [docs/SCENE_EDIT.md](docs/SCENE_EDIT.md)
- **RSMPS** makes shaders, textures and models for a game. [docs/OTHER_PROGRAMS.md](docs/OTHER_PROGRAMS.md)

**Small updates by default.** Change one text and players download a small part, not the whole game. Releases are laid out
for the way Steam compares them, and `mote publish` does the same for your own web host. `mote compare old/ new/` tells the
size of an update and its causes before it goes out. [docs/UPDATES.md](docs/UPDATES.md) says how, and what it cannot do.

**Status: young.** Players can play together ([docs/MULTIPLAYER.md](docs/MULTIPLAYER.md)), but not on a
server of its own yet. There is no console port.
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
