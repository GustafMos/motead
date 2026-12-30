# Fog of war

Each side sees what its people see. What they have seen stays known, and they may remember places from before the game.
Everything else lies under drifting clouds. `mote-shroud` keeps this, a `Shroud3D` node shows it.

| State | Number | On the picture |
|---|---|---|
| in sight | 3 | as it is |
| seen before | 2 | darker and with little color; it still shows what is there now, so hide units yourself |
| remembered | 1 | a faded old picture with a light of its own; things that came later are missing |
| unknown | 0 | clouds that hang in the line of sight, so neither roofs nor streets show through |

## Telling it

```csharp
public override void _PhysicsProcess(double delta)
{
    if (_tick++ % 15 != 0) return;
    // x, z, metres at which they see people, metres up to which they make out the land
    Shroud.Look(side, [.. people.Select(p => (Variant)new Variant[] { p.At.X, p.At.Z, 48f, 80f })]);
}
```

- **Walls** of the crowd's ground end the view (`CROWD.md`: `#`, and closed gates). The walls themselves are seen.
- `Shroud.Look(side, eyes, spots)`: spots are in sight whatever stands between, such as a place with a fire. Call it again
  even when nobody has moved; views that did not change cost nothing.
- `Shroud.SetBodies([[x, z, width, depth], ...])`: houses. As soon as a part of one is seen, all of it is; without that
  only the front wall would come out of the clouds.
- `Shroud.Mark(side, point, radius)`: they know it now, from a map or a tower.
- `Shroud.Remember(side, name, shapes)`: what somebody knew before the game, as boxes `[x, z, width, depth, strength]` and discs
  `[x, z, radius, strength]`. A name for each person lets you take the memory away with `Forget` when the last who had it is gone.
- `Shroud.Share(from, to)`: two groups tell each other what they have seen. `Shroud.Clear(side)` forgets everything.
- `Shroud.State(side, point)`, `States` for many points, `Sheet` for maps: rows of `0` to `3`.

What was seen is part of saves and of the shared world. **Memories are not**: they are for the picture, so tell them again after
loading, best worked out from what the game knows anyway. In a shared game ask only whether a state is 2 or more; between 0 and 1
the computers may differ. A cell is 2 m wide, what was seen is kept for each 4 m.

## Showing it

One `Shroud3D` in the scene, moved along with the place the camera looks at: it shows 640 m around itself, and beyond that everything is unknown.
`side` says whose view it is, `strength` 0 lifts it, for example while somebody looks to the horizon. `fray` is how wide the
borders are; they waver like ink in water. `lights` turns the unknown into a night sky, with slow veils and small
lights; a game can raise it at dusk. Put its height where the ground is, the clouds hang over it.
Towards the horizon they rise into a wide bowl around the camera, so a low view sees billows too and no flat bands.

A world that has changed since somebody knew it:

- `era = "now"` on a `MeshInstance3D`: it came later and is left out of memories, such as rubble or a wreck.
- `era = "once"`: it is drawn only in memories, such as the tram before it burnt.
- In a land recipe `"was"` beside `"near"` names the meshes of a ruin as it stood before (`LAND.md`).
- In a shader `dreamt()` is how much the pixel shows a memory, 0 to 1: `if dreamt() > 0.5 { discard; }` for a crater, or
  `s.albedo = mix(dirty, clean, dreamt());`.
- `s.unshrouded = 1.0;` in a `surface` puts a sign over the fog, such as a noise that somebody heard.

Without a `Shroud3D` nothing of this is drawn or costs anything.
