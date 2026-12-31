# Platforms and releases

What runs where, how to make a release, and what a console port consists of. "Checked" means that a
test plays the sample games there and compares fingerprints of the game's state with the project.

| Target | State | Graphics | Scripts |
|---|---|---|---|
| Linux x64 | Checked here on X11 with a software renderer. Wayland and arm64 should work, not tried. | Vulkan, OpenGL | NativeAOT library |
| Web | Checked here in Chromium, with WebGL2 and with WebGPU. Firefox and Safari not tried. | WebGPU, else WebGL2 | .NET's wasm runtime |
| Windows x64 | Checked by the CI job `windows` on real Windows with a software renderer, with scripts. Also here under Wine (Vulkan; Direct3D 12 does not work there). No real graphics card tried. | Direct3D 12, Vulkan, OpenGL | NativeAOT library; .NET's runtime when exported from another system |
| macOS 12+ | Checked by the CI job `macos` in `.github/workflows/tests.yml` on macOS 15, with scripts. | Metal | NativeAOT library |
| Consoles | No port exists. See below for what one needs and what can be checked today. | | NativeAOT, static |
| Android, iOS | Not supported as apps. The web release takes touch input. | | |

## Making a release

```text
mote export web                 → dist/web: upload the folder to any static host, also in a sub-path
mote export web --serve         and shows it to the browsers of this computer, which do not run it from the disk
mote export host --archive      → dist/linux and dist/<name>-<version>-linux.tar.gz
mote export host --verify       also starts it and compares it with the project
mote export --ci                writes .github/workflows/release.yml: all four targets on GitHub's computers
mote export --check-console     see "Consoles"
```

`mote export --help` lists the options. `mote check` must find no errors, or the export stops (`--force`). A release holds a player without agent server, hot reload and
playtest (`mote-game`, or the page; `--dev` is the exception, see [PLAYTEST.md](PLAYTEST.md)), all project files in `game.pack`, and the compiled scripts.
`--test` makes one for testers that shows its speed and errors ([MEASURING.md](MEASURING.md)). Script sources, notes, tests and working files (`.cs .md .test .psd .blend` and similar) stay out;
`[export] exclude = ["art/raw/*"]` in `mote.toml` leaves out more, and the report names large files that
nothing seems to use. `window.icon` (square PNG) becomes the icon of window, program and page.

```text
Linux, Windows                macOS                             Web
  Coin-Run(.exe)                Coin-Run.app/Contents/            index.html page.js sound.js
  game.pack                       MacOS/Coin-Run                  mote_player.js mote_player_bg.wasm
  scripts.so / .dll               Resources/game.pack icon.icns   mote-script.js _framework/   (scripts)
  icon.png (Linux)                Frameworks/scripts.dylib        game.pack icon.png
```

Releases above 256 MB have more packs, `game-<folder>.pack`, beside `game.pack`; on the web from 8 MB on. How releases are laid
out so that updates stay small, and how to see their size: [UPDATES.md](UPDATES.md).

Every release also has `licenses.txt` beside the program, which many licences ask for. It names all packages of
the player with their licences and sources, the fonts, .NET when there are scripts, the animation packs in the
release, and the text of every file of the project that is called `LICENSE…` or `CREDITS…`, so put such a file
next to pictures and sounds by others. Show their makers in the game too where the licence wants it.
`scripts/licenses.py` renews the part of the engine after a change of its packages.

**What needs what.** Scripts are compiled by .NET's NativeAOT, which works only for the system it runs
on. So a game with scripts is exported for macOS on macOS, and best for Windows on Windows; `--ci` does this
without owning the computers. From Linux to Windows (`rustup target add x86_64-pc-windows-gnu`, package
`mingw-w64`) the scripts go as .NET assemblies with machine code inside, in `scripts/`, and .NET's runtime for
Windows, from NuGet, in `dotnet/`. That adds about 70 MB, 30 compressed; players install nothing, and the game
plays the same. With `--scripts <library>` from a build on Windows neither is needed. The
macOS player links Apple's frameworks and can only be built on a Mac. The web can be exported anywhere
(`rustup target add wasm32-unknown-unknown`; `wasm-opt` 120 or later, from
binaryen's releases, makes it a quarter smaller; scripts with `--aot`
need `dotnet workload install wasm-tools`). Players come from the folder `players` next to `mote` or
`MOTE_PLAYERS` (`linux/mote-game`, `web/`, ...), or are built from the engine's source.

**Signing** is left to you and named in the report. Windows warns about unsigned downloads. macOS refuses
them until the user allows the app in System Settings; the export signs for local use only. For others:
`codesign --options runtime --sign "Developer ID ..."`, then `notarytool`; .NET libraries need the
entitlement `com.apple.security.cs.disable-library-validation` unless signed by the same team.
A Linux program needs a C library at least as new as that of the computer that built it; the workflow uses
the oldest Ubuntu for that reason. It also needs `libasound2`, `libudev` and, on X11, `libxkbcommon-x11-0`, which desktops have.

## Playing in a window

Fixed ticks at `tick_rate`; frames in between are interpolated. After a pause of more than 0.25 s the
game goes on where it was, and when ticks take longer than they last it slows down instead of falling
behind. F11 and Alt+Enter switch full screen, and so does a game with `Engine.SwitchFullscreen()`; the next
start remembers it. The class `Display` has the rest of a settings page: `Screens()`, `SetScreen(name)`, `SetFullscreen(on)`,
`SetVsync(on)` and `SetMaxFps(limit)`, all kept by the player in `window.txt` beside the user data. When the chosen screen
is unplugged the window opens on another one, and the choice stays. `fullscreen = true` under `[window]` begins with it, and
`max_fps = 60` with a limit, 0 for none: a fast screen of 120 Hz otherwise makes a computer draw, and heat, twice as much. While a
laptop runs on its battery there are at most 30 pictures a second and 3D is drawn at least two levels lower, unless the player
switches that off with `SetBatterySaver(false)`; `OnBattery()` tells. A game that is paused under a menu can call
`SetStill(true)`: the 3D picture behind is then kept and only the interface drawn, until it goes on or the camera moves. A window opens at the design size,
enlarged by whole steps for pixel art. Losing the focus releases all keys; a minimised game goes on without drawing.

`title` under `[window]` names a build apart from the others, such as `title = "My Game v2"`: the window, the program's
details on Windows and the app on macOS show it. Saved games and playing together keep going by `name`.

After a crash there are `crash-<time>-<n>.txt` (message, last log lines, stack) and `crash-<time>-<n>.replay.json`,
which plays the session up to that moment, in `<project>/.mote/crashes` or for releases in
`%LOCALAPPDATA%\<id>\crashes`, `~/Library/Application Support/<id>/crashes`, `~/.local/share/<id>/crashes`.

### While a game loads

A game that is loading and gives no picture for 0.6 seconds is hidden behind its loading screen until it is quick again.
That happens at the start, when a scene changes and when a saved game is read; call `Engine.ExpectLoad()` before anything
else that makes the player wait, such as a new world or a long way across a great land. Behind it
the files of all models and meshes in the scene are read on every core of the processor, and the bodies that crowds wear;
it goes only when all are there. A slow picture in play that nothing
announced gets no screen. The screen is an ordinary scene, `loading.scene` in the project, or a plain line without one, and it runs on a thread of its own, so it keeps moving whatever the game does. It has no scripts.
The `data` of its `UILayer`s is filled in: `done` and `all` count steps where the engine knows them (otherwise `all` is 0),
`part` is the same in percent, `seconds` since it came, and `note` is one text after the other from the layer's own list `notes`:

```text
[Node] Loading
  [UILayer] Page
    document = "ui/loading.html"
    data = {"done": 0, "all": 0, "part": 0, "seconds": 0, "note": "", "notes": ["Noise carries further at night."]}
```

Before play, shaders are compiled on all processor cores, so that they do not stop the game when something is first seen.
One that nobody noted is compiled beside the game: until it is there its things have the engine's plain shading, and
see-through ones such as mist or water are left out. Which
ones a game needs is noted while it is played, in `shaders.json` beside the player's saved games. Copy that file into the
project after playing through it, and new players have it from the first start. Recordings and tests have neither of the two.
Without a graphics card, the example `drive` of `mote-runtime` does the same: play to what matters, `shot` it, then `shaders
shaders.json` adds what was drawn to that list.

## Web

Needs no special headers: sound is mixed in the page and sent to an AudioWorklet, so there is no shared
memory. `.wasm` should be served as `application/wasm`, and compressed; most hosts do both. Addresses
carry a build number, so updates do not mix with cached files. Limits that come from browsers: sound
starts with the first key or click; the mouse can only be captured after a click; on iPhones the
keyboard may need a second tap on a text field; sound on pages without https uses an older interface.
A hidden tab stands still.

Trackpads: scrolling reaches `_Input` as `InputEventMouseWheel`, and pinching as whole wheel steps. On macOS,
while `Input.IsKeyPressed("Trackpad")` is true the wheel came from two fingers, so a game can move its view with it
instead of zooming. A mouse that scrolls in pixels, like Apple's, counts as a trackpad.

Phones: fingers reach `_Input` as `InputEventScreenTouch`, unless the interface takes them. With
`[window] stretch = "expand"` and `min_scale = 0.85`, text and buttons keep a readable size and the screen shows a
smaller part of the design; `@media (max-width: ...)` lays the interface out for it. The page draws 3D
with less detail there, and recovers when the phone takes the graphics away.
Tried in Chromium's phone emulation, not on a real phone.

Size: a small game with scripts is 15 MB in the folder, and 6.1 MB as a visitor downloads it with gzip:
4.9 MB the engine, 1.2 MB scripts with .NET, plus the game's own files.

`mote export web --dev` keeps `window.mote`: `await mote.call("tree", {})` runs any agent command in the
page, `await mote.screenshot()` returns the picture. `--talk` lets the owner of a claude.ai page talk to Claude while
playing, see `PLAYTEST.md`.

## Consoles

Nobody can ship for a console without a licence, the maker's development kit and its confidential
documentation. Mote has no console port, and none was tried. The engine is built so that a port replaces
few things, and the rules that all makers share can be checked today.

`mote export --check-console` looks for what would stop a port:

- every action has a gamepad binding, and in every interface the directional buttons reach every control;
- scripts compile to a static library, and use no threads, files or system clock;
- the game runs with these scripts linked in and the pack inside the program, opening no file of the game, played with
  the gamepad alone, and in the same states as the project (this part runs on Linux);
- memory of that run, and whether it keeps growing.

What a port has to supply:

| Part | What to do | Where it connects |
|---|---|---|
| Rust target | A target specification and `std` for the console's C library. Some makers' developers share theirs; Rust itself has only tier 3 targets with `std` in part. | toolchain |
| Graphics | The largest part. wgpu has no console backend in public. Either a backend for `wgpu-hal`, or a port of `mote-render`: about 5200 lines, WebGL2 feature level, no compute or storage buffers, WGSL shaders translated by naga offline. | `Renderer::new_for_surface` |
| Scripts | The vendor's or a partner's .NET with NativeAOT for the console; `project::publish_native(root, rid, true)`, linked into the program. | `mote_script::StaticBridge` |
| Sound | Call the mixer from the console's audio callback or thread. | `Audio::attach_output`, `Audio::render` |
| Input | Turn pad state into events; `PadState` does the bookkeeping. | `Play::input` |
| Storage | The pack is read once at the start. Saved games do not exist in the engine yet. | `Game::from_pack` |
| Text input | Open the console's keyboard when `Play::wants_text()`, send `InputEvent::Text`. | `Play::input` |
| Program frame | Suspend, resume, quit, user accounts, and the maker's certification rules. | the port's `main` |

There is no platform trait to implement, because the calls go the other way: a port is a `main` that owns the
devices and calls `Play::input` and `Play::frame(seconds, draw)`. `crates/mote-player/src/desktop.rs` and
`web.rs` are two such programs, `bin/console.rs` a third without window.

## Same simulation everywhere

Two computers with the same project, seed and input reach the same state, bit by bit; replays,
playing together ([MULTIPLAYER.md](MULTIPLAYER.md)) and one day rollback rest on that. It is checked between CoreCLR, NativeAOT and browser scripts, and by CI
between Linux, Windows and macOS (`scripts/ci/compare.py`). One exception: with `stretch = "expand"` the
layout of the interface depends on the size of the window, which is not part of a recording.

## CI of the engine

`.github/workflows/tests.yml` runs for every pull request and on `main`. On a Linux
computer `scripts/ci/here.sh` does nearly the same: all tests, the Linux, web and Windows releases, and
Windows programs under Wine. It writes `target/here/report.md` for the pull request, with what it does not
cover. All steps are
scripts in `scripts/ci` that also run on an ordinary computer: `setup-linux.sh`, `tests.sh`, `samples.sh`,
`compare.py`. Windows and macOS only run the tests of the simulation and the sample games.
