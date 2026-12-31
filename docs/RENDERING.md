# Rendering

`mote-render` draws a `World` with wgpu. One code path serves Vulkan, Metal, DX12, WebGPU and
WebGL2. It never changes the world, so drawing can happen at any rate, or not at all.

```rust
let mut r = Renderer::new_headless(1280, 720)?;      // or new_for_surface(window, w, h, vsync).await
world.step(events);
r.after_tick(&world);                                // after every step: smooth motion, particle trails
text.begin_frame();                                  // before anything lays out text for this frame
let ui = ui.draw_lists(&world);
r.render(&world, &ui, &mut text, &View { alpha, ..Default::default() })?;
for (node, problem) in r.take_problems() { world.error("render", node, problem); }
r.capture()?; r.visible()?; r.pick(x, y)?;           // picture, what is on screen and where
r.invalidate("art/hero.png");                        // file changed; "" means all
```

Try a scene without a game: `cargo run -p mote-render --example shot -- my.scene out.png
debug=collision,names visible=1 eye=0,5,10,0,-20`.

## Seeing what is there

- `visible()` lists every node with uncovered pixels: bounds in design pixels, pixel count and share
  of the picture. `pick(x, y)` gives the node on top. Both read an id buffer that is only drawn when
  asked. UI counts as its `UILayer`.
- `View::debug`: `collision` (blue bodies, green areas, grey disabled), `rays`, `navigation`,
  `cameras`, `names`, `wireframe` (3D only). `View::camera_3d` and `camera_2d` look from elsewhere.
- `stats()`: draw calls, instances, triangles, lights and shadow maps of the last frame.

## Color

Colors in scenes are sRGB. 3D is computed in linear light, then goes through bloom, `exposure`, the
`tonemap` curve and dithering. 2D and UI blend in sRGB as browsers do, on top of 3D, and arrive on
screen exactly as written. Sky, fog and background colors also look as written under every curve.

## 2D

Draw order is canvas layer, then `z_index`, then tree order (or y with `y_sort_enabled`). Up to eight
images share a draw call; runs break at `multiply` blending, other shaders, and backdrop blur.
Missing images show a pink checker.
SVG images are drawn at up to four times their size; text inside SVG is not supported.

A `shader` on any Node2D:

```wgsl
// {"shader": "water.wgsl", "params": {"speed": 0.5, "tint": "#2080ff"}}
fn fragment(in: FragmentIn, color: vec4<f32>) -> vec4<f32> {
    let w = noise2(in.uv * 6.0 + in.time * params.speed);
    let c = sample_texture(in, in.texture_uv + (w - 0.5) * 0.1);
    return vec4<f32>(mix(c.rgb, params.tint.rgb, 0.4), c.a);
}
```

`color` is what would be drawn: sRGB, straight alpha. `in` has `uv`, `texture_uv`, `position`,
`world_position`, `screen_uv`, `size`, `time`, `region`. Helpers: `sample_texture`, `noise2`, `fbm2`,
`hash2`. Up to 16 params: numbers are `f32`, lists of 2 to 4 are vectors, colors `vec4<f32>`.

### Light and shadow in 2D

Lights appear once the scene has a `CanvasModulate`, whose color is the light that is everywhere.
`PointLight2D` shines `radius` pixels far. `DirectionalLight2D` is a sun; it shines along its own +y.

A light with `shadow_enabled` is stopped by occluders:

```
[TileMapLayer] Walls                 # solid tiles and slopes are occluders by themselves
[Sprite2D] Crate
  [LightOccluder2D] Shade
    polygon = [[-16, -16], [16, -16], [16, 16], [-16, 16]]
[PointLight2D] Lantern
  radius = 300
  shadow_enabled = true
  shadow_filter_smooth = 16
```

- `shadow_filter_smooth` is the size of the lamp in pixels. Shadows are sharp close to the edge that
  casts them and get softer behind it. 0 gives hard shadows.
- `shadow_color` is the light that is left inside shadows, and its alpha how strong it is. The default,
  transparent, leaves none.
- Light reaches `light_depth` pixels into an occluder, so that walls do not turn black at their edge.
  Use the size of what is seen of the wall. 0 lights nothing inside.
- An open line (`closed = false`) stops light too, but has no inside.
- A light only meets occluders whose `occluder_light_mask` shares a bit with its
  `shadow_item_cull_mask`.
- In a tile set, `"occluder": true` or `false` on a tile changes the default, and `light_depth` and
  `occluder_light_mask` hold for the whole set. `occlusion_enabled = false` on the layer turns it off.
- A light that is inside a wall shines from the wall's surface. A light inside a `LightOccluder2D`
  ignores that one, so a lamp can stand in its own body.
- Shadows are computed from the edges themselves, without shadow maps, so they stay smooth when lights
  move. A light with shadows costs many times one without: a driver without a graphics card needs 1.5
  to 2 ms for each at 1280 x 720, and 0.1 ms for a light without. Only lights in the picture count, and
  the cost grows with their area. A light sees at most 128 edges in one direction.

`games/lantern` is a complete example.

## 3D

- Metallic-roughness materials with normal, emission and occlusion maps, `mask`, `blend`, `add`,
  triplanar mapping. Equal meshes are drawn together, even with different colors, metallic,
  roughness and glow.
- Up to 4 suns; the first with `shadow_enabled` casts shadows, in three cascades over
  `shadow_max_distance`. Up to 1024 omni and spot lights in view. Up to 64 shadow map faces go to the
  nearest lights with shadows: a spot uses one, an omni six, so 64 spots or 10 omnis. The rest shine
  without shadows. All maps are drawn every frame; prefer spots, and short ranges.
- `shadow_kept` is for the many lamps of a house or a street that shall only stop at walls. Their maps hold what stands
  still, and are drawn again only when that changes or the lamp is carried on, at most two lamps in a frame; a lamp
  that is new gets its maps at once. People and moving things cast no shadow in them. The nearest 32 such lamps get
  maps, beside the 64 faces above.
- `lamp_shadow_only` on a mesh: it is not drawn and the sun ignores it, but lamps with shadows stop at it. A house that
  is cut open for the camera keeps its light inside with whole walls of this kind.
- `cloud_shadows` in the environment, 0 to 1, lets soft shadows of clouds drift over the land with the wind.
- `wetness` in the environment, 0 to 1, says how wet rain has made the world. The engine cannot know what is under a
  roof, so it changes nothing by itself: a shader reads it as `g.wind.w`, darkens and smooths what the rain reaches,
  and lets puddles grow.
- The last step of the picture can be graded: `contrast`, `saturation`, `shadow_tint` and `light_tint` (their
  brightness does not matter, only the color), `vignette`, `sharpness`, which clears fine lines without bright rims,
  and `grain`, as of film. All of them cost next to nothing. Finer edges cost more: `msaa` and `scale_3d` above 1. The
  latter stops at the pixels of a 4K screen, and is the first thing `Renderer::detail` takes away. On a dense screen, such as
  Apple's Retina with two real pixels for each of the system, 3D is drawn at no more than one and a half for each, and enlarged.
  The interface keeps every pixel.
- The sky lights the scene and shows in reflections. `physical` follows the first sun.
- A `gradient` sky can show weather: `sky_clouds` (0.3 a fine day, 1 a closed ceiling), `sky_sun` (the disc and glow of the first
  sun, or a moon when that is weak) and `sky_stars`. For a wide view set `fog_sky` to 1: haze then has the color of the
  sky behind it, warm near a low sun, and turns near hills bluer before far ones get pale. A clear day is a `fog_density` around 0.0001.
- `show` in the environment draws `color` or `normals` instead of light, for making pictures of models.
- `ssao_intensity` darkens ambient light in corners, not direct light.
- `blend` and `add` materials are sorted by their centers and cast no shadows.
- A `BoneAttachment3D` directly under a `Model3D` follows the bone `bone_name`, and what is under it
  goes along: a sword in a hand (`RightGrip`, see [animation packs](ANIMATION_PACKS.md)), a hat, an `Area3D` that hits. It moves after the physics of a tick.
- Human characters can play the moves of [animation packs](ANIMATION_PACKS.md).
- The picture is computed relative to a point near the camera, so nothing trembles far from the
  middle of the world. Positions themselves have 32 bits: at 20 km they come in steps of 2 mm, at
  100 km of 8 mm. Slow movement gets uneven there; see [ENGINE.md](ENGINE.md).
- Particles are computed from time and seed alone, so rewinding shows the same picture. So are the pieces of a
  `Debris3D`. Holes in meshes, debris and what a blast needs: `BREAKING.md`.

A `shader` in a material, with an optional `displace` for vertices:

```wgsl
fn surface(in: SurfaceIn, base: Surface) -> Surface {
    var s = base;
    s.albedo = mix(s.albedo, params.snow.rgb, smoothstep(0.6, 0.8, in.normal.y));
    s.roughness = 0.9;
    return s;
}
fn displace(position: vec3<f32>, normal: vec3<f32>, uv: vec2<f32>, time: f32) -> vec3<f32> {
    return position + normal * sin(position.x * 4.0 + time) * 0.05;
}
```

On a model of a file, `"keep": true` leaves its colors and images as they are and only adds the shader, whose
`base` then holds them: snow on every cart, whatever it is painted with.

Colors are linear here. `SurfaceIn`: `world_position`, `local_position`, `normal`, `view`, `uv`,
`color`, `screen_uv`, `depth`, `time`, `custom` (values of the instance), `mark` (see `Land.Mark`). `Surface`: `albedo`, `alpha`, `metallic`, `roughness`, `normal`,
`emission`, `occlusion`, `specular`, `veil`, `unshrouded`, `mirror`. Helpers: `noise3`, `fbm3`, `hash3`, `plane_noise`, `plane_fbm`,
and `dreamt()` for places under a fog of war that are only remembered (`SHROUD.md`).

`mirror` is for still water, wet floors and polished stone: above 0 the surface shows the things that stand behind it upside
down, and the sky where there are none. The number is the part of the light that comes back when one looks straight at it
(water 0.02, clearer to the eye with 0.1); at a flat angle it is more by itself. It needs `"transparency": "blend"`.
`roughness` blurs only the sky, and only solid things on the screen can be mirrored. While a thing with such a shader is in
sight, the solid things are drawn in a pass of their own and copied once; no other scene pays for it.

A `surface` of leaves or grass should work out its `alpha` first and return at once where that is 0: most of such a card is air, and what
follows, light and fog included, is then left out. Images that a material does not name cost nothing.

Noise is costly when a graphics card works it out for every pixel, so `noise3` and the two in the plane look it up in
textures drawn once at the start. One look-up each: prefer them to noise of your own made from `hash3`. `plane_noise(p)`
is cheaper than `noise3` where two dimensions are enough and repeats after 256 units. `plane_fbm(p)` is four layers for
the price of one and repeats after 125. Far from the middle of a great land a place is only known to a millimetre or
two; `plane_noise_at(c, l)` and `plane_fbm_at(c, l)` take it in two parts, `c` where a tile begins and `l` the metres on it. Displaced meshes are culled by their
original bounds, and their normals stay.

`displace` works in the mesh's own space. `place_in_world(position)` tells where a point stands in the world,
and `push(metres)` turns a way in the world into one to add to `position`, whatever the turn and size of the
instance. `wind(at, time)`, 0 to 1, is how hard a gust blows at a place of the world: long uneven waves that
travel with the environment's `wind_direction` and `wind_speed` (`g.wind.xy`, metres a second along x and z).
When the wind changes, gusts and clouds go on from where they are.

Pushing a plant aside by metres makes it longer, and a low one leaves the ground on the other side. `bent(way, angle, up)`
bends it over its root instead: it gives the metres to add for a point `up` (0 to 1) the plant when its tip turns by
`angle` towards `way`, a direction of length 1 along x and z. The plant keeps its length and at least 0.6 of its height
above the ground, however large the angle, also uphill. It needs the plant's height and the slope of the ground: the plants
of `Land` and the files of its example `plants` have them, other meshes bring them in `shades`. Give a storm more shaking
rather than more bending, and brighten the blades in `surface` by the same gust, and one sees it run over a meadow:

```wgsl
fn displace(position: vec3<f32>, normal: vec3<f32>, uv: vec2<f32>, time: f32) -> vec3<f32> {
    let gust = wind(place_in_world(position), time);
    let shake = 0.06 * sin(time * 3.0 + position.x);
    return position + push(bent(normalize(g.wind.xy + 1e-4), 1.4 * (1.0 - exp(-gust)) + shake, uv.y));
}
```

`revealed(at)`, 0 to 1, tells how much a place of the world hides what should stay in sight:
`Camera3D.reveal` lists up to 16 places as `[x, y, z, radius]`. Leaves over somebody's head open with it, and
their shadow stays whole, unless `reveal_light` lets some of the sun through:

```wgsl
fn surface(in: SurfaceIn, base: Surface) -> Surface {
    var s = base;
    s.alpha = min(s.alpha, 1.0 - revealed(in.world_position) * step(0.15, noise3(in.world_position * 9.0)));
    return s;
}
```

For a whole wall or roof that thins out like mist, set `s.veil`: 0 is solid, 1 is gone, and everything between is
smooth, without dots. Only the nearest layer of what is veiled stays as a trace, so the inside of a house does not
shine through its own roof. `hiding(at, reach)` fits it: 1 and more in the middle of an opening, falling softly to 0
at `reach` (up to 4) times the radius, and openings near each other flow together. The veil works within four radii
of a place in `Camera3D.reveal`; the shadow stays whole.

```wgsl
fn surface(in: SurfaceIn, base: Surface) -> Surface {
    var s = base;
    let cloud = noise3(in.world_position * 0.5) - 0.5;
    s.veil = 0.92 * smoothstep(0.1, 0.6, hiding(in.world_position, 3.0) + 0.5 * cloud);
    return s;
}
```

A line `#include "shaders/shared.wgsl"` adds another file of the project, for functions that several shaders
use. Each file is added once, whoever asks for it, and a change to it renews all shaders that include it.

Materials with `"transparency": "blend"` or `"add"` can ask what is behind them.
`distance_behind(in)` is the distance along the line of sight to the solid thing behind the surface, in
metres. `scene_depth(screen_uv)` is the distance of the nearest solid thing from the camera plane, on
the same scale as `in.depth`. Both are very large where there is only sky. While such a material is in
view, solid things are drawn once more to measure them. Water with a soft shore, foam and depth:

```wgsl
// {"shader": "water.wgsl", "transparency": "blend",
//  "params": {"deep": "#0b3f52", "murk": 0.8, "shore": 0.25}}
fn surface(in: SurfaceIn, base: Surface) -> Surface {
    var s = base;
    let through = distance_behind(in);             // water on the line of sight
    let deep = through * max(in.view.y, 0.05);     // water straight down
    let p = in.world_position.xz * 1.5;
    let t = in.time * 0.6;
    let h = fbm3(vec3<f32>(p.x + t, p.y, t));
    s.normal = normalize(vec3<f32>(h - fbm3(vec3<f32>(p.x + t + 0.2, p.y, t)), 1.0, h - fbm3(vec3<f32>(p.x + t, p.y + 0.2, t))));
    let foam = (1.0 - smoothstep(0.0, params.shore, deep)) * smoothstep(0.35, 0.6, noise3(vec3<f32>(p * 3.0, t * 2.0)));
    s.albedo = mix(params.deep.rgb, vec3<f32>(1.0), foam * 0.8);
    s.roughness = 0.08 + foam;
    s.alpha = max(1.0 - exp(-through * params.murk), foam * 0.8) * smoothstep(0.0, params.shore * 0.3, deep);
    return s;
}
```

Shader errors name the file and line of the project; the last version that compiled stays in use.

### The camera as glass and film

`Camera3D.lens` makes the camera a real one, with depth of field, the faults of its glass, film and grain. Empty, as it is
by default, none of it runs. `mote api lens` lists the fields.

```csharp
camera.Fov = Mathf.RadToDeg(2 * Mathf.Atan(24f / 2 / 50));   // 50 mm on 35 mm film, whose picture is 24 mm high
camera.Lens = new Dictionary<string, Variant> { ["f_stop"] = 2, ["focus"] = 4.5, ["film"] = "mono", ["grain"] = 0.3, ["aspect"] = 1.5 };
```

- The blur is that of a thin lens: it follows from `f_stop`, `focus`, `fov` and `film_height`, so a large film and a long lens
  blur as they do in life. Something sharp keeps its edge before a blurred background. What is transparent has the
  blur of the solid thing behind it.
- With an `aspect` the middle of the window is the picture on the film and the rest stays black. `film_height` is then the
  height of that part: with a frame lower than the window, set `fov` from the height of the whole window.
- Order: blur, exposure and the environment with its tone curve, then bend, fringes, softness, halation, corners, film, grain. The
  environment has a vignette and a grain of its own; leave those out beside a film.
- The free camera of the tools never has it. It costs a pass for depths, and one to eight for the picture.

`Display.TakePicture(aspect, height)` lets a player keep the picture: drawn again in that size without the interface
and with full detail, as a PNG in their folder for pictures. `Display.PicturesTaken()` tells when it is there, and where.

## Big models

Nothing to do for these; they work with every `.glb`, `.gltf` and `.mesh` file as it is.

- **Far away, models are simpler.** Each large mesh is cut into pieces of at most 12,000 triangles, and each
  piece has versions with fewer. One is chosen by how large its error would be on the screen:
  `render.model_error = 1.0` pixels in `mote.toml`, 0 for always everything.
  `lod_bias` of a node, as in Godot, makes it keep detail for longer (above 1) or shorter. Leaves
  become fewer and larger, so trees stay full. Physics always uses the whole mesh.
  In a `.mesh` file nothing is mixed across a seam, because a shader may read anything out of its colors and `uv`.
  A mesh made by a script gets no such versions, but it or a `.mesh` file can bring its own: put what is always seen first and the fine parts
  last, such as the single tiles of a roof, and say `"far": [{"count": 3000, "off": 0.04}]`. From where 0.04
  metres are less than `model_error` pixels, only the first 3000 indices are drawn. With `"indices": [...]` in place
  of `count` other triangles are drawn there, for shapes that must be simpler as a whole, such as the plants which
  the example `plants` of mote-land writes.
  Shadow maps take the simpler version sooner, from 2.5 times that error.
- **Pieces that repeat are cheap.** The same mesh in many nodes, or written several times into one file,
  is kept once and drawn together.
- **Soft shade is worked out once** for models named in `mote.toml`: corners, eaves and the ground under
  things get less light from the sky, not less sun. It is kept for each vertex, so a large flat face with corners
  only at its ends shows little of it. Meant for buildings and scenery, not for what moves its limbs.

```toml
[models]
simpler = true                                # the versions for far away
shade = ["models/houses/*.glb", "models/corner.glb"]
shade_distance = 1.5                          # metres
```

`mote-import` works these out in the background with half of the processors, when a model is new or
changed, and keeps them in `.mote/models`. Until then the model is drawn as it is. An export waits for them
and packs them. `mote do model file=…` shows `triangles_far_away`.

### A trial: patches

Off by default, because it is not known yet on which graphics cards it pays.

- `render.patches = true` draws meshes of 800 triangles and more in patches of up to 96 that lie together and face the same
  way. Those that face away, lie outside the picture or are covered are left out, and in a long mesh each part of about 16 metres
  chooses its own version. The processor does that for each picture and gives the card one list, so it works
  on every card and with every shader. The picture stays the same. Not for skinned meshes and crowds.
- A shader with a function `displace` moves vertices, and nobody but its author knows how far. Its meshes
  get patches only when it says so: `const moves_at_most = 0.3;`, in metres.
- `render.depth_error = 2.0` lets shapes be that many times further off where only depths and normals are drawn. That pass is
  there for `ssao_intensity` and for shaders that read depths, and repeats every triangle of the picture.
  Corners may be shaded a little differently.

F9 in a test version compares these ways on the computer it runs on ([MEASURING.md](MEASURING.md)).

### Models that are too heavy

The versions above only help from some way off. `mote check` names every `.glb` with more than 4,000 triangles, and

```
mote slim models/shelf.glb models/crate.glb [error=0.0012]
```

makes it lighter for good. The finer shape is baked into the normal map: up close it looks as before. The surface moves by
at most this part of the model's size, thin pieces by less, and round ones stay round. Where the layout on the texture would
hold on to too many edges, the model gets a new one, and its color, roughness, light and normal pictures are painted again
from the finer model, about as sharp as they were. The file keeps a mark, so that nothing is made lighter twice: whoever makes the
model with a script runs `mote slim` as its last step. Keep the finer file or its script, because there is no way back. Models whose
shape changes by morph targets are left alone.

`mote do perf` and the command `heavy` of the example `drive` list what the triangles of the last picture went into.

## Materials of glTF files

Base color, metallic, roughness, normal, occlusion and emission with their textures, `MASK` and `BLEND`,
double-sided, and of the extensions `KHR_materials_unlit`, `KHR_materials_emissive_strength`,
`KHR_materials_transmission` (glass: clear with full reflections, nothing is bent) and `KHR_texture_transform`
(offset and scale of the base color, used for all textures; no rotation). Others, such as clear coat, sheen or
iridescence, are left out unless the file calls them required, which is an error. No Draco, meshopt or Basis.

## Limits

- The features above work on WebGL2 too. It only uses what WebGL2 has: no compute, no storage
  buffers, bulk data in float textures. Four samples of MSAA at most there.
- In a browser use the `_async` functions, and call `recover().await` when `is_lost()`. Native
  programs recover by themselves in `render`.
- `Renderer::detail` takes 3D work away on slow devices (`Detail::LEVELS`: resolution, MSAA, ambient occlusion,
  size, number and reach of the sun's shadow maps, simpler shapes). Players choose the level by themselves; a game can fix
  it with `tree.set_detail`, in C# `Engine.Detail` (0 everything, 4 the least, -1 as the computer allows), and pictures
  without a window follow that too. On a desktop the aim is 50 pictures a second. Steps down that do not make frames
  shorter are taken back, and after three pictures in a row of over 100 ms everything goes at once and comes back step by
  step. The web page starts at level 3 on phones. It takes more away while half of the frames take
  over 40 ms and drawing, not the game, is what takes them, and gives it back when there is time again.
- A WebGL context that was taken away and given back needs `recover_on(canvas)`, because nothing of the old one works.
- Shadow maps of the sun begin where the nearest visible thing is, so a camera high above the ground wastes none on air,
  and reach at least twice as far, even beyond `shadow_max_distance`.
  They draw shapes as coarse as their texels allow, and nothing smaller than one. `Stats` has the triangles that go into
  them, `Renderer::memory` the megabytes on the graphics card.
- `shadow_resolution` is limited to half of the largest texture.
- One sun casts shadows. Reflections of the scene itself only through `Surface.mirror`, of what is on the screen.

## Tests

`cargo test -p mote-render` needs any Vulkan, Metal, DX12 or GL driver; Mesa's llvmpipe is enough.
Golden images in `crates/mote-render/tests/golden` are compared by 8 x 8 block averages.
`MOTE_UPDATE_GOLDEN=1` writes new ones; look at them before keeping them.
