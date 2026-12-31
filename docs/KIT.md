# The kit: houses, rubble, people, weapons and animals from text

`mote-kit` turns a small description into a finished `.glb`. The same text gives the same bytes on every system.

```rust
let glb: Vec<u8> = mote_kit::build(r#"{"kind": "house", "style": "alpine", "seed": 7}"#)?;   // or Error { line, message }
```

```sh
cargo run --release -p mote-kit --example kit -- house.kit.json house.glb
```

Everything but `kind` can be left out. A misspelt name or a value out of range is an error that names the line.
Colors are written `#c4a066`. `seed` chooses all that is not given.

## House

```json
{"kind": "house", "style": "bohemian", "seed": 11, "width": 9, "depth": 9, "shop": true}
```

The front looks along +z, the ground is at y = 0, the middle at x = z = 0. Metres.

| Setting | Values | Without it |
|---|---|---|
| `style` | `bohemian`, `alpine`, `coast`: sets what the description does not | none |
| `width`, `depth` | 3 to 40 | 10, 8 |
| `storeys`, `storey_height` | 1 to 8, 2.6 to 6 | 2, 3.2 |
| `walls` | `plaster`, `stone` | `plaster` |
| `plaster`, `stone`, `paint`, `frames` | colors of the wall, of the mouldings, of doors and shop front, of the windows | ochre |
| `shutters` | color | no shutters |
| `door` | `front`, `right`, `back`, `left`, or `null` | `front` |
| `windows` | `[front and back, sides]` in each storey | by length |
| `blank` | list of sides that touch another house | none |
| `shop`, `awning` | shop windows on the ground floor; color | `false` |
| `balcony` | a wooden one along the front of every upper storey | `false` |
| `tower` | `{"corner": "front-right", "radius": 1.7, "top": "dome"}`, top also `cone` | none |
| `roof` | `{"shape": "gable", "pitch": 45, "tiles": "clay", "sag": 0.1, "overhang": 0.4, "ridge": "along"}` | as here |
| `chimneys` | 0 to 6 | 1 |
| `damage`, `moss`, `ivy`, `lit`, `boarded` | 0 to 1 | 0.3, 0.4, 0, 0, 0.2 |
| `collapse`, `collapse_at` | 0 to 1; the corner that has fallen, such as `back-left` | 0, by seed |

Roof shapes: `gable`, `hip`, `flat`, and `none` for a burnt-out house: ragged walls, the lower floors and rubble inside.
Tiles: `clay`, `slate`. `ridge`: `along` the front or `across` it.

Old Austria-Hungary: `bohemian` is a tall town house with a steep clay roof, `alpine` is white with a low wide roof and
a balcony, `coast` is of pale stone with green shutters and a flat clay roof. A row of town houses needs `blank` on the
sides that touch, and other colors and seeds.

Pieces that repeat (tiles, windows, corner stones, gutters) are nodes that share one mesh, so Mote draws them together.
A house has some 1,000 to 4,000 such nodes and takes 3 to 6 seconds to make: build it once, not while the game runs.
There are no rooms inside, no dormers, and no simpler version for far away.

## Rubble

`{"kind": "rubble", "seed": 2, "radius": 2.5, "height": 0.9, "density": 1, "timber": true, "plaster": "#b7ab94"}`:
a heap of bricks, stones and, with `timber`, beams.

## Person

```json
{"kind": "person", "seed": 4, "outfit": "farmer-woman", "age": "old", "scarf": "#7a4a3c"}
```

A body of MakeHuman's free shapes, mixed by age, figure, weight and seed, with clothes grown round it. Three to four
seconds each, so build people before the game runs, or with `models.make` while the player is still choosing:

```csharp
body.Model = Models.Make("""{"kind": "person", "figure": 0.5, "outfit": "farmer", "triangles": 2800}""");
```

A person's measures can be given by themselves, on top of `figure`: `shoulders`, `chest`, `waist` and `hips` from -1
to 1, and `face` from 0 (soft) to 1 (firm) for jaw, brows, lips and hairline.

`Models.Ready(path)` says when it is built; until then a node that shows it would wait.

A person is two meshes on one skeleton, `body` and `head`, always both and always one part each, so that a crowd can
swap a near model for a far one. The body has its colors in the points and the weave of cloth as a small tiled picture.
The head is made differently, because a face shows every fault:

- Head and neck, hair, beard and stiff hats are **ordered skins**: a net of rows and columns is laid round the shape
  from above, like a cloth, and its fields are halved where the shape needs it. Neighbours of different size share
  their points, so there are no slivers and no points that belong to nothing. These skins are never made simpler
  afterwards; `triangles` decides how fine their fields are.
- The face is **painted**, not built: eyes, lashes, brows, lips, cheeks, hair roots, the color under a beard, and for
  the dead the veins and sores are one picture inside the file, 512 x 1024 from 4,000 triangles up (about 40 KB), 1024 x 2048 from 18,000 up for portraits,
  128 x 256 below that (about 5 KB) and 64 x 128 below 1,500 (about 2 KB). Its lowest strip holds strands of hair
  that repeat sideways.
- The lips are cut along their line, so a mouth can open and no point falls into the slit. Teeth and tongue are
  there from 4,000 triangles up when `faces` or `dead` asks for them; crowds keep their mouths shut.

| Setting | Values |
|---|---|
| `outfit` | `worker`, `farmer`, `farmer-woman`, `town`, `town-woman`, `refugee`, `partisan`, `soldier`, `nurse`. Fills in the clothes below; what the description says itself wins, and `null` takes a piece off: `"hat": null` |
| `figure`, `age` | `man`, `woman`, or a number between them, 0 woman to 1 man; `baby`, `child`, `teen`, `adult`, `old`. Old faces have lines painted in |
| `height`, `weight`, `muscle` | 0.5 to 2.3 m; thin -1 to heavy 1; weak -1 to strong 1 |
| `features`, `character` | `european`, `african`, `asian`; 0 to 1: how much the face differs from the average, normally 0.7 |
| `family` | a number; people with the same one resemble each other |
| `skin`, `hair`, `eyes`, `shirt`, `jacket`, `vest`, `legs`, `shoes`, `stockings` | colors; without `jacket` or `vest` there is none |
| `hair_style`, `beard` | `short`, `side`, `long`, `waves`, `bun`, `bald`, `balding`, tight curls: `coils` (short), `curls` (full), `rows` (plaited to a knot); `none`, `stubble`, `moustache`, `full` |
| `sleeves`, `boots`, `barefoot` | `long`, `rolled`, `short`; `true` or `false` |
| `coat`, `skirt` | length: 0 none, 1 to the knee, up to 1.7 and 1.8. `jacket` colors the coat, `legs` the skirt |
| `hat`, `hat_style` | color; `cap`, `brim`, `side-cap`, `beret`, `helmet`, `headscarf`, `wool`, `fur` |
| `light` | the colors times this, 0.5 to 3, for a game that lights its people once more |
| `scarf`, `gloves`, `pack`, `apron`, `belt`, `strap`, `armband` | colors |
| `gas_mask` | `true` |
| `glasses` | color of the rims; round ones |
| `without` | `left-arm`, `right-arm`, `left-leg`, `right-leg`: gone, with a bandage. The bones stay, so moves still play |
| `dirt` | 0 to 1 |
| `dead` | `true`, or 0 to 1 for how rotten. Babies and children have no blood, no sores and closed mouths, only pale skin |
| `faces` | `true` adds the 52 face shapes of face capture (`jawOpen`, `eyeBlinkLeft` ...) as morph targets of the mesh `head` |
| `portrait` | `true` gives a head for close up: lids, eyes that turn, lashes, hair and beard of separate locks (meshes `hair` and `beard`), pores and a set of face shapes, about 70,000 triangles and 9 to 13 MB. It takes twice as long to build. For `portrait_model`, see [CROWD.md](CROWD.md), or for one `Model3D` with `face` |
| `tie` | a color, or `"any"`; the outfit `town` wears one, `"none"` leaves it out |
| `fingers` | `false` leaves out the bones of the fingers, `"few"` keeps those of the thumb and of two fingers, each of which its neighbour follows: enough for a fist |
| `triangles` | 300 to 60,000, normally 8,000. For crowds: 2,500 nearby, 1,000 further away, with `fingers` off |

Hands, and arms that no sleeve covers, are made of rings round their bones and never made simpler: five fingers with five
sides from 1,500 triangles up, nine sides from 10,000 up, and below that a thumb and the four fingers in one.

Looks along +z. Bones have the names of Godot and rest in a T-pose, so every [animation pack](ANIMATION_PACKS.md) fits.
A body that is wide, or wears wide clothes, rests with its arms a little higher and says so in the file (`spread` among the
extras of the upper arms): every move then holds the arms that much further away, and hands do not sink into hips and skirts.
Tried with walking, running, sitting, kneeling, crawling, aiming and the zombie moves of two packs.

To change a person during the game, for example after losing an arm, build both and exchange the model.

Skirts, aprons and coats follow the thighs. What hangs behind has the bones `CoatBack`, `LeftCoatBack` and
`RightCoatBack`, which rest with hips and thighs, and below them, for the hem, `CoatHem`, `LeftCoatHem` and
`RightCoatHem`. A move with bones of these names can turn them, to lay a coat over the back of a horse. Not good yet: a very deep crouch pulls a skirt up. Eyes are painted, so
`eyeLook...` shapes do not turn them, and a blink squeezes the eye shut instead of drawing a lid over it. Hair
is one shape with shallow furrows, not single locks, and a full beard ends at a visible edge in front of the ear. Face shapes move only when
an animation inside the file moves them; scripts cannot set them yet.

### Where the bodies come from

`data/people.bin` holds the body and its shapes from MakeHuman (CC0 1.0) and the face shapes by Mika Suominen (CC0 1.0), as
collected in Naver's Anny. `data/pack_people.py` packs them. The code is Mote's own; nothing is taken from the program
MakeHuman, whose code has another licence. No credit is required, please give it anyway:
"Bodies: MakeHuman community. Face shapes: Mika Suominen."

## Weapon

```json
{"kind": "weapon", "what": "pistol"}
```

`what` is `pistol` or `rifle`, designs of no real maker. The barrel points along +z, and the origin lies where the palm
closes around the grip. This puts one into a person's right hand:

```
[Model3D] Man
    model = "man.glb"
    animation = "Pistol_Idle_Loop"
    [BoneAttachment3D] Hand
        bone_name = "RightHand"
        [Model3D] Pistol
            model = "pistol.glb"
            position = [-0.085, -0.027, 0.012]
            rotation_degrees = [0, -90, -90]
```

## Animal

```json
{"kind": "animal", "breed": "shepherd", "seed": 7, "age": "young"}
```

A horse, dog, cat, farm animal, deer, bison, bear or hare: one skin with a skeleton on four legs, its own picture and its own moves. Looks along +z, stands on
y = 0. Needs `species` or `breed`; `seed` makes every animal its own in shape, face and markings. A few seconds each at
full size, most of it the picture, so build them once and not while the game runs. Far away use `"triangles": 1000, "texture": 256`.

| Setting | Values |
|---|---|
| `species` | `horse`, `dog`, `cat`, `cow`, `pig`, `sheep`, `goat`, `deer`, `bison`, `bear`, `hare` |
| `breed` | `warmblood`, `haflinger`, `noriker`, `lipizzaner`, `hucul`; `shepherd`, `hound`, `vizsla`, `dachshund`, `spitz`, `sennenhund`, `mongrel`; `house-cat`, `longhair`, `slim`; `wolf`, `fox` (species `dog`); `fleckvieh`, `braunvieh`, `steppe-cattle`; `landrace`, `mangalica`, `boar`; `sheep`, `racka`; `goat`; `stag`, `hind`, `roebuck`, `roe`; `bison` (European), `bear` (brown bear); `hare` (brown hare) |
| `age` | `young`, `adult`, `old` |
| `height`, `girth` | at the withers, 0.05 to 2.5 m; 0.7 to 1.5 |
| `coat` | `bay`, `dark-bay`, `chestnut`, `black`, `haflinger`, `dapple`, `grey`, `dun`, `pinto`; `saddle`, `wolf`, `black-tan`, `red`, `russet`, `patched`, `white`, `three`, `brindle`; `tabby`, `tuxedo`, `ginger`, `calico`, `blue`, `pointed`; `fox`; `fleck`, `braun`, `silver`; `pink`, `pied`, `blond`, `red-wool`, `boar`; `wool`, `black-wool`; `chamois`; `red-deer`, `roe`; `bison`; `brown-bear`, `dark-bear`; `hare` |
| `white` | 0 to 1: how far white rises on dogs and cats |
| `dead` | `true` for one of the walking dead: starved, bald in places, blind. Wounds on grown animals only |
| `dirt` | 0 to 1 |
| `triangles`, `texture` | 300 to 30,000, normally 8,000; 128 to 2048 pixels, normally 1024 |

Moves in the file: `Idle`, `Walk`, `Trot`, `Run`, `Eat`, `Sit` (dogs, cats and bears), `Lie`, `Attack`, `Threat` (bison and bears), `Die`, and with `dead` also
`DeadIdle` and `DeadWalk`. All stay on the spot; `extras.speed` of a gait is the speed in metres per second at which its
feet do not slide. `Attack`, `Threat` and `Die` play once (`looping = false`); cows, pigs, sheep, goats,
deer and bison attack with the head. A bear rises on its hind legs and strikes with one paw, then the other. As a threat it
stands up and roars; a bison lowers its head and paws the ground. Both can be made up to 2.5 m high at the withers.
A hare hops at every speed; its `height` is that of the back as it crouches, without the ears.

Bones have their own names (`Pelvis`, `Spine`, `Chest`, `Neck`, `Neck2`, `Head`, `Jaw`, `LeftEar`, `LeftShoulder`,
`LeftUpperArm`, `LeftForearm`, `LeftFrontCannon`, `LeftFrontToes`, `LeftThigh`, `LeftShin`, `LeftHindCannon`,
`LeftHindToes`, `Tail1` to `Tail4`, and the same on the right), so packs made for people do not fit them.

How it is made, in `src/animal/`: `shape.rs` and `plans.rs` hold the measurements of each species, `breeds.rs` what differs between
breeds, ages and individuals, `form.rs` lets the forms flow together, `skin.rs` lays few triangles over them, `sheet.rs`
cuts the skin into a flat picture, `coat.rs` paints it, `hair.rs` makes manes and tails, `horns.rs` horns, antlers and tusks, `moves.rs` computes the gaits.
Shapes, coats and moves are our own; no scans, recordings or outside models are used.

Animals and people belong to one picture: matt, muted colors in calm fields. Fur of dogs and cats is painted in locks
and stands out of the skin in small leaves (`fur.rs`), about a quarter to half of the triangles; below 1,500 triangles there
are none. Whiskers from 4,000 triangles on. Horses have a short, painted coat with soft light and shade over the muscles, and so, more
faintly, do cows, goats and deer; manes and tails are solid locks with
loose strands on top. The measure for fur, volume and face is the breed `longhair`. Healthy animals have flesh on their bones: look at
every new breed from the side, from the front and next to a person.

Joints bend as in real animals: the hock opens and closes together with the stifle, a front knee stays straight while its
foot carries weight, and a hind knee never swings above the hip. In the made shape
the tails of cows, pigs, sheep, goats and deer stand off, so that they do not grow together with the rump; every move lets
them hang. After changing a measurement or a gait look at every
move from the side as a row of pictures; tests only see feet and bounds.

Not there yet: fur does not move by itself; no saddles or harness; no jumping, turning or getting up; the
simplest versions have not been tried in a crowd.
