# Agent tasks

Small fixed tasks to see whether a change to the engine makes an agent's work shorter. Each task is given to a fresh
agent in its own copy of a game, and judged by a check that the agent does not see.

| task | what the agent is told |
|---|---|
| `ledge` | Players say they cannot get from the first ledge to the second one. Find out why, fix it, and make sure it works. |
| `twice` | Players say the score sometimes shows more coins than they picked up. Find out why, fix it, and make sure it works. |
| `keep` | Coins that were picked up must stay picked up, and stay counted on the score, after the game is closed and opened again. Make it so, and make sure it works. |

The bigger ones are done in one of the sample games in `games/`:

| task | game | what the agent is told |
|---|---|---|
| `double` | `lantern` | Add a double jump: once in the air the player can jump again, only once, and landing gives it back. |
| `falls` | `lantern` | A HUD element with the id `falls` shows the number of times the player has died, and nothing else. It keeps counting over deaths. |
| `whistle` | `relic` | Pressing F makes the player whistle, and statues within 15 metres come to look where the player stood. |

    python3 setup.py <task> <folder> [--signs]    # with `mote` on PATH
    # give the agent: "Work in the game repository at <folder>. <text> Reply with one line."
    python3 check.py <task> <folder>

Count per run: solved or not, tool calls, tokens. Read what the agent ran, too: every guess that failed and every
question it asked the engine's sources is something to repair.

## Runs

Two runs of each task per state, Claude Sonnet 5.6, 28 December 2026. "After" has `--signs` and the engine with
`reopen` and `show` in tests, engine names offered for Godot's, and `api` search ranked by name.

| | solved | tool calls, all six | tokens, all six |
|---|---|---|---|
| before | 6 of 6 | 40 | 292 000 |
| after | 6 of 6 | 30 | 293 000 |

Fewer calls, the same tokens: an agent's fixed context is most of a run this small. The tasks are too easy to tell
states apart by success. Two runs of each are too few to trust small differences.
