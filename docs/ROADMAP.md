# Roadmap

Works: see the pages linked in [ENGINE.md](ENGINE.md) and [PLATFORMS.md](PLATFORMS.md).

Next, in this order unless a game needs something sooner:
1. Playing together on a server of its own: `mote-server` runs games without a picture, but only a player can host
   so far ([MULTIPLAYER.md](MULTIPLAYER.md)). Then players could receive only what they may see.
2. Rollback for fast games. Exact snapshots and replays are the base for it and exist.
3. Destruction in 2D and 3D, on the collision shapes that can already change while the game runs.
4. A console port, once there is access to a licensed development kit.

Built, but never tried with the real thing: Steam ([STEAM.md](STEAM.md)), which needs an account and Valve's library.

Known gaps: positions are 32-bit, so one physics world should stay within 10 km of its origin; one sun
casts shadows; a C# method that waits with `await` is not part of a snapshot; no Opus audio.
