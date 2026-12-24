# Tiles that fit: wave function collapse

`mote-collapse` fills any shape of cells with tiles whose sides fit each other, and tells what may stand in one
cell beside what is already there. Use it for towns, dungeons, pipes and level pieces, and for building by the
player: what fits at the end of a wall is a short list to choose from.

A tile set is a JSON file in the project, usually named `*.tiles`:

```json
{
  "cell": [8, 4, 8],
  "border": "grass",
  "fits": [["path", "grass"]],
  "tiles": {
    "meadow": {"sides": ["grass", "grass", "grass", "grass"], "weight": 6},
    "street": {"sides": ["road", "path", "road", "path"], "model": "models/street.glb", "tags": ["paved"]},
    "corner": {"sides": ["road", "road", "path", "path"], "model": "models/corner.glb", "tags": ["paved"]}
  }
}
```

- `sides` are the sockets at -z, +x, +z and -x, before turning. Equal names fit. `a>` fits `a<`, for sides that
  have a direction. `*` fits everything. `fits` names further pairs.
- `up` and `down` are sockets too, for sets with storeys. A name that ends with `^` wants the same turn above and
  below, such as a stair.
- One turn is `rotation_degrees` y = 90, so -z goes to -x. Without `turns` a tile takes all turns that differ by
  their sides; a tile that looks different in turns with equal sides needs the list, such as `[0, 1, 2, 3]`.
- `net` plans one side as a net before the tiles are chosen: `"net": {"side": "road", "apart": 3, "loops": 0.2}`. All
  roads of an area then hang together and join those that stand beside it, bend now and then, never run side by side,
  and leave the area instead of ending in it. No cell is farther than `apart` from one, and `loops` of the branches come
  back. It may leave through any `border`. Without it streets are left to chance.
- `border` is what lies around the area where nothing else is given. Left out, everything may end there.
  A name that no side has is allowed if `fits` says what may end there.
- `weight` is how often a tile is chosen, all its turns together. 0 means only where it is given.
- `cell`, `model`, `scene` and `tags` are for whoever places the tiles.

```csharp
var cells = new List<Variant>();
for (int x = 0; x < 20; x++) for (int z = 0; z < 20; z++) cells.Add(new Vector3(x, 0, z));
var town = Collapse.Solve("town.tiles", cells, seed: 7,
    counts: [new Dictionary<string, Variant> { ["tile"] = "church", ["least"] = 1, ["most"] = 1 }]);
if (town.TryGetValue("why", out var why)) GD.PushError(why.AsString());
else foreach (var t in town["placed"].ToList<Variant>()) Place(t["tile"].AsString(), t["cell"].AsVector3(), t["turn"].AsInt32());

// What may come next to a street that stands there?
var next = Collapse.Options("town.tiles", new(5, 0, 5), given: [new Dictionary<string, Variant> { ["cell"] = new Vector3(5, 0, 6), ["tile"] = "street", ["turn"] = 0 }]);
```

- `given` are tiles that stay, inside the area or around it. They need not fit each other, so what a player
  has put down by hand never makes an area unsolvable by itself.
- `limits` allow only some tiles in a cell: names, tags, `wall@1` for one turn, `!wall` to exclude.
- `counts` say how often a tile or tag stands in the area.
- `Solve` returns `placed`, or `stuck` with the cell and `why`. The same question and seed give the same answer
  on every system. 10,000 cells take a fraction of a second.
- `Options` with `cells` leaves out what would make the rest impossible.

**Edges and corners.** Walls stand between rooms, not in them. Use cells of half the size: those with two odd
numbers are rooms, those with one odd number are walls between them, those with two even numbers are posts where walls
meet. `limits` by tag keep each kind in its place, and posts then always know which walls end at them.

A `.tiles` file may be changed while the game runs; it is read again at the next question.

The method is by Maxim Gumin (WaveFunctionCollapse, 2016). Mote's solver is its own code.
