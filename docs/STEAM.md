# Steam

A game can have achievements, stats, leaderboards, the overlay, invitations, lobbies, saved games in Steam's cloud,
and connections between players over Steam's network. All of it is optional: the same game builds and
runs without Steam, on every system.

## Setting it up

1. Valve gives its library only to developers, who may pass it on only with their game. So it is not in
   this repository. Download the Steamworks SDK from [partner.steamgames.com](https://partner.steamgames.com)
   and put the zip, as it is, into `~/.mote/steam` (Windows: `%USERPROFILE%\.mote\steam`).
   `STEAMWORKS_SDK` can name another folder.
2. Name the game in `mote.toml`:

   ```toml
   [steam]
   app_id = 480                  # the number of your game; 480 is Valve's example, for trying things
   stats = ["kills", "metres"]   # stats of the partner site that scripts use
   ```
3. Start Steam, sign in, and run `mote steam`. It tells whether the connection works, compares the achievements and
   stats in scripts with those at Steam, and prints what to enter for the cloud.

`mote play` then connects by itself, and `mote export` puts the library beside the program. When something is
missing, the game goes on without Steam and the log says why.

## In scripts

```csharp
public override void _PhysicsProcess(double delta)
{
    if (enemiesLeft == 0) Steam.Unlock("ACH_VALLEY");       // again does nothing
    foreach (var e in Steam.Events())
        if (e["event"].AsString() == "join") Steam.JoinLobby(e["lobby"].AsString());
}
```

`mote api topic=steam` lists every function. Good to know:

- **No game needs to ask whether Steam is there.** Without it `Steam.IsOn()` is false, questions are answered with
  nothing, and orders do nothing.
- **Answers that take time are events.** Read `Steam.Events()` in `_PhysicsProcess`: each stays for one tick.
  What failed has `error`.
- **The player is known from the first `_Ready` on**, so a game can take its language from `Steam.Language()` there.
- **Ids are texts.** They do not fit into C#'s `int`.
- **Achievements are stored at once**, stats once a minute, with the next achievement and at the end.
- **Pause when `Steam.OverlayOpen()`** in games for one player.
- Going back in time or loading a saved game takes no achievement away. What the game knows of Steam is brought up to
  date in the next tick.
- What the game knows of Steam is part of its state: the player's name and id stand in recordings and saved
  games. Think of that before you publish one. Games that compare their state between players must leave
  the module `steam` out.

## Testing without Steam

Everything from Steam reaches the game as input, so a `.test` file or `mote do` can play Steam:

```text
test "the last enemy gives the achievement"
play steam {"name": "Ada", "achievements": {"ACH_VALLEY": false}}
call Game.DefeatAll()
play wait 2
expect steam.is_unlocked("ACH_VALLEY")

test "an invitation leads into the lobby"
play steam {"name": "Ada"}; steam join {"lobby": "7"}
play steam {"lobby": {"id": "7", "owner": "1", "limit": 4, "data": {}, "members": []}}; steam lobby {"lobby": "7"}
expect steam.lobby().id == "7"
```

What the first form names stays until it changes, and what the second names is seen for one tick. A
recording of a game with Steam contains both and so plays on computers without it.

## Saved games in the cloud

Steam's Auto-Cloud copies a folder before the game starts and after it ends. This needs no code. `mote steam` prints
the entries for **Steam Cloud** on the partner site, with the folder of your game: `WinAppDataLocal`, `<id>/saves`, all
systems, and one override each for macOS (`MacAppSupport`) and Linux (`LinuxXdgDataHome`).

- Choose the final `id` in `mote.toml` first, because it names the folder.
- Try it before the release: open `steam://open/console` and enter `testappcloudpaths <app_id>`.
- People who share one computer and its user account, each with their own Steam account, share the saved
  games too.

## Playing together

`Steam.OpenLobby(4)` opens a lobby, `Steam.Invite()` shows the list of friends. Who accepts, or chooses Join Game in
Steam, gets the event `join`, also when Steam has to start the game for that. `Steam.Lobby()` has the members and
the texts of `Steam.SetLobbyData`. `Steam.FindLobbies` finds public lobbies.

A game shared with `Net.Host(name, internet: true)` is open to Steam friends too: it opens a lobby, or takes the one the
player owns, next to the ways that work without Steam. The friend joins with the `code` of the event:

```csharp
foreach (var e in Steam.Events().Select(e => e.AsDictionary()))
    if (e["event"].AsString() == "join") Net.Join(e["code"].AsString(), Steam.UserName());
```

Only members of the lobby get in, and Steam has proved who each of them is. It finds the way through routers and does
not show addresses. A player who comes through Steam once and with a code the next time counts as somebody else, so stay
with one way in a game that remembers its players. `Steam` tells every player something else: read it only in
`[Local]` methods, see [MULTIPLAYER.md](MULTIPLAYER.md).

## Releases

- A release that somebody starts past Steam ends and lets Steam start it, so that the overlay and the account are there.
  `relaunch = false` in `[steam]` switches that off, for a version that is sold elsewhere too.
- Upload the folder that `mote export` made with SteamPipe, one depot for each system. Steam sends only what changed, and
  `mote compare` shows how much that is, see [UPDATES.md](UPDATES.md). The program in it is what
  the launch option on the partner site names.
- On Linux choose the runtime that the partner site recommends. The program needs a C library as new as that of the
  computer it was built on.
- On macOS the library lies in the app and is signed with it. Steam's overlay there needs the entitlements that
  Valve's documentation names.
- Valve asks at the release which content was made with AI.

## What was tried

The tests run against a stand-in for Steam's library, `crates/mote-steam/tests/pretend`, which was written after the
public documentation and has nothing of Valve's. With it, achievements, stats, scores, lobbies, and three players on the
network work, in development and in a release.

**Not tried yet:** Valve's own library, because that needs a Steam account. That is the overlay, real lobbies and
connections, the cloud, and the start through Steam. The first run with the real one should be `mote steam` with
`app_id = 480`. macOS and a Steam Deck have not been tried either.
