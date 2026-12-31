# Animation packs

Mote works without animation packs and contains none. They are an optional extra that everyone gets from
their makers. The ones Mote is tried with are by [Quaternius](https://quaternius.com):

- [Universal Animation Library](https://quaternius.itch.io/universal-animation-library): walking, running, fighting,
  sitting, working
- [Universal Animation Library 2](https://quaternius.itch.io/universal-animation-library-2): more of these, and zombies

Each has a free edition with part of the moves and paid ones with all of them; the pages tell what is in which.
Their licence is CC0. Mote does not ship them all the same: please get them from their maker, and name
Quaternius in the credits of your game.

Packs by others work too, when they move a human skeleton. A pack becomes part of the engine by putting it into
the engine's folder, as it was downloaded:

| System | Folder |
|---|---|
| Windows | `%USERPROFILE%\.mote\packs` |
| macOS, Linux | `~/.mote/packs` |

`mote packs` makes the folder, tells what is in it and lists the moves. A pack is a `.zip`, or a
folder or single file with `.glb`, `.gltf` or `.fbx`. `packs/` in a project works too and is meant for one
game; `packs/` next to the `mote` program is for a shared installation. `MOTE_PACKS` names another folder.

Tried with the real downloads of Universal Animation Library (Pro and Source, 120 moves), Universal Animation
Library 2 (Source, 134 moves) and the older Zombie by Quaternius (5 moves in an FBX file). Editions of one
library share their moves: the first is used and `mote packs` says so for the others.

## Use

Every human character can play every move, whatever its bones are called, however big it is and
whichever way it stands at rest:

```text
[Model3D] Body
  model = "models/hero.glb"
  animation = "Walk_Loop"
```

```csharp
body.Play("Sword_Attack");              // `my-pack/Sword_Attack` when two packs have it
var walk = Models.MoveInfo(body.Model, "Walk_Loop");
body.SpeedScale = Velocity.Length() / (float)walk["speed"];
```

- An animation of the model's own file wins over a move of the same name.
- `mote packs walk` and the agent command `packs` show length, loop and walking speed of moves.
  `Models.MoveInfo` gives them for one model: a taller one walks faster with the same steps.
- Moves stay in place; the script moves the character. Where the pack has the way too, `travel` tells how
  far a roll or a leap goes.
- `looping` is on by default. Turn it off for a blow or a fall; `loops` tells whether a move goes
  round: by its name where a pack writes `_Loop`, otherwise when it ends as it begins.
- A `BoneAttachment3D` in a human character takes Godot's names, such as `RightHand`.
- For things in the hand use `RightGrip` or `LeftGrip`. The axes of a hand bone differ from skeleton to skeleton, so a
  sword that fits one can lie along the arm of another. A grip is a place in the fist and the same for everyone: y is the
  way of a held stick, out of the fist at the thumb, and -z is where a barrel points.
- `mote do model file=models/hero.glb` shows under `person` whether a model is recognised, and otherwise
  which bones are missing. It needs hips and both arms and legs, upper and lower.

## Limits

- Only the body moves: no faces, and no weapons or props that the pack animates.
- Hands of a move do not reach for the same point on a body of other proportions, and a big head can be in the
  way of a sword. People of a crowd can be told what their hands lie on (`HANDS.md`).
- Feet can slide or sink a little when the legs differ much from those of the pack.
- `MultiMeshInstance3D` draws no moves.
- glTF files with `EXT_meshopt_compression` cannot be read.

## Releases and other computers

A release holds a pack when a scene, script or data file names the pack or one of its moves in
quotes; the export says so. For names that a script puts together, list the packs:

```toml
[packs]
only = ["universal-animation-library-standard"]
```

Then the game uses no others, and an export without them fails. A pack in the engine's folder is not
in the project: on another computer, or on GitHub, put it there too, or into the project's `packs/` if its
licence and the visibility of the repository allow that. The licence that came with a pack is shown by
`mote packs`; whether a game may use it is for people to read.

## How it works

`mote-packs` reads each pack once and writes its moves without their skeleton: for each bone the rotation away
from a T-pose, 30 times a second, and the way of the hips in leg lengths. They are kept in `.made/` next to the
pack and copied to `.mote/packs` of the project, where the game sees `packs/<name>.moves`. `mote-model` finds
the bones of a character by name (`human.rs`) and turns a move into an ordinary animation for it when it is
first used. A skeleton that rests looking to one side, while its moves look ahead, is turned to the front.
