// Meshes: vertex stages, the default surface, and what each pass writes.

struct Material {
    uv: vec4<f32>,       // scale, offset
    a: vec4<f32>,        // alpha cutoff (0 off), normal scale, unshaded, triplanar
    b: vec4<f32>,        // has normal map, translucent, most light of lamps, which images it has: 1 albedo, 2 orm, 8 emission, 16 occlusion
}
//PARAMS
@group(1) @binding(0) var<uniform> mat: Material;
@group(1) @binding(1) var<uniform> params: Params;
@group(1) @binding(2) var albedo_tex: texture_2d<f32>;
@group(1) @binding(3) var orm_tex: texture_2d<f32>;       // green roughness, blue metallic
@group(1) @binding(4) var normal_tex: texture_2d<f32>;
@group(1) @binding(5) var emission_tex: texture_2d<f32>;
@group(1) @binding(6) var occlusion_tex: texture_2d<f32>;
@group(1) @binding(7) var material_smp: sampler;

/// What a project's `surface` function gets.
struct SurfaceIn {
    world_position: vec3<f32>,
    /// Position before the node's transform.
    local_position: vec3<f32>,
    /// Unit vector out of the surface, without the normal map.
    normal: vec3<f32>,
    /// Unit vector to the camera.
    view: vec3<f32>,
    uv: vec2<f32>,
    /// Vertex color.
    color: vec4<f32>,
    screen_uv: vec2<f32>,
    /// Distance from the camera plane in metres.
    depth: f32,
    time: f32,
    /// Values of the instance: for crowds metres walked, speed, pose and seed.
    custom: vec4<f32>,
    /// How marked this place of a landscape is, 0 to 1, see `Land.Mark`. 0 on everything else.
    mark: f32,
}
/// What it returns. `base` comes filled in from the material.
struct Surface {
    albedo: vec3<f32>,
    alpha: f32,
    metallic: f32,
    roughness: f32,
    /// World space.
    normal: vec3<f32>,
    emission: vec3<f32>,
    occlusion: f32,
    /// Part of the reflections that is left, 1 unless changed. Thin leaves seen against the light need less.
    specular: f32,
    /// How far it thins out like mist, 0 to 1, so that one sees what is behind. Only the foremost layer is left as a
    /// trace over it. For things that hide what `Camera3D.reveal` names; costs nothing where it is 0.
    veil: f32,
    /// 1: a `Shroud3D` does not cover it. For signs that belong to the player and not to the land, such as a noise somebody heard.
    unshrouded: f32,
    /// Above 0 it mirrors what stands around it, as still water and polished stone do: the part of the light that comes
    /// back when one looks straight at it (water 0.02, clearer to the eye with 0.1), more at a flat angle. Only for
    /// `blend` materials, others mirror the sky. `roughness` blurs only the sky.
    mirror: f32,
}

/// Metres along the line of sight from this surface to the solid thing behind it.
fn distance_behind(in: SurfaceIn) -> f32 {
    let straight = max(dot(in.view, -g.forward.xyz), 1e-3);
    var far = scene_depth(in.screen_uv);
    if far < in.depth {
        // The edge of something in front, which covers only a part of this pixel.
        let d = g.viewport.zw;
        far = max(max(scene_depth(in.screen_uv + vec2<f32>(d.x, 0.0)), scene_depth(in.screen_uv - vec2<f32>(d.x, 0.0))), max(scene_depth(in.screen_uv + vec2<f32>(0.0, d.y)), scene_depth(in.screen_uv - vec2<f32>(0.0, d.y))));
    }
    return max(far - in.depth, 0.0) / straight;
}

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) color: vec4<f32>,
    @location(14) shade: vec4<f32>,      // light from all around
}
struct InstanceIn {
    @location(7) m0: vec4<f32>,
    @location(8) m1: vec4<f32>,
    @location(9) m2: vec4<f32>,
    @location(10) albedo: vec4<f32>,
    @location(11) emission: vec4<f32>,   // color, metallic
    @location(12) more: vec4<f32>,       // roughness, first three custom values
    @location(13) ids: vec4<u32>,        // pick id, first joint texel, bits of the last custom value, era: 1 now, 2 once
}
struct Varying {
    @builtin(position) @invariant pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) color: vec4<f32>,
    @location(5) local: vec3<f32>,
    @location(6) @interpolate(flat) albedo: vec4<f32>,
    @location(7) @interpolate(flat) emission: vec4<f32>,
    @location(8) @interpolate(flat) roughness: f32,
    @location(9) @interpolate(flat) id: u32,
    @location(10) @interpolate(flat) custom: vec4<f32>,
    @location(11) shade: vec2<f32>,      // light from all around, and how marked it is
    @location(12) @interpolate(flat) era: u32,
}
/// The same values as `SurfaceIn.custom`, for `displace`.
var<private> custom: vec4<f32>;
/// Rows of the matrix that places the mesh, for `place_in_world` and `push`.
var<private> placed: array<vec4<f32>, 3>;
/// A low plant: its height in metres of the mesh, and how much the ground under it rises for each metre along x and z.
/// See plants.rs of mote-land, or `shades` of a `.mesh`.
var<private> plant: vec3<f32>;

/// Where a point of the mesh is in the world, for `displace`.
fn place_in_world(position: vec3<f32>) -> vec3<f32> {
    let p = vec4<f32>(position, 1.0);
    return vec3<f32>(dot(placed[0], p), dot(placed[1], p), dot(placed[2], p)) + g.origin.xyz;
}
/// What to add to a position of the mesh so that it moves by `metres` in the world, for `displace`.
fn push(metres: vec3<f32>) -> vec3<f32> {
    let size = max(vec3<f32>(placed[0].x * placed[0].x + placed[1].x * placed[1].x + placed[2].x * placed[2].x, placed[0].y * placed[0].y + placed[1].y * placed[1].y + placed[2].y * placed[2].y, placed[0].z * placed[0].z + placed[1].z * placed[1].z + placed[2].z * placed[2].z), vec3<f32>(1e-6));
    return (placed[0].xyz * metres.x + placed[1].xyz * metres.y + placed[2].xyz * metres.z) / size;
}
/// Metres to add in the world to a point of a low plant that bends over its root towards `way` (length 1), for `push`.
/// `up` is how far the point is up the plant, 0 to 1, and `angle` how far its tip turns. The plant keeps its length, and
/// at least 0.6 of its height above the ground, also where that rises before it.
fn bent(way: vec2<f32>, angle: f32, up: f32) -> vec3<f32> {
    let high = plant.x * length(vec3<f32>(placed[0].y, placed[1].y, placed[2].y));
    let a = clamp(angle, 0.001, 1.35 / (1.0 + 1.3 * max(dot(plant.yz, way), 0.0)));
    let u = clamp(up, 0.0, 1.0);
    // A piece of a circle that begins upright.
    let aside = (1.0 - cos(a * u)) / a;
    return vec3<f32>(way.x * aside, sin(a * u) / a - u, way.y * aside) * high;
}

//USER

fn place(v: VertexIn, i: InstanceIn, skin: mat3x4<f32>) -> Varying {
    let time = g.camera.w;
    custom = vec4<f32>(i.more.yzw, bitcast<f32>(i.ids.z));
    placed = array<vec4<f32>, 3>(i.m0, i.m1, i.m2);
    plant = (v.shade.yzw - vec3<f32>(0.0, 128.0 / 255.0, 128.0 / 255.0)) * 4.0;
    // Rows of the matrices.
    let p0 = vec4<f32>(displace(v.position, v.normal, v.uv, time), 1.0);
    let p = vec4<f32>(dot(skin[0], p0), dot(skin[1], p0), dot(skin[2], p0), 1.0);
    let n = normal_of(skin[0].xyz, skin[1].xyz, skin[2].xyz, v.normal);
    let t = vec3<f32>(dot(skin[0].xyz, v.tangent.xyz), dot(skin[1].xyz, v.tangent.xyz), dot(skin[2].xyz, v.tangent.xyz));
    var o: Varying;
    o.world = vec3<f32>(dot(i.m0, p), dot(i.m1, p), dot(i.m2, p));
    o.normal = normal_of(i.m0.xyz, i.m1.xyz, i.m2.xyz, n);
    o.tangent = vec4<f32>(dot(i.m0.xyz, t), dot(i.m1.xyz, t), dot(i.m2.xyz, t), v.tangent.w);
    o.pos = g.view_proj * vec4<f32>(o.world, 1.0);
    o.uv = v.uv;
    o.color = v.color;
    // Low plants have their height where others have what a mark left; their mark is what is over 1 in the handedness.
    let low = v.shade.z < 1.0 || v.shade.w < 1.0;
    o.shade = vec2<f32>(v.shade.x, select(1.0 - v.shade.y, max(abs(v.tangent.w) - 1.0, 0.0), low));
    o.local = v.position;
    o.albedo = i.albedo;
    o.emission = i.emission;
    o.roughness = i.more.x;
    o.id = i.ids.x;
    o.custom = custom;
    o.era = i.ids.w;
    return o;
}
/// Normal under a matrix given by rows, right for uneven scales too.
fn normal_of(r0: vec3<f32>, r1: vec3<f32>, r2: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let c = vec3<f32>(dot(cross(r1, r2), n), dot(cross(r2, r0), n), dot(cross(r0, r1), n));
    // The cofactor matrix flips with the determinant.
    return normalize(c * sign(dot(cross(r0, r1), r2)) + vec3<f32>(0.0, 1e-12, 0.0));
}

@vertex
fn vs_main(v: VertexIn, i: InstanceIn) -> Varying {
    return place(v, i, mat3x4<f32>(vec4<f32>(1.0, 0.0, 0.0, 0.0), vec4<f32>(0.0, 1.0, 0.0, 0.0), vec4<f32>(0.0, 0.0, 1.0, 0.0)));
}
@vertex
fn vs_skinned(v: VertexIn, @location(5) joints: vec4<u32>, @location(6) weights: vec4<f32>, i: InstanceIn) -> Varying {
    var m = mat3x4<f32>(vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0));
    for (var k = 0; k < 4; k++) {
        let at = i.ids.y + joints[k] * 3u;
        let w = weights[k];
        m[0] += textureLoad(joint_tex, texel(at), 0) * w;
        m[1] += textureLoad(joint_tex, texel(at + 1u), 0) * w;
        m[2] += textureLoad(joint_tex, texel(at + 2u), 0) * w;
    }
    return place(v, i, m);
}

/// Coordinates of a material projected along the axes. What the origin adds is taken by its
/// fraction, which is exact enough far away too.
fn triplanar(p: vec3<f32>) -> vec3<f32> {
    let s = vec3<f32>(mat.uv.xy, mat.uv.x);
    return p * s + fract(g.origin.xyz * s);
}
/// A material image, by uv or projected along the three axes. White without looking where the material has none.
fn sample_material(which: u32, t: texture_2d<f32>, uv: vec2<f32>, p: vec3<f32>, n: vec3<f32>) -> vec4<f32> {
    if (u32(mat.b.w) & which) == 0u { return vec4<f32>(1.0); }
    if mat.a.w > 0.5 {
        let w3 = pow(abs(n), vec3<f32>(4.0));
        let w = w3 / (w3.x + w3.y + w3.z);
        let q = triplanar(p);
        return textureSample(t, material_smp, vec2<f32>(q.z, -q.y) + mat.uv.zw) * w.x + textureSample(t, material_smp, q.xz + mat.uv.zw) * w.y + textureSample(t, material_smp, vec2<f32>(q.x, -q.y) + mat.uv.zw) * w.z;
    }
    return textureSample(t, material_smp, uv);
}

fn surface_of(v: Varying, front: bool) -> Surface {
    let uv = v.uv * mat.uv.xy + mat.uv.zw;
    let gn = normalize(v.normal) * select(-1.0, 1.0, front);
    let albedo = sample_material(1u, albedo_tex, uv, v.world, gn) * v.albedo * v.color;
    let orm = sample_material(2u, orm_tex, uv, v.world, gn);
    var s: Surface;
    s.albedo = albedo.rgb;
    s.alpha = albedo.a;
    s.metallic = v.emission.w * orm.b;
    s.roughness = v.roughness * orm.g;
    s.emission = v.emission.rgb * sample_material(8u, emission_tex, uv, v.world, gn).rgb;
    s.occlusion = sample_material(16u, occlusion_tex, uv, v.world, gn).r * v.shade.x;
    s.specular = 1.0;
    s.veil = 0.0;
    s.unshrouded = 0.0;
    s.mirror = 0.0;
    s.normal = gn;
    if mat.b.x > 0.5 {
        if mat.a.w > 0.5 {
            // Whiteout blending of the three projections.
            let w3 = pow(abs(gn), vec3<f32>(4.0));
            let w = w3 / (w3.x + w3.y + w3.z);
            let q = triplanar(v.world);
            let x = (textureSample(normal_tex, material_smp, vec2<f32>(q.z, -q.y) + mat.uv.zw).xy * 2.0 - 1.0) * mat.a.y;
            let y = (textureSample(normal_tex, material_smp, q.xz + mat.uv.zw).xy * 2.0 - 1.0) * mat.a.y;
            let z = (textureSample(normal_tex, material_smp, vec2<f32>(q.x, -q.y) + mat.uv.zw).xy * 2.0 - 1.0) * mat.a.y;
            s.normal = normalize(gn + vec3<f32>(0.0, x.y, x.x) * w.x + vec3<f32>(y.x, 0.0, -y.y) * w.y + vec3<f32>(z.x, z.y, 0.0) * w.z);
        } else {
            let m = textureSample(normal_tex, material_smp, uv).xyz * 2.0 - 1.0;
            let t = normalize(v.tangent.xyz - gn * dot(gn, v.tangent.xyz) + vec3<f32>(1e-9, 0.0, 0.0));
            let b = cross(gn, t) * v.tangent.w;
            s.normal = normalize(t * m.x * mat.a.y + b * m.y * mat.a.y + gn * m.z);
        }
    }
    var in: SurfaceIn;
    in.world_position = v.world + g.origin.xyz;
    in.local_position = v.local;
    in.normal = gn;
    in.view = view_direction(v.world);
    in.uv = v.uv;
    in.color = v.color;
    in.screen_uv = v.pos.xy * g.viewport.zw;
    in.depth = view_depth(v.world);
    in.time = g.camera.w;
    in.custom = v.custom;
    in.mark = v.shade.y;
    known_at = in.world_position;
    looked_up = false;
    if READS_SHOWN { look_up(); }
    if v.era != 0u && (v.era == 1u) == (dreamt() > 0.5) { discard; return s; }
    return surface(in, s);
}

// A pixel that is thrown away still runs on to the end on some cards, so each `discard` is followed by a `return`.
@fragment
fn fs_main(v: Varying, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    var s = surface_of(v, front);
    // What thins out is drawn once more over the rest, see `fs_veil`. See-through things just fade.
    if mat.b.y > 0.5 { s.alpha *= 1.0 - s.veil; } else if s.veil > VEILED { discard; return vec4<f32>(0.0); }
    return shaded(v, s);
}

const VEILED: f32 = 0.004;
/// The foremost layer of what thins out, first only its depth, then its color over what is behind.
@fragment
fn fs_veil_depth(v: Varying, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let s = surface_of(v, front);
    if s.veil <= VEILED || s.veil >= 0.996 || s.alpha < mat.a.x { discard; return vec4<f32>(0.0); }
    return vec4<f32>(0.0);
}
@fragment
fn fs_veil(v: Varying, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let s = surface_of(v, front);
    if s.veil <= VEILED || s.veil >= 0.996 || s.alpha < mat.a.x { discard; return vec4<f32>(0.0); }
    return vec4<f32>(shaded(v, s).rgb, 1.0) * (1.0 - s.veil);
}

fn shaded(v: Varying, s: Surface) -> vec4<f32> {
    // Sparkling highlights: where the normal changes within a pixel, treat the surface as rougher.
    let dn = fwidth(s.normal);
    // Edges of holes: hard where a pixel is one sample, soft over a pixel where it is several.
    let edge = clamp((s.alpha - mat.a.x) / max(fwidth(s.alpha), 1e-3) + 0.5, 0.0, 1.0);
    let soft = mat.a.x > 0.0 && g.grid.z > 0.5;
    if select(s.alpha < mat.a.x, edge <= 0.0, soft) { discard; return vec4<f32>(0.0); }
    look_up();
    let bare = s.unshrouded > 0.5 || g.haze.x > 1.5;
    // Where nothing of the present is seen it needs no light.
    let lit = bare || shown.sight > 0.0 || shown.seen > 0.0;
    let alpha = select(1.0, clamp(s.alpha, 0.0, 1.0), mat.b.y > 0.5);
    // Clear things such as glass keep their full reflections, until they fade out entirely.
    let cover = min(alpha * 4.0, 1.0);
    var c = s.albedo * (alpha / max(cover, 1e-4));
    // Leaves and grass may be lit from the same side on both faces.
    var gn = normalize(v.normal);
    gn *= select(-1.0, 1.0, dot(gn, s.normal) > 0.0);
    if mat.a.z < 0.5 && lit {
        let view = view_direction(v.world);
        let metallic = clamp(s.metallic, 0.0, 1.0);
        let r0 = clamp(s.roughness, 0.045, 1.0);
        let r = min(sqrt(sqrt(min(r0 * r0 * r0 * r0 + min(dot(dn, dn) * 0.5, 0.18), 1.0))), 1.0);
        var sh: Shading;
        sh.n = s.normal;
        sh.v = view;
        sh.diffuse = c * (1.0 - metallic);
        sh.f0 = mix(vec3<f32>(0.04), s.albedo, metallic);
        sh.a2 = r * r * r * r;
        sh.shine = clamp(s.specular, 0.0, 1.0);
        sh.limit = mat.b.z;
        var ao = clamp(s.occlusion, 0.0, 1.0);
        if g.env.z > 0.5 {
            ao = min(ao, textureSampleLevel(ssao_tex, env_smp, v.pos.xy * g.viewport.zw, 0.0).a);
        }
        c = direct_light(sh, v.world, gn, v.pos.xy, view_depth(v.world));
        if s.mirror > 0.0 {
            // Its own reflections take the place of those of the sky.
            sh.shine = 0.0;
            var d = reflect(-view, s.normal);
            d = normalize(d - gn * min(dot(d, gn) - 0.02, 0.0));
            let back = s.mirror + (1.0 - s.mirror) * pow(1.0 - max(dot(s.normal, view), 0.0), 5.0);
            c = (c + ambient_light(sh, r, ao)) * (1.0 - back) + mirrored(v.world, d, r, v.pos.xy) * back;
        } else {
            c += ambient_light(sh, r, ao);
        }
    }
    c = c * cover + s.emission * alpha;
    if mat.b.y > 1.5 {
        // Additive: fog dims it instead of tinting it.
        let clear = select(max(shown.sight, shown.seen * 0.4), 1.0, bare);
        return vec4<f32>(c * (1.0 - fog_amount(v.world)) * clear, 0.0);
    }
    if g.haze.x > 2.5 { return vec4<f32>((s.normal * 0.5 + 0.5) * alpha, select(alpha, edge, soft)); }
    if g.haze.x > 1.5 { return vec4<f32>(s.albedo * alpha, select(alpha, edge, soft)); }
    c = fogged(c, v.world, alpha);
    if !bare { c = shrouded(c / max(alpha, 1e-4), s.albedo, s.normal, v.world + g.origin.xyz) * alpha; }
    return vec4<f32>(c, select(alpha, edge, soft));
}

/// Shadow maps, only for materials with holes.
@fragment
fn fs_shadow(v: Varying, @builtin(front_facing) front: bool) {
    let s = surface_of(v, front);
    if s.alpha < mat.a.x || s.veil > fract(52.9829189 * fract(dot(floor(v.pos.xy), vec2<f32>(0.06711056, 0.00583715)))) + VEILED { discard; }
}

/// Normal and depth, for ambient occlusion and `scene_depth`: the normal as a place on an unfolded
/// octahedron, what 16 bits leave of the depth, and the depth.
@fragment
fn fs_prepass(v: Varying, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let s = surface_of(v, front);
    if s.alpha < mat.a.x || s.veil > VEILED { discard; }
    let n = normalize(v.normal) * select(-1.0, 1.0, front);
    let o = n / (abs(n.x) + abs(n.y) + abs(n.z));
    let depth = view_depth(v.world);
    let coarse = unpack2x16float(pack2x16float(vec2<f32>(depth, 0.0))).x;
    return vec4<f32>(select((1.0 - abs(o.zx)) * select(vec2<f32>(-1.0), vec2<f32>(1.0), o.xz >= vec2<f32>(0.0)), o.xz, o.y >= 0.0), depth - coarse, coarse);
}

@fragment
fn fs_id(v: Varying, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let s = surface_of(v, front);
    if s.alpha < max(mat.a.x, 0.1) || s.veil > 0.5 || v.id == 0u { discard; }
    return unpack4x8unorm(v.id);
}

@fragment
fn fs_wire(v: Varying) -> @location(0) vec4<f32> {
    return vec4<f32>(mix(v.albedo.rgb, vec3<f32>(1.0), 0.35), 1.0);
}
