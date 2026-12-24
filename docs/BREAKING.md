# Blasts, holes and debris

Nothing here is simulated from tick to tick. Properties say what happened, and the picture follows from them and the
time, so saving, rewind and replay need nothing special. Physics and paths are the game's to change: a hole is seen, and
`MeshInstance3D` shapes made from the node (`mesh_loader`) have it too, but cells of a crowd are set by the script.

## Holes in anything

`cuts` of a `MeshInstance3D` tears holes into its mesh, whatever it is: a primitive, a `.mesh`, a part of a `.glb`.

```csharp
wall.Cuts = [new Dictionary<string, Variant> { ["at"] = new Vector3(0.5f, 1.2f, -3), ["normal"] = new Vector3(0, 0, -1), ["size"] = new Vector2(2.4f, 2.2f), ["seed"] = 7 }];
```

| Key | Meaning |
|---|---|
| `at`, `normal` | middle of the hole on the surface and the way out of it, in the space of the mesh |
| `size` | width and height in metres |
| `depth` | thickness of the wall (0.4). New faces show it; 0 draws none, for roofs of one layer |
| `deep` | how far in things are cut away; a little more than `depth` |
| `grain` | width and height of a brick (`[0.5, 0.26]`). Taller than wide are planks: they break in columns |
| `layers` | the wall is this many layers thick (1), and each breaks at another place, the outer ones wider |
| `stain` | in this many metres around the hole the alpha of the vertex colors falls from 1 to 0 at the edge (0: not at all). A shader makes torn plaster, soot or cracks of `in.color.a` |
| `rough` | 0 an even oval, 1 very ragged |
| `seed` | same number, same hole |
| `color`, `uv` | of the new faces, for the shader of the wall |

Holes may overlap, and later ones cut into what earlier ones left. Many holes along the top of the walls make a ruin.
Set `double_sided` in the material if one can see the inside of a wall that is only a sheet. The mesh is made again when the
list changes, about a millisecond for a house; keep the list of one mesh below some fifty holes.

## Pieces that fly and stay

`Debris3D` throws its mesh many times. The pieces fall, bounce on a floor through the node (`floor_normal` for slopes), and
lie there for good, or shrink away after `lifetime`. When all lie still they cost as much as a `MultiMeshInstance3D`. They
hit nothing but the floor, so aim them away from walls with `direction` and `spread`.

## Smoke, dust and sparks

`Particles3D` has what a blast needs: `outward` with the shape `ring` for dust that rolls away along the ground,
`scale_curve` below 1 for smoke that swells at once and then slowly, `shaded` for light and shadow of the scene,
`softness` so that clouds do not end in a line on the ground, `stretch` for sparks, `collide_floor` to let them bounce, and
`hframes`, `vframes`, `random_turn` so that no two puffs are alike. A `seed` makes the same effect everywhere.
`clear_view` names boxes that one looks into, such as houses without their roof: no rain or snow is drawn in front of or in them.

A blast that looks heavy: a flash of 0.1 s, fire for less than half a second, earth thrown up with `damping`, a ring of
dust for three seconds, a few sparks, debris, an `OmniLight3D` for as long as the flash, and `shake` of the camera.

## People

`Crowd.Throw(id, velocity)` throws a unit through the air. Walls stop it, it slides on a little where it lands, and
`States` has bit 16 until it lies still. Orders wait until then.
