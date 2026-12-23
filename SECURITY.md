# Security

Please report a weakness privately: on GitHub under **Security**, **Report a vulnerability**. Do not open an issue for it.

What to know when you use the engine:

- C# scripts of a game are ordinary programs with all rights of the person who runs them. Open only projects you trust.
- `mote play` and `mote do` listen on 127.0.0.1 for commands. They want the secret from `.mote/live.json`, and refuse
  requests from web pages. Who can read that file can control the game.
- The chat in the game starts the `claude` program with your own login. It may change files of the project, and has no
  shell and no web.
- There is no networking for games yet.
