# Playing together

Up to eight players, each on their own computer, Windows, macOS and Linux in one game. Every computer runs the whole
game. Only what players want goes over the network: *orders*, small and few, however many units the game has.
Alone, an order runs at once and nothing of this costs anything.

This fits games where many things happen and a player gives orders: strategy, building, simulation, turns. A fast shooter
needs rollback, which does not exist yet ([ROADMAP.md](ROADMAP.md)).

## How it works

The host gathers the orders of all players, gives each a tick (a *beat*) and sends them round. Every computer runs the
same orders in the same beat, so the same thing happens everywhere. That works because the engine computes the same
everywhere: random numbers, physics, crowds and number formats do not depend on the processor.

- **Late, lost, different.** Whoever joins or comes back gets the whole state from the host and goes on from there. Every
  few beats the computers compare fingerprints of each part of the state. If one differs, the log names the part and
  that computer gets the state again.
- **Slow connections.** The host never waits for a guest who falls behind. A computer whose orders have not come yet stands
  still for that tick, but goes on ticking for camera and interface; `Net.Waiting()` says so.
- **Seats.** Each computer has a key, and with it a seat that stays its own, also in saved games.
- **Cheating.** Nobody can send results, only orders, and the connection sets who gave them (`Net.By`). Check in the order
  whether that player may do it. What stays possible: a changed game can show its player things that should be hidden,
  since every computer knows the whole state.

## In a script

```csharp
public partial class Game : Node3D
{
    int _gold = 100;                         // shared: the same on every computer
    [Local] Vector3 _camera;                 // this computer's own

    [Order] void Build(Vector3 at)           // runs on every computer in the same beat
    {
        if (_gold < 10) return;              // checked everywhere, with the same result
        _gold -= 10;
        // Net.By is the seat of the player who gave the order.
    }

    public override void _PhysicsProcess(double delta)
    {
        if (!Net.Waiting()) Simulate(delta); // the shared world
        MoveCamera(delta);                   // goes on, whatever happens
    }

    [Local] void OnClick(Vector3 at) => SendBuild(at);
}
```

| Mark | On | Meaning |
|---|---|---|
| `[Order]` | method | Makes `SendName(...)`, which has it run everywhere in the same beat. Arguments: numbers, texts, enums, vectors, lists of them. |
| `[Order]` | parameter with a function | What is given there runs only in orders. |
| `[Local]` | field, class, method, parameter | Belongs to this computer: camera, interface, sound. Not compared and not sent. |
| `[PerPlayer]` | property, method | Means something else for each player, such as "the chosen units". For orders and local code, not for ticks. |
| `[Cache]` | field, class | Can be worked out again at any time. Not saved, not compared, emptied when a state is loaded. |

The compiler warns when the two sides mix (MOTE121 to MOTE124): shared code that asks something local, local code
that changes something shared, an order sent from shared code, a tick that depends on one player.

A tick may call an order directly, for example to answer a question that nobody answered in time. No player gave that
order: `Net.By` is -1, and whatever falls back to this computer's seat then differs from computer to computer. The check
follows such calls (MOTE124).

Nodes in the group `local`, and all below them, belong to this computer. In the group `local_children` the node itself is
shared and only what is below it is local. A node whose script has to tick while the tree is paused or the game waits
needs `process_mode = "always"`.

### Opening, joining

```csharp
Net.Host("My name");                  // computers in the same network find it
Net.Host("My name", internet: true);  // and anybody who has the code
Net.Search();                         // fills "found" in Net.Link()
Net.Join(code, "My name");
Net.Leave();                          // the game goes on alone from where it is
```

`Net.Link()` tells the state: `state` (`alone`, `opening`, `hosting`, `joining`, `loading`, `playing`, `waiting`), `code`,
`text` (why something failed), `seat`, `players`, `found`. The engine calls these if a script has them:

- `[Order] void _PlayerJoined(int seat, string name)` when somebody has the whole state and plays from now on.
- `[Order] void _PlayerLeft(int seat)` when they are gone. Their seat stays.
- `[Local] void _SharedLoaded()` on one computer, after its state was replaced by the host's. Local lists that hold nodes
  or objects of the shared state have to be emptied here.

If the host loads a saved game, everybody goes along. A guest who loads one leaves the game.

## Rules that keep all computers equal

- Shared code never asks for the mouse, the camera, the screen size, the clock of the computer or `Net.Seat()`.
- A cache whose content depends on *when* it was filled is not a `[Cache]`. It has to be saved like everything else.
- No `await` in shared code: a method that waits is not part of a state that is sent.
- No numbers from the order of a hash of a text or an object; .NET gives others in every run.
- Both computers need the same version of the game, scripts and files included. `Net.Join` says so if they differ, with
  the `version` of both from mote.toml. A release for developers and one for players, made from the same files, play
  together. `cargo run -p mote-runtime --example same_game -- <one> <other>` compares two packs or folders file by file.
- A computer that is too slow for the game slows it for all, evenly, to the speed that it can hold. How much is drawn, the
  size of the window and the sound are up to each computer.

## The connection

A host that is not open over the internet shows a code of seven letters, such as `ydnt-cax`: its address in the network.
Those who search also see the game by itself. Where the network does not pass on what is sent to everybody, the search asks
each address next to its own. A computer has to let the game be reached: Windows asks at the first time, macOS has a
switch under Privacy & Security, Local Network.

Between computers in one network it goes straight. With `internet: true` the players connect with
[iroh](https://github.com/n0-computer/iroh): encrypted, straight where the routers allow it, else over a relay. By default
these are the public relays of the iroh project, which are free and come with no promise. For your own, run `iroh-relay`
and name it:

```toml
[net]
relay = "https://relay.example.org"
```

Another way to connect implements the trait `Wire` in `crates/mote-net` (messages in order, one lane that goes first,
one for large things, and one for voices, which may lose some).

## Voice chat

Players can talk to each other over the connection that the game has already. It is off until a script turns it on, and
nobody is heard until a script says so, which is best while a key is down:

```csharp
[Local] void Talk()                                         // every tick, also in menus
{
    VoiceChat.SetOn(_wantsVoice, bus: "Voices");            // a choice of the player, best kept off at first
    VoiceChat.Talk(Input.IsActionPressed("talk"));          // hold a key ...
    // VoiceChat.Talk(true, onlySound: true);               // ... or always, without the quiet moments
    var v = VoiceChat.State();
    _sign.Visible = (bool)v["talking"];                     // others can hear this player now
}
```

- `State()` also tells who is `speaking`, who has voice chat on (`with`; nobody else hears this player), how loud the
  microphone is (`level`, 0 to 10) and what is wrong with it (`text`, a sentence for the player).
- **Always show a sign while `talking` is true.** Nobody should be heard without knowing it.
- `VoiceChat.SetMute(seat)` and `SetVolume(seat, db)` count on this computer only. The bus sets the volume of all voices.
- `Audio.GetMicrophones()` and `Audio.Microphone` choose the microphone. `VoiceChat.TryMicrophone(true)` listens to it
  without anybody else hearing it, for a settings page; with `hear: true` the player hears how they sound to others.
- The microphone is open only while voice chat is on and somebody else plays along, or while it is being tried. Nothing
  is recorded or kept: what the engine keeps of the last sounds for agents, and films, have no voices of others in them.
- Voices are no part of the shared game and cannot part the computers. They have a thread of their own, so the game
  does not wait for them. Lost packets are made up for, uneven ones are waited for (40 to 300 ms). While the game
  stands still, as during loading, voices do too.
- One voice takes about 65 kbit/s with everything around it. The host passes each voice on to all who listen.
- There is no canceling of echo: with loudspeakers and a microphone that is always open, others hear themselves.
- Not in browsers. On macOS the system asks the player first; `mote export` writes the reason into the app.

To try it with two games on one computer, or without a microphone, name a WAV file with 16 bits: it is heard over and over
in place of the microphone, `MOTE_MICROPHONE=/tmp/voice.wav mote play`.

## Trying it on one computer

Copy the project folder, and give each running game its own key, or both are the same player:

```
MOTE_NET_KEY=/tmp/a.key mote play      # in one folder
MOTE_NET_KEY=/tmp/b.key mote play      # in the other
```

`mote do` and `mote mcp` work the same way without a window, so an agent can play both sides.
