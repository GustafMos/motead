# Crowds

`mote-crowd` moves thousands of people who share paths, walk around each other and can be asked who
sees whom. A unit is a number, not a node. Scripts give orders and ask questions in bulk through
`Crowd.*` (list and signatures: `mote api topic=globals`); `CrowdInstance3D` nodes draw the units.
Units are part of the snapshot, so saving, rewind and replay include them.

```csharp
Crowd.SetCells(new(0, 0, 0), ["0000w000", "0000g000"]);      // one character per square metre
int id = Crowd.Add(new(1, 0, 1), team: 1, speed: 1.5f, look: 1);
Crowd.MoveTo(id, new(7, 0, 1), anchor: new(7, 0, 1), shared: true);
var seen = Crowd.Nearest([id], teams: 1 << 2, radius: 30);   // behind walls is not seen
```

- **Ground** is one kind per square metre, loaded and unloaded in blocks of 32 m. A landscape
  also gives it heights (`LAND.md`); units then follow the ground.
- **Storeys**: a house can have floors above the ground that units walk on. `LayFloor` puts rows of cells at a level
  and a rise above the ground, `Link` joins two levels between cells side by side (from a floor onto stairs), and
  `ClearFloors` takes them away, so a game lays them only when somebody enters a house. Stairs are a level of their
  own between two storeys, with a `slope`, so that nobody steps onto them from the side. Paths, bodies and sight work
  on every level; floors hide people, windows do not. In a game that keeps places without the height of the land,
  `SetFlat(true)` makes `y` count from the ground, so `Position` and `MoveTo` say which floor is meant.
- **Paths**: one search per goal, shared by all units with the same `anchor`. Give a group one anchor.
- **Walls**: units ordered with `breaks` path through walls and stop at them (`States` has bit 8,
  `WallOf` says where). Gates let through units with `SetOpens`.
- **Room**: `SetRoom(id, 0.3)` lets a unit that stands drift off walls and off its own side, so that swung arms and
  clubs do not go through them.
- **Drawing**: a `CrowdInstance3D` draws every unit whose `look` shares a bit with its own. Give a
  person several nodes (body, hair, weapon) and choose with bits. There are 64: in C# write `1L << n`, because
  `1 << 31` is a negative `int` and would set all bits from 31 on. `SetScale` changes the size. The shader gets `pose` and `seed`.
  With a `model` the units are rigged characters, see below.
  For more kinds of bodies than there are free bits keep some bits for a number: a node with
  `look_mask = 127 << 50` draws only units whose number in these bits is the one in its `look`.
- **Blasts**: `Throw` sends a unit through the air until it lies still; with `up` it falls from that height, out of
  a window for example.
- **Bodies**: `SetGhost` keeps a unit where it is and lets others walk over it.
- **Boats and carts**: `Carry` takes a unit along at a height of its own, drawn smoothly. Make it a ghost first; `Place` puts it back on the ground.

## Rigged people

```
[CrowdInstance3D] People
  model = "models/worker.glb"
  look = 1
  tint = "Shirt"
  moves = {"0": {"stand": ["Idle_Loop", "Idle_Talking_Loop"], "walk": "Walk_Loop", "run": "Sprint_Loop"}, "2": "Sword_Attack", "5": "Death01"}
  [BoneAttachment3D] Hand
    bone_name = "RightGrip"
    [CrowdInstance3D] Clubs
      mesh_file = "models/club.glb"
      look = 4
```

- **Moves** come from the model or from animation packs (`ANIMATION_PACKS.md`). The keys are poses, as in
  `Crowd.SetPose`. With `stand`, `walk`, `trot` (optional) and `run` the speed of the unit decides; its legs follow the metres it
  walked, so feet do not slide. A single move, as for pose 2, plays whatever the feet do. It starts when the
  pose is set and stays at its end if it does not loop. `SetPose(id, pose, again: true)` starts it anew.
- A unit that gets its pose in the tick it is added has always had it: the dead lie there and do not fall.
- **Hands and heads**: `Touch` lays a hand on another person, `Reach` on a point, `hands` of a held thing on that thing, and
  `Watch` turns the head after somebody. See `HANDS.md`.
- **Speed that fits the feet** is found out for people and for animals whose feet touch the ground. If it is
  not, there is an error that says so; give `{"move": "Trot", "speed": 2.5}`.
- **Slow motion**: legs follow the metres, so a run that was recorded at 5.6 m/s plays at half its speed for people who go
  2.8 m/s, and looks like slow motion. A real runner takes 150 to 180 steps a minute at any speed; slower ones take
  shorter steps. `{"move": "Jog_Fwd_Loop", "stride": 0.42, "rate": 1.3}` gives a person 42 % of the way in each step, with less
  bob, lean and swing, and feet that still do not slide. `rate` says that these steps look natural 1.3 times as fast as
  recorded, which moves the speeds where walk, trot and run change. Steps a minute = 120 x speed / metres of a round;
  `Models.MoveInfo` has them in `travel`.
- **One height for everybody**: `{"move": "Ride_Loop", "legs": 0.94}` plays a move as on legs of 0.94 m, from hip to
  ankle, whatever those of the model are. The hips are then as high and the feet as far below them for a short person
  as for a tall one, as a saddle and its stirrups need it.
- **In step with something**: units walk each in their own rhythm. With `"together": true` a move goes by the metres
  alone, `Crowd.Walked(id) / (metres of a round * scale of the unit)` rounds since the start. Give the horse under a rider
  its `AnimationTime` by that and its place by `Crowd.Position` and `Crowd.Yaw`, in `_Process`, when units have made
  their step; in `_PhysicsProcess` it would trail a tick behind, 12 cm at 7 m/s.
- **Things in hands** are a `CrowdInstance3D` in a `BoneAttachment3D`. Its `look` says who has one. They are in
  metres, also when the skeleton is in centimetres.
- **A fist around it**: `grips = {"RightHand": {"move": "Sword_Idle", "look": 4}}` keeps the bones below that one as they
  are at the start of the move, for units whose `look` shares a bit, whatever the arm does. Where several bits are one number
  for what is held, add `"look_mask"`: then only that very thing closes the hand, and a flute that shares a bit with a
  spade does not. The model needs bones for its fingers; `"fingers": "few"` in [KIT.md](KIT.md) makes the smallest set.
- `tint` names the materials that take the unit's color. `model_scale` and `model_turn` fit the model in.
- `far_model` is a simpler file with the same bones, drawn for units lower than `far_pixels` (90) in the picture.
- `close_model` is a finer file with the same bones, drawn for units higher than `close_pixels` (300). It is loaded when
  the first unit is that large, so give it to a body before the camera comes near, not in the same moment.
- `portrait_model` is one more with the same bones, for faces near the lens: drawn for units higher than `portrait_pixels`
  (900), at most six in a picture. Its head has 27 morph targets (`eyeBlink`, `eyeLookLeft`, `browInnerUp`, `mouthSmileLeft` ...), and the engine moves them: units blink,
  their eyes wander, and `Crowd.Feel` gives them a mood. `"portrait": true` in [KIT.md](KIT.md) makes such a person.
- Not possible yet: legs that walk under arms that aim.

## Faces

```csharp
var words = "{\"kind\": \"person\", \"seed\": 4, \"outfit\": \"farmer\", \"triangles\": 11000, \"portrait\": true}";
_portrait = Models.Make(words);                       // seconds, beside the game
if (Models.Ready(_portrait)) (body.PortraitModel, body.PortraitPixels) = (_portrait, 500);
Crowd.Feel(id, "afraid", 0.8);                        // stays until something else is said
Crowd.Feel(id, "glad", 0.4, talks: true);
```

Moods: `calm`, `glad`, `sad`, `afraid`, `angry`, `disgusted`, `pain`, `surprised`, `tired`, `thinking`, `shouting`, `asleep`,
`dead`, `wild`. A face goes over into a new one in a third of a second. Who blinks when and looks where depends on the unit and the
time alone, so it needs no saving and is the same on every computer. Eyes stay with whom the head follows (`Crowd.Watch`, see [HANDS.md](HANDS.md)). Moods are not saved: say them again after a load, or
work them out from the state of the game some times a second, which costs nothing for those who are far away.

- A portrait takes about 37 MB on the graphics card. Keep about a dozen and give the oldest back: take it off the node, then `Models.Forget(path)`.
- Ask for it before the camera is there, when somebody is about 300 pixels high, or when the camera is fixed on them.
- Let the camera come within a metre and a half, level with the eyes, with `Near` at 0.3 or less: a head cut open by the near plane looks awful.
- Look at portraits by the light of the game, from the front and from both sides, and with every mood the game uses. Weak moods
  (0.2 to 0.5) suit people who only stand about; a face without any looks like a doll.

**Cost**: units that show the same picture of a move share its joints, so the graphics card gets one texture
with some hundred poses and one draw call per material. No compute shaders, so it also runs on WebGL 2. 500
people with 2,200 triangles each took the processor 6 ms per picture in a debug build on four busy cores.
Not measured on a real graphics card or a phone. For large crowds keep a person at about 2,000 triangles and
few materials; every shadow map draws them again.

Measured with 3,000 units on 600 x 600 m, on four cores without a
graphics card: 2.4 ms per tick (95 % under 2.7 ms), 3.6 ms to prepare a picture, 506 KB per snapshot.
The time of a graphics card has not been measured.

Positions are 64-bit, so a walk 15 km from the middle of the world is the same as one in the middle.
