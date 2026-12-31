# Speed and errors in test versions

A test version shows how fast it runs and what goes wrong. These are test versions:

| Version | At the start | Files go into |
|---|---|---|
| `mote play` | nothing shown | `.mote/` of the project |
| `mote export <target> --dev` | small counter | the folder that `MOTE_KEEP` names, else `kept` beside the saved games |
| `mote export <target> --test` | small counter | the same |

A release without `--dev` and `--test` has none of this: no keys, no files, no measuring. `--test` is for testers. It is otherwise the
release for players, without the tools of `--dev`, and the two can play together. Web pages have no such view.

**F7** steps through nothing, the small counter and the full view, and the choice is remembered. **F8** writes a report. **F9**
compares ways of drawing. A game that binds
one of these keys in `mote.toml` keeps it.

- **Small**: pictures a second, and the longest single picture of the last five seconds. That one is felt as a stutter
  even when the average is good.
- **Full**: a bar for each of the last 170 pictures, with lines at 60 and 30 a second; what one picture takes and where the time goes;
  what limits the speed; level of the picture (`Engine.Detail`), size, triangles, memory; graphics card and
  driver; in a shared game the delay of each player and whether the computers still have the same game.
- **Errors** of scripts, scenes and the engine appear for some seconds, also with the counter off, with how often they came.
  The small counter keeps their number.

Notes, marks and pictures of a playtest, reports, `mote shot` and films never contain the view.

## Files

Nothing is sent anywhere. Whoever tests gives the files to the developers.

- `measured/<date>.csv`, one for each session longer than ten seconds: a line every ten seconds, for any spreadsheet. Lines with `#` say
  what the computer is, what caused each picture above 50 ms that took twice as long as usual, which errors came, and at the end the whole session in one line.
  The newest 60 stay. `pixels_3d` is the size of the 3D picture, which may differ from the window, and `tools_ms` what the test version
  itself took, such as its recording.
- `reports/<date>/`: `picture.png` without any tool, `report.txt` with all numbers, the errors and the end of the log,
  and `report.save`, a saved game of that moment. Put it into the folder of saved games to load it as the slot `report`; in a project that is
  `.mote/saves/`.

- `compared/<date>/`, from F9: `compared.txt` and a picture of each way.

## Comparing ways of drawing

F9 draws the present moment for about ten seconds in four ways by turns: as usual, in patches, with lighter depths, and both
([RENDERING.md](RENDERING.md), "A trial: patches"). The game stands still meanwhile, and then the middle time of each way is
on the screen. The window is left out, so a screen with 60 pictures a second does not hide a difference, and pictures and processor
work follow each other instead of overlapping: the times are longer than those of play, but fair to each other. Plug a portable
computer in, and compare the same place at the same `Engine.Detail`.

In a shared game the others wait for this computer meanwhile.

## What the game adds

The first node of the main scene, and each autoload, can have a method `GetDebugText`. Its lines `name: value` stand at the end of the full view, in
reports and in the column `game_says` of the table:

```csharp
/// <summary>For the view of test versions.</summary>
[Local] public string GetDebugText() => $"Enemies: {_enemies.Count}\nPlace: {Player.Position}";
```

It is called twice a second while the full view is open, every ten seconds for the table, and for a report. In a shared game it runs on one
computer only. So it must only read: no changes, and no random numbers from `GD`.

## What the times mean

- **Game**: all ticks since the last picture, on the processor, with their largest parts. `scripts` contains what they ask of the
  engine. The others are the engine's modules.
- **Preparing it**: the processor collects what is to be drawn, interface included.
- **Waiting**: the processor stands still until the window takes the picture. With vsync that is most of the time on a fast
  computer.
- **Graphics card**: from its own clock, some pictures late. It works beside the processor, so its time is not added to the others.
  Vulkan and DirectX 12 have such a clock; Apple's processors do not offer it in the way that is needed, and there it says so. When
  more than half of a picture is waiting there, the card is named as what limits the speed, "as it seems".
- **Test tools**: what only a test version does between two pictures. A player's release is that much faster.

The rest of a picture is the window system and the tools. The code is in `crates/mote-player/src/gauge/`; `World::meter` and
`Renderer::clock` do the measuring and cost nothing while they are off.
