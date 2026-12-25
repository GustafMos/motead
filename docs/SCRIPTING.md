# Scripting in C#

Scripts are C# classes that derive from a node type, as in Godot 4. The names are Godot's in
PascalCase. This page lists what is particular to Mote; for node properties, methods and signals read
`csharp/Mote.Sdk/Generated/Nodes.cs`, for the rest `csharp/Mote.Sdk/*.cs`.

```csharp
/// <summary>What the player controls.</summary>       // shown by tools
public partial class Player : CharacterBody2D           // must be `partial`
{
    [Signal] public delegate void DiedEventHandler(int score);
    [Export(Min = 0, Max = 1000)] public float Speed = 200;
    [Export] public PackedScene? Bullet;
    [Export] public Node2D? Target;                     // the scene gives a path
    int _score;                                         // saved like every field

    public override void _Ready() => GetNode<Timer>("Reload").Timeout += OnReload;

    public override void _PhysicsProcess(double delta)
    {
        Velocity = Input.GetVector("left", "right", "up", "down") * Speed;
        MoveAndSlide();
        if (Physics2D.Raycast(GlobalPosition, Target!.GlobalPosition, exclude: [this]) is { } hit) GD.Print(hit.Collider);
    }
    void OnReload()
    {
        var b = Bullet!.Instantiate<Node2D>();
        b.Position = Position;
        GetParent().AddChild(b);
    }
    public void Hit() { EmitSignalDied(_score); QueueFree(); }
}
```

```
[CharacterBody2D] Player
  script = "Player"
  speed = 250                      # exports are snake_case in scenes, any spelling is accepted
  bullet = "bullet.scene"
  target = "../Enemy"
  on died -> ../Hud.OnPlayerDied   # signals are snake_case, script methods keep their C# name
  [Timer] Reload
    autostart = true
```

Scripts lie anywhere in the project folder; the file name does not matter, the class name does and
must be unique. `Game.csproj` is created from `csharp/template` and may be edited (packages,
settings). `.mote/` holds everything that is built and is not committed.

## Differences from Godot

| Godot | Mote |
|---|---|
| `_Process` runs per frame | `_Process` runs once per tick like `_PhysicsProcess`, after physics. The engine smooths the picture between ticks. |
| `GD.Load<Texture2D>(...)` | Assign paths: `sprite.Texture = "art/hero.png"`. `GD.Load` is for `PackedScene`; `GD.LoadText`, `GD.LoadJson` for data. `res://` is optional. |
| `CreateTween()` | `Tween("position", target, 0.3, Ease.OutBack)`, optionally with a delay and a signal to emit at the end. `StopTweens()`. |
| `_UnhandledInput`, `_GuiInput` | `_Input` only; it gets what the UI left over (see Input in UI_CSS.md). The UI itself reports `clicked`, `pressed`, `dragged` and more as signals. Prefer asking `Input` for actions. |
| `await ToSignal(GetTree().CreateTimer(1), "timeout")` | Works; `await Seconds(1)` and `await NextTick()` are shorter. |
| `GetWorld2D().DirectSpaceState` | `Physics2D.*` and `Physics3D.*`. |
| Autoload | A node under `GetTree().Root` in the group `persistent` survives scene changes. |
| Lists such as `Groups`, `Points`, `Meta` | Reading gives a copy; assign it again after changing it. |
| Shapes, materials, animations are resource objects | They are `Variant`: a path, or a `Dictionary<string, Variant>` as in scene files. |
| `Mathf.Sin` equals `Math.Sin` | `Mathf` gives the same bits on every system; `Math.Sin` does not. |

`using Godot;` is accepted and does nothing.

A node made with `new Timer()` or `scene.Instantiate()` is outside the tree until `AddChild`, and its
callbacks run then. A constructor and field initialisers must not use other nodes.

## State: why everything is saved

Rewind, replays, saved games and hot reload store **all fields of all scripts**, private and static
ones included, without any code of yours. Accepted: numbers, `bool`, `string`, enums, vectors and
other SDK value types, tuples, `Variant`, `PackedScene`, nodes, your own classes, structs, records and
interfaces, `List`, arrays, `Dictionary`, `HashSet`, `SortedSet`, `SortedDictionary`, `Queue`, `Stack`,
nullables, in any nesting. Shared and circular references stay so. Other types give warning MOTE010;
`[NotSaved]` silences it for caches that the script can make again. Games for several players use `[Cache]` for them, see
[MULTIPLAYER.md](MULTIPLAYER.md).

Two runs with the same input must give the same game, so take random numbers from `GD` and time from
`delta`, `Seconds` or a `Timer`. The compiler warns about the .NET calls that break this. For random loot there is
`Loot.Roll`, see [LOOT.md](LOOT.md).

### Saved games

```csharp
Save.Write("slot1", "At the gate", new() { ["gold"] = Gold });   // the whole running game
Save.Load("slot1");                                             // at the end of this tick
foreach (var s in Save.List()) { ... }                          // newest first; slot, title, data, scene, seconds, date
UserData.Set("volume", 0.5);                                    // options, unlocks: outside of saved games
Input.Rebind("jump", "key:J", "pad:south");                     // kept in the user data as well
```

A saved game holds every node, every script field, physics and sounds, and nothing has to be written for
that. With `[save] autosave = 60` in `mote.toml` the engine itself saves every 60 seconds of play and when
the player leaves, into the slot `auto`; `exclude = ["menu.scene"]` names scenes that are not worth it.

Saved games survive updates of the game. Nodes, properties and fields are found by name. What a new version
changed in the scenes is applied when an old game is loaded: new nodes appear, removed ones go, and changed
values take effect unless the game had changed them itself. New fields start with their initial value. A field
that got a new name or type starts again, also a list or dictionary whose items have another type now; to convert something, give a script this method, which runs after
loading: `public void _SaveLoaded(string version)`, with the version in `mote.toml` that wrote the file.

Files are written in the background, checked when read, and the one before is kept and used when the newest is
damaged. They are in the player's data folder, in browsers in IndexedDB, and during development in
`.mote/saves`. Tests and recordings keep them in memory. The agent's `time` tool has `op=saves`.

### `await` and lambdas

The rest of an `async` method cannot be written into a snapshot. Therefore:

- `After(0.5, OnDone)` with a named method is saved completely. So are `Timer` nodes and state fields.
  Use one of them for game logic that has to survive.
- A pending `await` survives a rewind only if it has not continued since the snapshot. Otherwise the
  code after it does not run, and a warning names the method and line. After hot reload and in loaded
  games it is always lost. Use `await` for effects and short sequences.
  Tools can call `CSharpHost::waiting()` to see pending ones, and rewind to an earlier snapshot
  without any and replay the input from there; that is exact.
- A lambda as a signal handler survives rewind, but not hot reload and loaded games (MOTE110).
  Named methods survive all three.

## Errors

An exception ends the callback it happened in, not the game: the log gets
`NullReferenceException in Player._Process (Player.cs:33): ...` with the node path, repeated ones are
folded, and the node keeps running. Small methods can be inlined, and then the line is that of the caller.

| Id | Meaning |
|---|---|
| MOTE001 | script class is not `partial` |
| MOTE002 | two script classes with one name |
| MOTE003, 004 | generic script class; no constructor without parameters |
| MOTE005 | field or property that cannot be exported |
| MOTE006, 007 | signal delegate not called `...EventHandler`; parameter type that cannot cross |
| MOTE010, 011 | field that snapshots cannot hold; private member of a class that must be `partial` |
| MOTE012 | C# `event` instead of a signal |
| MOTE101 – 104 | random numbers, real clock, threads, real-time delay |
| MOTE105, 106 | `HashCode`/`string.GetHashCode`; `Math.Sin` and friends |
| MOTE107, 108 | `Console`; `System.IO.File` |
| MOTE110 | signal handler without a name |

## Numbers of your own in test versions

F7 shows the speed of `mote play` and of releases made with `--dev` or `--test`, F8 writes a report ([MEASURING.md](MEASURING.md)). The method
`public string GetDebugText()` in the script of the main scene's first node adds lines `name: value`. It must only read.

## Hot reload

`start_build` compiles in the background; `CSharpHost::reload` swaps the code between two ticks. If
the code does not compile, the old code keeps running and the diagnostics have file, line, column, id
and text. Fields are carried over by name. A field that still had its old initial value takes the new
one, so changed defaults take effect; new exports get their value from the scene. `_Ready` does not run
again, except on nodes whose class was missing before.

## Where scripts run

| | Host | Build |
|---|---|---|
| Development | `CoreClr`: .NET inside the engine process | `project::build` |
| Desktop release | `NativeLibrary`: machine code, no .NET needed | `project::publish_native(root, rid, false)` on the target system |
| Consoles | `StaticBridge` (feature `static`): the same as a static library | `publish_native(root, rid, true)`, with the runtime libraries of the vendor's .NET |
| Browser | `BrowserBridge` with `csharp/web/mote-script.js` | `project::publish_web(root, aot)` |

All need the .NET 10 SDK to build; the browser with `aot` also `dotnet workload install wasm-tools`. The
same `Game.csproj` serves all, by the property `MoteTarget` (empty, `native`, `web`). In releases and
browsers there is no reflection, so avoid packages that need it.

Speed on one 2020s core: 20 million property reads and 9 million writes per second on the desktop, 2
million of each in a browser with AOT, 1 million without. A tick in which 1000 scripts each turn their
node costs 0.2 ms on the desktop and 1.2 ms in a browser with AOT.

## Working on the binding

One function each way carries everything; `crates/mote-script/src/ops.rs` lists the operations.
After changing `nodes.rs`, `ops.rs` or a `GlobalDef`, run
`cargo run -p mote-script --example generate_csharp`; a test fails until then. The SDK is compiled on
demand into `csharp/.build`. To read the code that is generated for a game:
`dotnet build -p:EmitCompilerGeneratedFiles=true`, then see `.mote/obj/dev`.
