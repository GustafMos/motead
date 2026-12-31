# Hands that touch, heads that look

A recorded move knows nothing of the coat of the partner, of a violin or of a bed that is pushed. Say what a hand lies on, and
Mote moves arm, wrist and fingers over any move until the palm lies on the surface as it is drawn: the fingers close until they
touch, elbows keep out of bodies. Say whom somebody watches, and neck and head follow. No angles, no offsets to try out.

```csharp
Crowd.Touch(him, "RightHand", her, "LeftWaist");       // lies there until LetGo, whatever both do
Crowd.Touch(her, "LeftHand", him, "RightShoulder");
Crowd.Reach(him, "LeftHand", railing, Vector3.Up);     // a point of the world and the way out of the surface
Crowd.LetGo(him, "RightHand");                         // or both hands without a name
Crowd.Watch(her, him);                                 // or WatchPoint; ends with WatchNothing
```

This is for units of a crowd (`CROWD.md`) that are drawn as rigged people.

## On another person

`Touch` takes a place by name: `Waist`, `Hip`, `Ribs`, `Shoulder`, `ShoulderBlade`, `UpperArm`, `Forearm`, `Thigh`, `Knee` and
`Cheek` with `Left` or `Right` in front, and `Forehead`, `Nape`, `Chest`, `Belly`, `Back`, `LowerBack`. Left is that of the other
one. The place is found on the clothes, so it fits thin and broad people, coats and children. If an arm is too short for it, the
hand takes the next nearer place, as from the shoulder to the upper arm.

The two have to stand well: 0.4 m between their middles suits a dance. Units push each other apart, so make both ghosts
(`SetGhost`) while they are that close.

## Things they hold

A thing on a bone of the crowd says in `hands` where hands lie on it, in the metres of its own mesh. The hands follow it through
every move, and what hangs on a hand goes with it.

```
[BoneAttachment3D] Mouth
  bone_name = "Head"
  [CrowdInstance3D] Harmonica
    mesh_file = "models/harmonica.glb"
    hands = {"LeftHand": {"at": [0.045, 0, 0], "pinch": [0, 1, 0], "from": [1, 0.1, 0.5], "fingers": [-0.25, 1, -0.3]}, "RightHand": {"at": [-0.045, 0, 0], "pinch": [0, 1, 0], "from": [-1, 0.1, 0.5], "fingers": [0.25, 1, -0.3]}}
[BoneAttachment3D] Fist
  bone_name = "RightGrip"
  [CrowdInstance3D] Spade
    mesh_file = "models/spade.glb"
    hands = {"LeftHand": {"at": [0, 0, 0.25], "around": [0, 0, 1], "slide": [-0.13, 0.13], "side": [0, -1, 0], "poses": [4]}}
```

- `from` is the side the hand comes from on its way to `at`. It lies on the first surface it meets.
- `around` is the way a handle runs, in place of `from`. The hand comes from where the move has it, and `slide` lets it move
  along the handle to where the arm gets to.
- `side` is from where a hand takes a handle, seen by the one who holds it: `[0, -1, 0]` is from underneath with the palm up, as the
  lower hand on a spade. Without it the hand comes as the move has it.
- `pinch` is for what is held between thumb and forefinger, such as a mouth organ, a cup or a coin: the way through it from the
  thumb to the forefinger. `at` is a point inside of it, `from` where the back of the hand looks, `fingers` where the hand points.
  The other fingers are curled up, or lie beside the forefinger along something long such as a flute. With `"flat": true` the
  fingers are hardly bent and closed, so that two hands are a cup around what they hold.
- `fingers` is where they point, if the arm alone gives a wrong way. `poses` limits it to some poses.
- `ahead` is for what lies under the fingers and not under the palm, such as keys: with 0.06 the point is 6 cm before the
  middle of the palm.
- The hand that carries the thing needs no entry: a `RightGrip` and `grips` close it.

## Heads

A head turns up to 70 degrees to a side, 35 up and 43 down, on top of the move and softly. For what is behind it, it stays as it is.
What hangs on the head goes along, such as an instrument at the mouth and the hands on it. There are no moving eyes.

## Measure it, do not guess

```
mote do hands '{"eye": [2, 1.5, 3], "target": [0, 1.2, 0]}'
```

lists every hand in the picture, the worst first: millimetres from the surface for palm and fingers, how deep something went in,
and by how much an arm is too short. A few millimetres are cloth that gives way. Then look at one `screenshot` from both sides.

| It says | Do |
|---|---|
| the arm is too short | let them stand nearer, choose another place, give a handle more `slide` |
| a joint beyond its end | see below |
| no hand lies on anything | they are less than 60 pixels high or out of the picture: use `eye` and `target` |
| `hands` meets nothing of the mesh | `at` and `from` are in the metres of the mesh; `mote do model` shows its size |
| the arm goes through a body | the move holds the elbow there: choose a move with the arms raised about like that |

**Joints.** It also tells the angles of each arm, and says `JOINT BEYOND ITS END` where no real arm could follow. That counts for the other
hand of the same person too, which is as the move has it. All are 0 at rest: an upper arm that hangs, a thumb that looks up, a straight wrist.

| Joint | Goes from | to |
|---|---|---|
| upper arm around itself | -90 inwards | 100 outwards |
| forearm around itself | -90 palm up | 90 palm down |
| wrist | -70 to its back | 75 to the palm |
| wrist to the side | -25 to the thumb | 40 to the little finger |
| elbow | only hinges: at most 35 out of the way in which the upper arm lets it | |

The solver keeps to this where it has a choice: how the elbow stands, how the hand comes around a handle and how the fingers lie on a surface. So
prefer `around` to `from` for everything long, with some `slide`. If it still says so, let the thing be held elsewhere or from another side. A
hand that carries the tool is as the move has it, so correct the move: turn the upper arm so that the elbow hinges the way it is
bent, and give half of what the hand turns to the forearm.

**Look at photographs first.** The millimetres can all be right and the hold still be one that nobody uses. Find two or three pictures of
people who really do it, from the front and from the side, and say for each hand: which side of the thing it is on, where thumb and
forefinger are, where the wrist and the elbow are. Set `from`, `side`, `pinch` and `fingers` from that, bring the arms of the move near to it, and
hold the screenshot next to the photograph.

## What to know

- Only the picture changes. Positions, paths and results of the game never depend on it. `Touch` and `Reach` are part of saved
  games; what is watched is not, so a head may follow what only one computer knows, such as the pointer.
- A hand comes and goes within 0.3 s, and lets go of what is out of reach.
- The move should bring the hands roughly there. A hand that hangs down and reaches up to a shoulder works, but looks stiff.
- Arms and heads are solved only for those who touch, hold or watch something and are more than 60 pixels high, about 0.2 ms each
  in a picture on a slow processor. To take hold for the first time costs some milliseconds, one hand after the other.
- Hands lie on people, on meshes and on points. They do not feel other things on their way, and feet are not placed.
