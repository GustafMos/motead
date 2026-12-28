# Live playtests

Start with `mote play` in the project and press F1 when you want to talk to Claude. You play in the window, say what you think, and Claude changes
the game while it runs. Everything is noted in `playtests/<date>/`.

- Until you press F1 the game has all keys, nothing is shown and nothing is written. Claude starts, and uses tokens,
  only when you send the first message. A chat that you close without saying, marking or changing anything leaves no notes.
- `mote play` has the chat when the `claude` program is installed and the game does not use F1 itself. `mote play --no-chat`
  leaves it out.
- `mote play --playtest` is for a session that you planned: all keys below work from the start, notes begin at once, and Claude
  gets ready when you open the chat. Without the `claude` program it still takes notes.

## For the player

| Key | |
|---|---|
| F1, or ` , or Select+North on a gamepad | Open or close the chat. The game stands still while it is open. |
| F2 | Mark this moment: picture and exact state. F2 again within 4 seconds adds a line of text. |
| F3 | Inspect: click something to see what it is. It goes along with your next message. Click again for the object around it. |
| F4 | Back 5 seconds; hold it to go further. |
| F5 | Again from the last mark, or from the start of the scene. All changes stay in force. |
| F6 | Edit the scene by hand while it runs, see `SCENE_EDIT.md`. |
| Esc | Close whatever is open. |

- To speak, open the chat and dictate: Win+H on Windows, the microphone key or Control twice on
  a Mac. Dictated text arrives like typed text.
- Sending lets the game go on; tick "Stay paused after sending" to read the answer first. Answers
  appear at the top right.
- Every change is told in a few words, such as "Jump power 420 → 520". In the chat, **Undo** takes
  it back, **Keep** accepts it and saves values that were only set live, and **Try from the mark** puts
  you back at the marked problem with the change in force.
- Claude sees with each message: the picture, where you are, what you point at, the input of the
  last ten seconds, recent events, errors and changes.
- Claude is the `claude` program on this computer with its own login. It may read and change files of
  this project and use the running game; it has no shell and no web. If it is missing, the
  chat says what to do. If it is not signed in or the sign-in has run out, the button **Sign in** runs
  `claude auth login`, which opens the browser. The message waits and goes out by itself afterwards. Closing the window ends it, after up to 20 seconds in
  which it writes the summary.

## A recorded test

`mote play --record` writes a test down from the first moment, without anyone opening the chat. `mote export windows --dev
--recorded` makes a developer's release whose every start is one. It says so on the screen all the time, and F10 switches
the microphone off and on (`--no-mic` leaves it off; the choice is remembered). Nothing is sent anywhere.

Everything is on one clock, the seconds since the start:

| File in `playtests/<date>/` | |
|---|---|
| `summary.md` | **Read this first.** The answers at the end, what was said, what happened, what was done, the pictures. |
| `actions.jsonl` | Every key, button and click with the action's name and what was clicked, every five seconds the values of `talk.md` and `GetDebugText` when they changed, what the game printed. |
| `voice-1.wav`, `voice.json` | The voice, 16 kHz, and when each file began. `voice-1.json` holds the words once written down. |
| `shots/at-*.png` | Pictures at moments that nobody chose, every 20 to 60 seconds, at most 200. |
| `feedback.json` | Asked when the player leaves: a number from 1 to 5 and three questions, or those of the lines `ask: <question>` in `talk.md`. |
| `notes.md`, `replay.json` | As in every playtest, see below. |

F2 to F5 stay the game's until the player opens the chat with F1.

**Words from the voice.** [whisper.cpp](https://github.com/ggml-org/whisper.cpp) does it on the developer's own
computer. `mote transcribe --get` fetches its model (550 MB) and on Windows the program, into `~/.mote/speech`; on a Mac
`brew install whisper-cpp` brings the program. A developer's release does the same when started with `--mote-speech`.
Once both are there, a test starts the work by itself when the game closes; `mote transcribe [test or folder]` does it
otherwise. `MOTE_SPEECH_LANGUAGE` names a language, else it is recognised. Mixed languages in one test come out worse.

**For agents.** `playtest` op=report gives the summary; `from` and `to` show every line of those seconds; `at` gives the
tick of a moment and how to open the game exactly as it was then, which needs no picture. Look through the pictures for
what seems unintended, write it into `findings.md`, and change nothing because of it before the developer has seen it.
Opening a moment plays the game again up to there, which takes long for a heavy game and a long test.

A game says what matters in it with the lines `show:` of `talk.md`, a method `GetDebugText` (see
[MEASURING.md](MEASURING.md)) and `GD.Print`.

## What is written

| File | |
|---|---|
| `notes.md` | Summary, open points, bugs, wishes, how it felt, decisions, changes with diffs, marks with pictures, numbers, errors, timeline. Current within a second. |
| `replay.json` | Input, edits and file changes. `mote replay load playtests/<date>/replay.json` opens the session at any tick, with the files as they were then; `verify` checks that it still runs the same. |
| `takes/` | What was played before going back in time. |
| `session.jsonl`, `shots/` | Every entry with its tick; pictures. |

Noticed without being told: lost lives and restarts, time per scene, three or more failures at one
place, twenty seconds without input, hammering on a button, stutter and errors. A lost life is a signal
of the player such as `died`, a signal such as `game_over`, a restart of the scene, a removed player node, or a
jump back to the start. The player is the node in group `player`, else the one called Player or Hero, else the
only character body.

## For Claude

The window starts a `claude` of its own
(`crates/mote-agent/src/playtest/prompt.md` is its role). Any other agent can take its place:

1. `playtest` op=wait returns the next message with its `<moment>` and picture, or says after `timeout`
   seconds that there is none. Whoever waits gets the messages instead of the window's own `claude`.
2. Change files, or `edit` the running game with `save`. Small and quick first.
3. `playtest` op=say with one or two sentences, then op=wait again. `working: true` keeps the
   indicator on.

Errors within three seconds after a change come back by themselves as a message from `<game>`. op=undo
takes a set of changes back, op=retry returns the player to a mark, op=note keeps bugs, wishes,
feelings, decisions and open points (`done` with the id settles one), op=status shows it all, and op=report
reads earlier sessions. The marks are also named `mark-1` and so on for `time`.

The overlay is a small world of its own, so the game's state, snapshots and replays never contain it.
Held keys are released when the chat opens and restored when it closes.

`talk.md` in the project tells Claude what the game is and which fields matter; it is part of its role from the first
message. Lines `show: <expression>` name values that go along with every message.

## On a computer without the engine

`mote export windows --dev`, also for `linux`, makes a release for the developers themselves: `mote play` for a computer that has
neither the engine nor the .NET SDK. Never give it to players: it holds the scripts, and agents on that computer can
change the game. A release without `--dev` has none of this inside.

- The project lies open in `project/`. Claude changes its files, C# too: a compiler comes along (26 MB), and a changed
  script runs after a second or two. Packages that are not in `Game.csproj` at the export cannot be added.
- The chat is behind F1. Without the `claude` program the game plays as usual, and the chat says what to install.
- Saved games are those of the release for players.
- An update usually replaces the whole folder. Therefore notes go into `playtests/<date>/`, and a copy of every changed file into
  `changed/<version>/`, in the folder that `MOTE_KEEP` names, else in `kept` beside the saved games. Bring what is worth
  keeping back into the project; the next release does not know of it by itself.
- Only what the [scene editor](SCENE_EDIT.md) changed goes on into the next release by itself (`scenes/` in the same folder), as
  long as the release comes with a state of that scene from which the developer went on. A newer scene of the release wins,
  and the edited one is put into `scenes/older/`.

## In a page on claude.ai

`mote export web --talk` adds a Talk button to the page of a game (`crates/mote-player/web/talk.js`). Only the owner of
the page sees it; for all other visitors, and on other hosts, nothing is shown, asked or written.

- The button or F1 opens the chat and the game stands still. F2 or **Speak** takes dictation in Chrome, Edge and
  the desktop app; two seconds of silence send it. Firefox, Safari and phones give pages no words, so there the
  button says how the system dictates into the field.
- Claude (Opus) is asked on the owner's own account and sees the picture, the state and the speed of the game. It reads values,
  changes properties and script fields at once, calls methods and keeps notes. It has no files: a change lasts
  until the page is loaded again, and code is for the developers. **Undo** takes a change back.
- `talk.md` goes along as above. It is part of the page, so everybody can read it.
- Every test is a document `playtests/<date>` in the page's database: `lines` (what was said, with the moment), `notes`,
  `changes`, `errors`, `hitches`, `device`, `engine`, and `frames`, every ten seconds: pictures a second, time between two
  pictures and time inside the engine (median and 95%), detail level, size.
- **Hand over notes** puts a comment on the page that wakes the Claude session which watches it. Developers answer with
  a document `{text, at}` (`at` in milliseconds) in the collection `answers`; it appears in the game.

The page must declare, before it is published with the talk:

```json
{"sample": {"images": true}, "user": {}, "dictation": {}, "tts": {}, "comments": {}, "db": {"rules": [{"path": "", "read": "owner", "write": "owner"}]}}
```

Such a release has the agent tools inside, which any visitor could reach with the browser's
developer tools. Leave `--talk` out where that matters, as in a game with rankings.

## Limits

- This chat is for the window. In browsers it has no pictures, no `claude` of its own, and its notes stay in
  memory; a page on claude.ai has the talk below instead.
- Undo cannot reverse called methods, emitted signals, freed or moved nodes, or files that are not text; the answer
  says what stays. A change that a later one builds on has to wait for that one to be undone.
- F2 reads the picture back from the graphics card, which can cost one frame.
