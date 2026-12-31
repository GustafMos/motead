# Landscapes

`mote-land` makes one seamless landscape of tens of kilometres from a recipe and a seed: mountains worn
by water, rivers to the sea, woods and fields, places joined by roads and a railway, streets and houses.
It also keeps everyone who lives there, near or far. Lists and signatures: `mote api topic=globals`,
`Land.*` and `Folk.*`.

```csharp
Land.Open("land/region.json", seed: 7);
Folk.SetKinds([new() { ["team"] = 1, ["speed"] = 0.8, ["wanders"] = 0.3, ["colors"] = greys }]);
Folk.Scatter(kind: 0, count: 24000);                  // at houses, on roads, in the open
int me = Folk.Add(at, kind: 0);
Land.LoadNow(at);
Land.Watch(Folk.Wake([me]));                          // full detail follows these units
Folk.Send([me], village);                             // along roads and over bridges
```

Look at a recipe and a seed from above:
`cargo run --release -p mote-land --example map -- <recipe.json> <seed> out.png [x z metres]`.

## Height maps

A recipe can take its shape from another program's height map: `"heights": {"file": "alps.png", "low": -20,
"high": 1400}` beside `size`. The PNG (16-bit grey; 8 bits give steps) lies beside the recipe and covers the whole
land, its first row at the -z edge; black is `low` metres, white is `high`, and below 0 is the sea. Rivers, roads,
towns and plants are then made on it as always, and the bands say what grows where. The other way:
`cargo run --release -p mote-land --example heights -- <recipe.json> <seed> out.png [cells] [x z metres]` writes such a
picture, and `out.json` with its metres. The picture has the small bumps in it already and the land adds its own again, so
a land that goes out and comes back is a little rougher; the towns can land in other places.

## Rivers

`river_from` is the land, in square kilometres, that a river needs above it before it is drawn: 9 by default, which
gives a brook or a river in nearly every valley. 50 to 100 leaves only the large ones, as a map of real country at this
scale shows. The valleys stay where they are. With a large value a river would begin at its full width;
`river_head` lets it grow from a brook over that many metres, and leaves it shallow enough there for fords.
The towns and roads are laid out around the rivers there are, so a change of either key makes another land: a game with
saved positions keeps its old recipe file for them.

## Trees in the open

Fields and meadows that are wide and bare look unfinished from above. `copses` puts small woods, long narrow belts and single
old trees among them. Fields stop at their edge, the bushes of a wood's edge grow round them, people walk round their trunks and
they are felled like any tree. Places, roads and houses stay where they were.

```json
"copses": {"apart": 120, "share": 0.8, "radius": [9, 28], "belts": 0.35, "lone": 0.4}
```

| Key | Default | |
| --- | --- | --- |
| `apart` | 150 | the open land is thought of in squares of so many metres, each with one copse at most |
| `share` | 0.7 | share of the squares that have one |
| `radius` | [10, 26] | smallest and largest half width in metres, less than `apart` / 2.6 |
| `belts` | 0.35 | share of the copses that are long narrow belts |
| `lone` | 0.4 | share of the squares of half that size with a single old tree |

`{}` takes all the defaults. Without the key the land is as before.

## Borders and obstacles

Without these keys a land simply ends, and one can walk straight across it. With them a way is rarely straight, yet
every place can be reached on foot.

```json
"edge": {"inset": 1300, "river_half": 62, "bridges": 5, "wall": 1100, "climbs": 4, "refuge": "hut"},
"barriers": [{"kind": "wall", "between": ["hills", "plain"], "breaches": 4500},
             {"kind": "mines", "between": ["plain", "coast"], "width": 190}],
"bridges_down": 0.85,
"forests": [{"names": ["Deep Wood"], "count": 2, "radius": [1400, 2300], "bands": ["hills"]}]
```

- `edge` puts a river too fast to swim along the -x and the +x side, with roads to broken bridges, and a wall of rock
  along the -z side. `climbs` trails go up the wall and end there, past a place of the kind `refuge`. The +z side is
  left to the last band, usually the sea.
- `barriers` run between two bands: a wall with gates where roads pass and a breach now and then, or a belt of mines
  with boards at its edge. Roads through mines are clear.
- `bridges_down` breaks this share of the bridges, but none without which some place could not be reached. Small rivers
  get fords far from the bridges.
  Near the camera the water mesh carries flat cards for foam at fallen pieces and piers: `uv.x` is metres across
  minus 100, `uv.y` metres down the current. A water shader tells them by `uv.x < -50`. Boulders in the sea have
  cards as well: `uv` is metres from the middle, `uv.x` minus 200, blue a quarter of the half width, alpha as below.
- `forests` are dense and have names. A place with `"yards": true` stands on trodden ground instead of on a meadow.
  Houses `along` a road can show it their `gables`, have barns `behind` them and leave a `green` open in the middle.

The engine says where all this is and the game says what it does to people: `Land.Edges`, `Land.Bridges`,
`Land.Mines(point)`, `Land.Forests`, and `edge`, `forest`, `woods` and `water` in `Land.Info(point)`. `Land.Route` keeps
to bridges, fords, gates and breaches and goes around mines and great forests where that is not much longer; its points
are 100 m apart, so a game that shows the way finds the bridge between two of them with `Land.Bridges`.
How much longer the ways of a recipe are: `cargo run --release -p mote-land --example ways -- <recipe.json> <seed>`.

## Old towns

`"layout": "old_town"` makes closed blocks: houses with `"row": true` stand wall to wall around yards, and a market square
with the church lies beside the main crossing. Keys of the place:

- `rows`, `corners`, `around_market`: houses with weights. Corners are as deep as wide, and their second front is on the
  left of the first one. `houses` stand loosely around the old centre, which is `core` of the radius.
- `once`: the first is the church in the square, the second the town hall that looks at it.
- `market`: smallest and largest side of the square. `ring`: two boulevards and a wide road around the centre.
- `tram`: tram lines along the boulevard from north to south and on the ring; rails, poles and wires are drawn.
  `metro`: a line below the other boulevard, of which nothing is drawn.
- `avenue`, `avenue_corners`: what faces the boulevards and the ring, best of one height. `outer`: closed rows outside of the
  ring too. `grand`: stand once each in the middle of a side of the boulevards. `pavement`: metres of it beside boulevards; from 5 on there is room for trees.
- `bends`: how many metres the lanes of the centre bend aside at most. Houses follow in steps of a metre.
- `outskirts`: `{"tiled": "thatched"}`: toward the edge of a town, a house of `houses` named on the left gives way to the one
  on the right, more often the farther out, so that the town passes into the country. Where a band makes both the same house,
  nothing changes. One that gave way never stands within 26 m of a house more than three times as high.
- `fronts`: true builds the row at the wider street first where a block is too narrow for two, so that boulevards are closed on
  both sides. It moves houses, so lands of saved games keep it off. The example `fronts` lists what stays open.

`Land.Lines()` gives the lines with their points and stops, `Land.Squares(point, radius)` the squares and parks,
`Land.Streets(point, radius)` the streets with their widths, for lamps and trees along them. What
drives, stands or waits there is up to the game.

`"floors": [{"at": [x, z], "size": [w, d], "height": -30}]` keeps flat ground for cellars and tunnels, best where nobody
comes, such as in the sea at the edge. It is solid until a script opens cells with `Crowd.SetCells`; where two overlap the
later one counts, so platforms can be higher than the track.

## Islands

A country by the sea can get islands that somebody drew, each with a plan of its own:

```json
"islands": [{"name": "Skarn", "plan": "skarn.json", "x": [-21000, 21000], "z": [25000, 27600], "rough": 0.35,
  "band": {"name": "isle", "at": 0, "height": 0, "trees": [["olive", 3], ["pine", 1]]}}]
```

Every seed finds its own berth: the point within `x` and `z` where the whole plan lies over open sea, as near to land as
it goes and away from `floors`. The rest of the country stays as it is without the island, to the last house. `band` is
the band that holds on it, with trees, names and houses as in `bands`; `at` and `height` don't matter there. `rough` is how
much of the small bumps of the land it gets.

The plan lies beside the recipe. All of it is in metres from the middle of the island, x to the east and z to the south:

| Key | |
| --- | --- |
| `size` | metres that the pictures cover, as `[x, z]` |
| `heights` | a height map as above: `{"file", "low", "high"}`. It should end below the sea |
| `cover` | a colored picture: red bare stone, green woods, blue fields |
| `sites` | places: `{"kind", "name", "at", "radius", "people"}`. The kind is one of `places` with `"layout": "laid"` |
| `houses` | `[kind, x, z, quarter turns, number of the site]` |
| `roads` | `{"kind": "road" or "track", "points"}` between places |
| `streets` | ways inside them: `{"a", "b", "half"}` |
| `levels` | quays and moles: strips of masonry, `{"a", "b", "half", "y"}`, that people walk on |
| `steps` | alleys between walls, `{"a", "b", "half"}`: where they climb, level steps with upright fronts are laid from wall to wall, and landings where it is flat. For the eye only, people walk on the ground below, at most a hand lower |
| `walls` | dry stone walls as lines of points. Leave gaps for gates, nobody climbs them |
| `vines` | vineyards: `{"at", "half", "turn"}`, the rows run along the second side |

`"paved": true` on such a place sets the ground between its houses with stones, from wall to wall. Tiles of the ground and of
houses on an island have 1 in `custom.z`, so that a shader can give it another stone.

## Harbours

A place of the mainland with `"quay": true` (beside `"harbour": true`, which only puts it near the sea) gets a harbour if
its shore takes one: a quay of masonry 8 m wide and 1.7 m above the sea, in straight pieces of 40 m along the shore, a
mole from one end that turns in before it, two jetties, the ground filled up behind it, and paved ways down from its
streets. `land.quays()` lists them for scripts. Houses, places and roads are the same as without it; only the ground at
the shore changes, so a game whose saved games name their recipe file adds `quay` in a new file.

## What is saved

The recipe's path, the seed, which chunks are loaded, changed cells, felled trees and people. The land
follows from the first two, so changing the recipe changes the land under a saved game. Its middle is the
middle of the world; -z is the first band of the recipe. Going 15 km out stays exact enough, see
"Large worlds" in ENGINE.md; the crowd counts in 64 bits.

## Building on it

`Land.Build(works)` says what stands on the land that the seed did not make: roads and tracks along points, level
floors for houses, ground that is cleared or paved. Roads look and are walked on like those of the recipe and lie in the slope with
banks. Ways that meet, also with roads of the recipe, become one surface with a round junction, and `widths` that go
towards 0 let an end fade into the grass. `Land.RoadNear(point, radius)` finds a road of the recipe to join. The
list replaces the one before, so taking something away is leaving it out. It is part of saves.

`"pond"` digs an oval of still fresh water: `position.y` is the height of its water, `size` how long and wide it is (from
6 m), `turn` in degrees. Its bank is uneven, the ground around it runs out over 9 m, and few trees stand there. For
everything that asks, it is a river without a current: water, ice, reeds, `~` in `Land.Sketch`, fords. The height of the
water anywhere is `level` in `Land.Info(point)`. Put it at the lowest point of its bank or a little below.

`"deck"` is for a bridge that the game draws itself: a level box, `position.y` as high as its planks. Feet, `Land.Height` and
the crowd find it there, and the ground and the water below are drawn as if it were not there. The ground is known every
2 m, so make it 2 m wider than the way over it on each side, and close the cells beside the way with `Crowd.SetCells`.

```csharp
Land.Build([
    new Dictionary<string, Variant> { ["kind"] = "road", ["points"] = new List<Variant> { a, bend, b }, ["width"] = 6 },
    new Dictionary<string, Variant> { ["kind"] = "floor", ["position"] = house, ["size"] = new Vector3(12, 0, 10), ["turn"] = 90 },
]);
```

## Wear and fire

`Land.Wear(houses, much)` says how worn houses are, from 0 to 1. The shader of `near_houses` gets the number as
`custom.x` and draws cracks and fallen plaster with it; at 1 the house is down, and at any distance the land draws ragged walls
around a heap of rubble in place of it.

`Land.Mark(squares, much)` marks squares of 64 m, such as those a forest fire has reached. The numbers of neighbours flow into
each other, so the shapes are soft; break their edges up with noise. Shaders read `in.mark`, single trees also `custom.z`.
Where the mark of a tree is above `0.03 + 0.35 * custom.w` it is drawn as in winter: stem and branches, no leaves. An evergreen
keeps its cards of needles, and the shader decides what is left on them. So a mark that falls from 1 to 0 over the years lets
one tree after another turn green again.

```csharp
Land.Mark([.. burnt.Select(b => (Variant)b.Middle)], [.. burnt.Select(b => (Variant)b.Black)]);
```

Both are only for the picture: what falls and burns, and what that does to people, is up to the game. Neither is part of saves.

## Ground around people

Chunks of 128 m are loaded within `reach` of the watched units and given up 128 m farther out, one per
tick at most. The camera decides nothing, so a replay is the same whoever looks. The crowd walks on the
heights and kinds of ground that are drawn (`Crowd.Height`); cells changed with `Crowd.SetCell` stay
changed when their chunk is gone. Houses are solid boxes: a game that opens one asks `Land.Houses`,
hides it with `Land.ShowHouse(id, false)`, draws its own and replaces the cells; `Land.Mow(point, radius)` keeps grass out of what it adds, and with `true` as a third argument leaves the stubble of cut grain. Rocks wider than 1.6 m
are walked around like trees; all other plants and stones are only drawn.

## People

Everyone has one record for ever; nobody is made or removed by coming near. A person is in one state:

| State | Moves | Costs |
|---|---|---|
| at rest | not | 13 bytes in a saved game |
| in a group on the way | the group walks its route as a column | one step per group and tick |
| in full detail | as a unit of the crowd | see CROWD.md |

- `reach` minus 90 m is where people wake, `reach` minus 20 m where they rest again. A group changes as
  one, where it stands. In the test that does this 1,000 times nobody moves more than 6 cm in a tick.
- Those in the other two states are drawn by the same `CrowdInstance3D` nodes, up to 1 km around the
  watched units, so nobody appears from nothing.
- `Folk.Scatter(..., inside: true)` puts people into houses. A kind's `looks` gives everybody one of a list
  of extra look bits, for clothes.
- `Folk.Noise` brings those far away in groups. Groups of a kind that meet become one, up to 300 people.
  Groups that meet another team far from everybody are reported by `Folk.Events` ("met"); what happens
  then is the game's decision.
- Units in full detail belong to scripts. Call `Folk.Stop` before giving the units of a group orders.

## Wild plants

`"flora": "flora.json"` in the recipe names a file of wild plants that have names, so that a game can let people look for them.
Each kind grows in patches where the ground suits it:

```json
{"share": 0.42, "species": [
  {"name": "yarrow", "on": [["meadow", 1], ["road", 0.7]], "heights": [0, 1300], "season": [3.9, 1.7], "high": [0.4, 0.7], "dense": 9}
]}
```

| Key | Meaning |
|---|---|
| `share` | share of the places for a patch (one for every 14 by 14 m) that have one, where something grows well |
| `on` | where it grows, with weights: `meadow`, `field` (the strip beside one), `road`, `house`, `woods` (trees with leaves), `conifers`, `glade` (where a wood thins out), `water`, `stony` |
| `heights` | lowest and highest place in metres above the sea |
| `season` | when it can be seen, in quarters of a year from 0 to 4 as the game counts them. `[3.2, 0.9]` goes over the turn of the year |
| `radius` | smallest and largest patch in metres, at most 6 |
| `dense` | plants on 10 square metres |
| `high`, `wide` | metres high, smallest and largest, and how wide against that |
| `flat` | it lies on the ground like a cushion |

The place of a kind in the file is its number, so new ones belong at the end. `Land.Flora(point, radius)` gives the patches
there as `id`, `kind`, `position`, `radius`, `plants` and `season`. It follows from the seed and the ground, so it is the same
as what is drawn, also where nobody has been yet. `Land.Thin(patch, left)` draws only a share of a patch, for what has been picked.

They are drawn with the other `plants`. The shader knows them by alpha: `color.a * 15` is 11, `color.r * 255` the number of the
kind, `color.g` and `color.b` times 255 / 60 the season. It draws the plant itself on upright cards (`uv.x` the
number of the plant times 2 plus 0 to 1 across, `uv.y` upwards) and hides what is out of season.

A kind can have modelled plants instead of cards. `"shapes": "wild_shapes.json"` beside `share` names a file with a list of them
by the name of the kind, and each plant takes one of its list:

```json
{"yarrow": [{"vertices": [0, 0, 0, 100, 0, 0, 12, 60], "levels": [[], [], [], []]}]}
```

A plant stands on 0 with y up and is one unit high; `high` sizes it. Every vertex is eight whole numbers: its place times 1000, its
normal times 100, a number from 0 to 99 for the part it belongs to, and how much light comes there from 0 to 100. `levels` are
four lists of triangles that share these vertices: close by, a little off, farther off, far away. The first two are only used within
48 m of the camera, so put everything that is small into them: the others decide how much memory a wide view takes. With three lists
the first also stands for the second. The shader gets the same alpha, kind and season
as for cards. For a modelled plant `uv.x` is 2048 or more. Its whole part is twice the number of the plant, and its
fraction is the part, so that `fract(uv.x) * 100` can pick a colour. `uv.y` is the height from 0 to 1.

`cargo run --release -p mote-land --example flora -- <recipe.json> <seed>` counts how much of each kind there is from north to
south. Look at that first: a kind that wants two rare things grows nowhere.

## Drawing

`LandMesh3D` nodes draw `ground`, `water`, `houses` (with bridges and rails), `trees` (with bushes),
`plants` and `rocks`, each with its own material. `turf` is fine grass within 24 m that fills the gaps
between the plants, for a camera near the ground; show it only then. On slow computers the renderer looks at
land less far with the same detail, and leaves the turf out. Plants are drawn up to 290 m away and shrink one by one
before that; give that node `cast_shadow = false`. Squares get larger with the distance. Threads make them, nearest first, and the coarser one
stays until then; only within 110 m times `detail` a picture waits for them, so that a jump never shows a bare place.
In a browser there are no threads and the picture makes them itself. `detail` sets how far fine ones reach: 2 on a computer, 1 for phones. The shader gets measures:

| Part | `uv` | `color` | `custom.x` |
|---|---|---|---|
| ground | metres to the edge of the road; kind of road 0 track, 1 road, 2 rails, or below 0 how wet | stony up to 0.5, paved up to 1; woods; crop (sixths); edge of the field at 0.5, a sixteenth per metre, but on paved ground 0.35 at the wall of a house down to 0 seven metres from it | metres between points |
| ground with more than 4 m between points | share of road; minus the share of water | the same | |
| water | depth; metres from the bank, in the sea to the shore or the nearest wall, 60 at most | direction and speed of a river; alpha in the sea: how freely waves come in, 0 behind a mole to 1 on an open shore | metres between points |
| houses | metres along the wall from its middle, metres above the floor; `uv.y` below -50 is a single squared stone without joints, and `uv.x` its number | color; kind: 0 wall, 0.2 wall with the door, 0.4 roof, 0.6 flat, 0.8 stone, 0.85 rough stone and 0.87 masonry that stand in water (`uv.y` is metres above that water), 0.9 stones laid without mortar, 0.95 slabs of a quay (on top `uv.y` is metres to the edge at the water, and red 1 at the wall of a house down to 0 seven metres from it), 1 metal and wood | |
| trees | across and along a bunch of leaves; for needles see below | color; kind: 0 stem, 0.25 needles, 0.5 leaves; bushes also have 0.35 as below | |
| trees far away | side of the picture + 0 to 1, its row + 0 to 1 | how light, 0.8 for as it is; blue: 1 keeps its leaves; kind: 0.75 pointed, 1 round. The normal is that of the card | |
| branches | across and along the piece of wood | color; kind: 0.1 branches, 0.35 twigs (a card along its branch, whose shader draws the shoots) | |

Squares with a road in them are cut finer, and there `uv.x` is the distance to the edge of all roads together: where two
meet, their edges melt into each other, so a junction is one surface. The ground is worn down there, and rises a little
beside it. From a door in a village a path leads to the road, as a narrow track.

A kind of house in the recipe can name meshes of the project for close by: `"near": ["meshes/inn.mesh"]`, with the
front along -z and the middle of the floor at the origin. A `LandMesh3D` with the part `near_houses`, placed before
the one with `houses`, draws them within 300 m times the node's `detail`, on every picture setting, colored through the instance; farther away stands
the simple shape. `"pitch": 0.4` makes its ridge 0.4 m higher for each metre from the eaves (without it 0.75 to 1), `"gabled": true`
turns the gable to the street, `"solid": 8.5` says that nobody can see through the house up to 8.5 m above its floor (what stands
wholly behind such houses is not drawn, only its shadow; leave it out for halls and arcades), and `"hip": 3.5` gives it a roof with four slopes, 3.5 m high,
and `"towers": [{"at": [x, z], "width": 5, "height": 25, "cap": 9, "color": "#..."}]` towers with a round roof (`"pointed": true` for a spire, `"round": true` when it is round from the ground up), `"open": true`
leaves broken walls around rubble, for ruins. `"was": ["meshes/old_inn.mesh"]` beside `near` names the
house as it stood before, for a ruin that a `Shroud3D` shows as somebody remembers it (`SHROUD.md`).

Needles say more in the whole parts of `uv`. That of `uv.x` is twice the height of the branch on its tree in quarters of a metre,
and one more for the card that hangs below the branch like a curtain (there 1 is at the branch and 0 at the lower edge). That of
`uv.y` is the length of the branch in eighths of a metre, so that a shader can draw shoots and needles in their true size. Both 0
is the dark inside of a tree. Where firs stand close together `custom.y` of a tree says up to how many metres it has lost its
branches; the shader leaves those out. Each tree has its full shape close by, a simpler one farther away, and from 170 m times
`detail` on it is its picture.

**Trees far away** are pictures on two upright cards across each other, up to 512 m squares one for each tree, and from there to
4096 m squares one for a grove, wherever the ground knows of woods. The material of `trees` holds the pictures, for example
as `emission_texture` (its strength stays 0, the shader reads it) with the normals in `normal_texture`. Columns are four
sides of a tree, turned by 0, 90, 45 and 135 degrees. Rows count from the bottom: the trees in the order of the recipe,
then a row of woods with pointed trees and one with round ones, whose four columns are one strip of 80 m without an end and 20 m high.
Along a card of a grove the green of the vertex color runs from 0 to 1 (a single tree has 0.5), so that the shader can let it
get lower towards both ends.
A picture shows 1.35 times the width and 1.12 times the height of its tree. To make such pictures, set up the trees before an
orthogonal camera, with `show` in the environment as `color` and then as `normals`, `tonemap` `none` and no fog.
Leave out the card that is seen from its edge, and raise the alpha of small copies a little, or woods get thin with the distance.

The part `branches` is what trees carry under their leaves. It is twice as many triangles as the leaves, so give it a
`LandMesh3D` of its own with the material of `trees`, and set `visible` only from the first bare tree to the last. When the
last leaf has fallen, `bare_trees` in place of both draws no leaves at all, only evergreens keep theirs. Kinds
with `"evergreen": true` in the recipe have none.

`Land.Sketch(corner, metres, cells)` gives rows of letters for a map: roads, water, woods, fields, paving.

## Rules of a game in it

Found useful in a whole game: rules count on flat ground and
heights are added only where something is drawn; the game's lists hold what is near its people, and `Folk.Events()`
says who came ("woke", with `to` when they were on the way somewhere) and went ("slept"); houses are asked for by
square with `Land.Houses`, and cells written over a house are kept by the engine. `Folk.Place` moves somebody at
once, the kind's `size` makes people differ in height, and a house's `color` is that of its walls. Every second it
counts all people, so nobody is ever lost unnoticed.

**Fields** are those of a land that nobody works any more (`crops.rs`): the rows are still there where a crop does well, and
elsewhere it has sown itself. Crops are high and low, thin and bare in patches, laid flat by rain, overgrown with grass, docks and
poppies, and their edges come and go by metres. Sunflowers (in lands of little `relief`), docks and beet are modelled, not cards:
their numbers in `uv.x` are 1024 and more, one for a whole plant, and their color says which part a vertex belongs to: red times 15
is 0 stem, 1 leaf, 2 face of a head, 3 back of a head, 4 leaf of a weed, 5 its seeds, 6 leaf of beet, 7 shade on the ground; green
is the place along that part (`uv.x` is across it), blue how withered it is. `color.a` is the sort as for cards, so that seasons
treat them alike. A square with such plants is cut into sixteen parts close by and four farther off, each with simpler versions that the
renderer picks by distance: a sunflower has 108 triangles, then 72, 58 and 23. The shader should also draw the crop on the ground less evenly.

Each wants a shader of the game's own. What grows where follows from the ground: tall
grass, flowers and hedges at the edges of fields, reeds and willows (`"wet": true` in the recipe) at water,
ferns in woods, gravel and boulders where it is stony. The floor of a wood is dark: ferns in groups, low shrubs under
conifers, dead branches, mushrooms (the shader decides in which season), hardly any grass, and young trees that crowd into the
gaps between the old ones, except along winding passages. `rocks` also holds stumps and fallen trees, some with their roots:
blue of the vertex color is 0 for bark (`uv` in metres around and along), 0.16 for sawn or broken wood, 0.31 for the earth
between roots, and 0.5 for stones; alpha says how much moss. Walkers go round a fallen trunk (`Land::fallen`). The same plants, rocks and trees as single files:
`cargo run --release -p mote-land --example plants -- <recipe.json> <folder>`.

## Measured

Four cores without a graphics card, 30 km, 30,000 people, somebody who moves 7 m/s through a city and out:
0.07 ms in the middle tick, 99 % under 3 ms, the slowest 4 ms, at most 2,900 units at once
(`--example people`). Snapshot 420 to 810 KB in under 1 ms; going back takes about 60 ms. Making the land
takes 0.7 s, or 4.6 s for 60 km with borders. The first picture takes 0.5 s, one after a jump of 5 km 0.3 s, and
choosing the squares 2 ms while the camera moves (`--example jumps`); what is far away is complete after 2 s. The speed of a graphics card and of a phone has not been measured: with `detail` 2 a picture
has 1 to 3.5 million triangles.

## Not there yet

- Rooms, trains, boats, weather. Rails end in tunnels at the first and last station.
- With `msaa`, Mesa's software renderer leaves single dots between triangles on slopes; without it the same
  ground is closed. Not yet looked at on a graphics card.
