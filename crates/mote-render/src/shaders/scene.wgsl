// Shared by everything drawn into the 3D scene. Light values are linear.

struct Sun {
    dir: vec4<f32>,    // towards the light; w: casts shadows
    color: vec4<f32>,
}
struct Globals {
    view_proj: mat4x4<f32>,
    view: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    camera: vec4<f32>,       // position, time
    forward: vec4<f32>,      // looking direction, 1 for orthogonal
    viewport: vec4<f32>,     // size and inverse
    ambient: vec4<f32>,      // color with energy; w: 1 flat, 0 from the sky
    env: vec4<f32>,          // sky energy, last mip level, ssao, sky kind (0 color, 1 gradient, 2 physical)
    fog: vec4<f32>,          // color, density
    fog_height: vec4<f32>,   // height, thickness, shadow distance, texel of the shadow atlas
    sky_top: vec4<f32>,      // color, clouds
    sky_horizon: vec4<f32>,  // color, stars
    ground: vec4<f32>,       // color, disc of the sun
    counts: vec4<u32>,       // suns, then light grid x, y, z
    grid: vec4<f32>,         // depth slice = log2(depth) * x + y; z 1: alpha says how many samples of a pixel are covered; w: Camera3D.reveal_light
    haze: vec4<f32>,         // x: fog takes the color of the sky, 2 shows colors, 3 normals; yz: metres the wind has blown
    origin: vec4<f32>,       // all other positions count from here
    wind: vec4<f32>,         // metres per second along x and z, cloud shadows, wetness
    suns: array<Sun, 4>,
    cascades: array<mat4x4<f32>, 3>,
    cascade_info: array<vec4<f32>, 3>,  // end distance, size of a texel in metres
    reveal: array<vec4<f32>, 16>,       // places that should stay in sight, with a radius
    open: array<vec4<f32>, 4>,          // how far each of them is open
    shroud: vec4<f32>,         // where the map of a Shroud3D begins, one over its size, strength (0: there is none)
    shroud_dark: vec4<f32>,    // color of what nobody knows, light left on what is out of sight
    shroud_past: vec4<f32>,    // light of what is remembered, color left in it
    shroud_more: vec4<f32>,    // color left on what is out of sight, metres that the borders fray, height of the node, lights
}
@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var joint_tex: texture_2d<f32>;
@group(0) @binding(2) var solid_tex: texture_2d<f32>;   // see fs_prepass; empty in other passes than the last
// Noise worked out beforehand, see noise.wgsl.
@group(0) @binding(3) var noise_grid: texture_2d<f32>;
@group(0) @binding(4) var noise_layers: texture_2d<f32>;
@group(0) @binding(5) var noise_smp: sampler;
@group(0) @binding(6) var shroud_tex: texture_2d<f32>;  // in sight, seen before, remembered
@group(0) @binding(7) var shroud_smp: sampler;

/// What the side whose view is shown knows of a place, 0 to 1 each. Without a `Shroud3D` everything is in sight.
struct Known {
    sight: f32,
    seen: f32,
    memory: f32,
}
/// For the pixel that is being drawn, see `known`.
var<private> shown: Known;
/// Where that pixel is, and whether `shown` is about it yet. Looking it up waits until it is needed: much of what is drawn is
/// a hole between leaves.
var<private> known_at: vec3<f32>;
var<private> looked_up: bool;
fn look_up() {
    if looked_up { return; }
    shown = known(known_at);
    looked_up = true;
}

@group(2) @binding(0) var light_tex: texture_2d<f32>;
@group(2) @binding(1) var grid_tex: texture_2d<f32>;
@group(2) @binding(2) var shadow_tex: texture_depth_2d;
@group(2) @binding(3) var shadow_smp: sampler_comparison;
@group(2) @binding(4) var env_tex: texture_2d<f32>;
@group(2) @binding(5) var irradiance_tex: texture_2d<f32>;
@group(2) @binding(6) var env_smp: sampler;
// Alpha is the ambient occlusion. While something mirrors the scene, see-through things find the light of all that is
// solid in the rest, and it is as large as the picture.
@group(2) @binding(7) var ssao_tex: texture_2d<f32>;

const PI: f32 = 3.14159265;

fn texel(i: u32) -> vec2<i32> {
    return vec2<i32>(i32(i % 1024u), i32(i / 1024u));
}

/// Place in the sky textures, with more rows near the horizon.
fn sky_uv(d: vec3<f32>) -> vec2<f32> {
    let e = asin(clamp(d.y, -1.0, 1.0)) / (PI * 0.5);
    return vec2<f32>(atan2(d.x, -d.z) / (2.0 * PI) + 0.5, 0.5 - 0.5 * sign(e) * sqrt(abs(e)));
}
fn sky_gradient(d: vec3<f32>, top: vec3<f32>, horizon: vec3<f32>, ground: vec3<f32>) -> vec3<f32> {
    if d.y >= 0.0 {
        return mix(horizon, top, pow(d.y, 0.55));
    }
    return mix(horizon, ground, 1.0 - exp(d.y * 9.0));
}

/// 3 x 3 or 5 x 5 texel filter out of few hardware samples (Castaño, "Shadow Mapping Summary").
fn shadow_tap(uv: vec2<f32>, z: f32) -> f32 {
    return textureSampleCompareLevel(shadow_tex, shadow_smp, uv, z);
}
fn shadow_soft(uv: vec2<f32>, z: f32) -> f32 {
    let inv = 1.0 / vec2<f32>(textureDimensions(shadow_tex));
    let p = uv / inv;
    let base = floor(p + 0.5);
    let s = p.x + 0.5 - base.x;
    let t = p.y + 0.5 - base.y;
    let b = (base - 0.5) * inv;
    let uw = vec3<f32>(4.0 - 3.0 * s, 7.0, 1.0 + 3.0 * s);
    let vw = vec3<f32>(4.0 - 3.0 * t, 7.0, 1.0 + 3.0 * t);
    let u = vec3<f32>((3.0 - 2.0 * s) / uw.x - 2.0, (3.0 + s) / 7.0, s / uw.z + 2.0) * inv.x;
    let v = vec3<f32>((3.0 - 2.0 * t) / vw.x - 2.0, (3.0 + t) / 7.0, t / vw.z + 2.0) * inv.y;
    var sum = 0.0;
    sum += uw.x * vw.x * shadow_tap(b + vec2<f32>(u.x, v.x), z);
    sum += uw.y * vw.x * shadow_tap(b + vec2<f32>(u.y, v.x), z);
    sum += uw.z * vw.x * shadow_tap(b + vec2<f32>(u.z, v.x), z);
    sum += uw.x * vw.y * shadow_tap(b + vec2<f32>(u.x, v.y), z);
    sum += uw.y * vw.y * shadow_tap(b + vec2<f32>(u.y, v.y), z);
    sum += uw.z * vw.y * shadow_tap(b + vec2<f32>(u.z, v.y), z);
    sum += uw.x * vw.z * shadow_tap(b + vec2<f32>(u.x, v.z), z);
    sum += uw.y * vw.z * shadow_tap(b + vec2<f32>(u.y, v.z), z);
    sum += uw.z * vw.z * shadow_tap(b + vec2<f32>(u.z, v.z), z);
    return sum / 144.0;
}

/// Light that reaches a point from the first sun.
fn sun_shadow(p: vec3<f32>, n: vec3<f32>, depth: f32) -> f32 {
    let end = g.fog_height.z;
    if depth >= end { return 1.0; }
    let slope = 1.0 - max(dot(n, g.suns[0].dir.xyz), 0.0);
    var i = 0;
    if depth > g.cascade_info[0].x { i = 1; }
    if depth > g.cascade_info[1].x { i = 2; }
    let info = g.cascade_info[i];
    let q = g.cascades[i] * vec4<f32>(p + n * info.y * (0.8 + 2.2 * slope), 1.0);
    var lit = shadow_soft(q.xy, q.z);
    // Blend into the next cascade, and out at the end.
    let start = info.x * 0.88;
    if depth > start {
        let k = (depth - start) / (info.x - start);
        var next = 1.0;
        if i < 2 && info.x < end {
            let q2 = g.cascades[i + 1] * vec4<f32>(p + n * g.cascade_info[i + 1].y * (0.8 + 2.2 * slope), 1.0);
            next = shadow_soft(q2.xy, q2.z);
        }
        lit = mix(lit, next, k);
    }
    return lit;
}

/// One face of a spot or omni light. Texels: 4 of world to clip matrix, then its place in the atlas. `quick`: for the many
/// lamps with kept maps.
fn local_shadow(first: u32, p: vec3<f32>, quick: bool) -> f32 {
    let m = mat4x4<f32>(textureLoad(light_tex, texel(first), 0), textureLoad(light_tex, texel(first + 1u), 0), textureLoad(light_tex, texel(first + 2u), 0), textureLoad(light_tex, texel(first + 3u), 0));
    let place = textureLoad(light_tex, texel(first + 4u), 0);
    let c = m * vec4<f32>(p, 1.0);
    if c.w <= 0.0 { return 1.0; }
    let ndc = c.xyz / c.w;
    let texel = 1.0 / vec2<f32>(textureDimensions(shadow_tex));
    let edge = texel * 3.0;
    let uv = clamp(place.xy + (ndc.xy * vec2<f32>(0.5, -0.5) + 0.5) * place.zw, place.xy + edge, place.xy + place.zw - edge);
    if quick {
        let d = texel * 0.75;
        return 0.25 * (shadow_tap(uv - d, ndc.z) + shadow_tap(uv + vec2<f32>(d.x, -d.y), ndc.z) + shadow_tap(uv + vec2<f32>(-d.x, d.y), ndc.z) + shadow_tap(uv + d, ndc.z));
    }
    return shadow_soft(uv, ndc.z);
}

fn cube_face(d: vec3<f32>) -> u32 {
    let a = abs(d);
    if a.x >= a.y && a.x >= a.z { return select(1u, 0u, d.x > 0.0); }
    if a.y >= a.z { return select(3u, 2u, d.y > 0.0); }
    return select(5u, 4u, d.z > 0.0);
}

struct Shading {
    n: vec3<f32>,
    v: vec3<f32>,
    diffuse: vec3<f32>,
    f0: vec3<f32>,
    a2: f32,        // roughness to the fourth
    k: f32,
    /// Part of the reflections that is left.
    shine: f32,
    /// Most light of all lamps together, 0 for no limit.
    limit: f32,
}

/// Diffuse and specular of one light, for light of strength 1 from `l`. A white matte surface
/// facing the light returns 1.
fn brdf(s: Shading, l: vec3<f32>) -> vec3<f32> {
    let nl = dot(s.n, l);
    if nl <= 0.0 { return vec3<f32>(0.0); }
    let h = normalize(l + s.v);
    let nv = max(dot(s.n, s.v), 1e-3);
    let nh = clamp(dot(s.n, h), 0.0, 1.0);
    let lh = clamp(dot(l, h), 0.0, 1.0);
    let d = nh * nh * (s.a2 - 1.0) + 1.0;
    // GGX with the height correlated Smith term; pi cancels against the light's unit.
    let spec = s.a2 / (d * d) * 0.5 / (nl * sqrt(nv * nv * (1.0 - s.a2) + s.a2) + nv * sqrt(nl * nl * (1.0 - s.a2) + s.a2));
    let f = (s.f0 + (1.0 - s.f0) * pow(1.0 - lh, 5.0)) * s.shine;
    return (s.diffuse * (1.0 - f) + f * min(spec, 200.0)) * nl;
}

/// All direct light at a point.
fn direct_light(s: Shading, p: vec3<f32>, geometric_n: vec3<f32>, frag: vec2<f32>, depth: f32) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    for (var i = 0u; i < g.counts.x; i++) {
        let sun = g.suns[i];
        var c = brdf(s, sun.dir.xyz);
        if sun.dir.w > 0.0 && any(c > vec3<f32>(0.0)) {
            c *= mix(sun_shadow(p, geometric_n, depth), 1.0, lifted(p));
        }
        if i == 0u && g.wind.z > 0.0 { c *= 1.0 - g.wind.z * cloud(p + g.origin.xyz); }
        sum += c * sun.color.rgb;
    }
    let slice = u32(clamp(log2(max(depth, 1e-4)) * g.grid.x + g.grid.y, 0.0, f32(g.counts.w) - 1.0));
    let tile = min(vec2<u32>(frag * g.viewport.zw * vec2<f32>(g.counts.yz)), g.counts.yz - 1u);
    let cell = textureLoad(grid_tex, texel(tile.x + (tile.y + slice * g.counts.z) * g.counts.y), 0);
    let first = u32(cell.x);
    var lamps = vec3<f32>(0.0);
    // How much light falls on it, whatever color it has itself.
    var falls = 0.0;
    for (var i = 0u; i < u32(cell.y); i++) {
        let packed = textureLoad(grid_tex, texel(first + i / 4u), 0);
        let at = u32(packed[i % 4u]);
        let a = textureLoad(light_tex, texel(at), 0);      // position, range
        let to = a.xyz - p;
        let dist = length(to);
        if dist >= a.w { continue; }
        let l = to / max(dist, 1e-4);
        let b = textureLoad(light_tex, texel(at + 1u), 0); // color, first shadow face or -1
        let d = textureLoad(light_tex, texel(at + 2u), 0); // direction, cosine of the outer angle or -2
        let e = textureLoad(light_tex, texel(at + 3u), 0); // 1 / (inner - outer cosine), texel size at 1 m, radius of the lamp, 1 for kept maps
        // Falls like 1 / distance and reaches zero at the range, as Godot's default does.
        let x = dist / a.w;
        let w = max(1.0 - x * x * x * x, 0.0);
        var strength = w * w / max(dist, e.z);
        if d.w > -1.5 {
            let cone = clamp((dot(-l, d.xyz) - d.w) * e.x, 0.0, 1.0);
            strength *= cone * cone * (3.0 - 2.0 * cone);
        }
        if strength <= 0.0 { continue; }
        var c = brdf(s, l) * b.rgb * strength;
        var open = 1.0;
        if b.w >= 0.0 && any(c > vec3<f32>(0.0)) {
            var face = u32(b.w);
            let slope = 1.0 - max(dot(geometric_n, l), 0.0);
            let q = p + (geometric_n * (1.0 + 2.0 * slope) + l) * e.y * dist;
            if d.w < -1.5 { face += cube_face(q - a.xyz - d.xyz) * 5u; }
            open = local_shadow(face, q, e.w > 0.5);
        }
        lamps += c * open;
        falls += max(dot(s.n, l), 0.0) * strength * open * dot(b.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    }
    let half = s.limit * 0.5;
    if half > 0.0 && falls > half { lamps *= half * (2.0 - exp(1.0 - falls / half)) / falls; }
    return sum + lamps;
}

/// Light from all around: diffuse from the irradiance map, reflections from the blurred sky.
fn ambient_light(s: Shading, roughness: f32, occlusion: f32) -> vec3<f32> {
    let nv = max(dot(s.n, s.v), 1e-3);
    // Fit of the split sum table (Karis, "Physically Based Shading on Mobile").
    let r = roughness * vec4<f32>(-1.0, -0.0275, -0.572, 0.022) + vec4<f32>(1.0, 0.0425, 1.04, -0.04);
    let a004 = min(r.x * r.x, exp2(-9.28 * nv)) * r.x + r.y;
    let ab = vec2<f32>(-1.04, 1.04) * a004 + r.zw;
    let single = (s.f0 * ab.x + ab.y) * s.shine;
    // Rough metals lose light to bounces between facets; give it back.
    let spec = single * (1.0 + s.f0 * (1.0 / max(ab.x + ab.y, 1e-3) - 1.0));
    var diffuse = g.ambient.rgb;
    var mirror = g.ambient.rgb;
    if g.ambient.w < 0.5 {
        diffuse = textureSampleLevel(irradiance_tex, env_smp, sky_uv(s.n), 0.0).rgb * g.env.x;
        let d = reflect(-s.v, s.n);
        mirror = textureSampleLevel(env_tex, env_smp, sky_uv(normalize(mix(d, s.n, roughness * roughness * 0.6))), roughness * g.env.y).rgb * g.env.x;
        // Below the horizon of the surface nothing can be reflected.
        mirror *= clamp(1.0 + dot(d, s.n), 0.0, 1.0);
    }
    let spec_occlusion = clamp(pow(nv + occlusion, exp2(-16.0 * roughness - 1.0)) - 1.0 + occlusion, 0.0, 1.0);
    return s.diffuse * diffuse * occlusion * (1.0 - spec * 0.5) + mirror * spec * spec_occlusion;
}

/// What still water or glass shows in the direction `d` from `p`: the scene where the picture has it, else the sky.
/// It follows the way of the light through the picture (screen space), so only what is in sight can be mirrored.
fn mirrored(p: vec3<f32>, d: vec3<f32>, roughness: f32, spot: vec2<f32>) -> vec3<f32> {
    var far = g.ambient.rgb;
    if g.ambient.w < 0.5 { far = textureSampleLevel(env_tex, env_smp, sky_uv(d), roughness * g.env.y).rgb * g.env.x; }
    if abs(f32(textureDimensions(ssao_tex).x) - g.viewport.x) > 0.5 { return far; }
    // From here to `reach` metres on, but never behind the camera.
    let z0 = view_depth(p);
    let toward = dot(d, g.forward.xyz);
    var reach = 150.0;
    if toward < 0.0 { reach = min(reach, (z0 - min(0.5, z0 * 0.5)) / -toward); }
    let a = g.view_proj * vec4<f32>(p, 1.0);
    let b = g.view_proj * vec4<f32>(p + d * reach, 1.0);
    let from_ = a.xy / a.w;
    let way = b.xy / b.w - from_;
    let z1 = z0 + toward * reach;
    let flat_ = g.forward.w > 0.5;
    // Where it leaves the picture.
    let edge = (sign(way) - from_) / select(way, vec2<f32>(1e-6), abs(way) < vec2<f32>(1e-6));
    let most = clamp(min(edge.x, edge.y), 0.0, 1.0);
    let jitter = fract(52.9829189 * fract(dot(floor(spot), vec2<f32>(0.06711056, 0.00583715))));
    var before = 0.0;
    var z_before = z0;
    for (var i = 0; i < 40; i++) {
        let k = (f32(i) + 0.3 + 0.7 * jitter) / 40.0;
        let at = most * k * sqrt(k);
        let z = along_view(z0, z1, at, flat_);
        let q = from_ + way * at;
        let solid = scene_depth(vec2<f32>(q.x, -q.y) * 0.5 + 0.5);
        // Behind it, but not so far that the light passes beyond a thing that only stands before it.
        if z > solid + 0.02 && z - solid < 1.2 + 1.5 * abs(z - z_before) {
            var lo = before;
            var hi = at;
            for (var j = 0; j < 5; j++) {
                let mid = 0.5 * (lo + hi);
                let m = from_ + way * mid;
                if along_view(z0, z1, mid, flat_) > scene_depth(vec2<f32>(m.x, -m.y) * 0.5 + 0.5) + 0.02 { hi = mid; } else { lo = mid; }
            }
            let hit = from_ + way * hi;
            let rim = smoothstep(vec2<f32>(1.0), vec2<f32>(0.86), abs(hit));
            let c = textureSampleLevel(ssao_tex, env_smp, vec2<f32>(hit.x, -hit.y) * 0.5 + 0.5, 0.0).rgb;
            return mix(far, c, rim.x * rim.y);
        }
        before = at;
        z_before = z;
    }
    return far;
}
/// Depth at a part `t` of the way between two places in the picture.
fn along_view(z0: f32, z1: f32, t: f32, flat_: bool) -> f32 {
    return select(1.0 / mix(1.0 / z0, 1.0 / z1, t), mix(z0, z1, t), flat_);
}

/// Strength of the wind at a place in the world, 0..1: gusts that travel over the land as long, uneven waves.
fn wind(at: vec3<f32>, time: f32) -> f32 {
    let speed = max(length(g.wind.xy), 1e-3);
    let dir = g.wind.xy / speed;
    let p = at.xz - g.haze.yz - g.wind.xy * (time - g.camera.w);
    let along = dot(p, dir);
    let across = dot(p, vec2<f32>(-dir.y, dir.x));
    // Waves are longer across the wind than along it, and bend.
    let bend = noise3(vec3<f32>(across * 0.02, time * 0.03, 5.0)) * 26.0;
    let wave = noise3(vec3<f32>((along + bend) * 0.115, across * 0.032, time * 0.05));
    let lull = noise3(vec3<f32>(p.x * 0.013, 3.0, p.y * 0.013));
    return smoothstep(0.34, 0.8, wave) * (0.35 + 0.65 * smoothstep(0.25, 0.7, lull)) * clamp(speed / 6.0, 0.0, 1.6);
}
/// How much a place in the world stands between the camera and what `Camera3D.reveal` names, 0..1.
/// Seen from the camera each opening is a circle with the radius it has at the place behind it.
fn revealed(at: vec3<f32>) -> f32 {
    let p = at - g.origin.xyz - g.camera.xyz;
    var most = 0.0;
    for (var i = 0; i < 16; i++) {
        let r = g.reveal[i];
        if r.w <= 0.0 { break; }
        var to = r.xyz - g.camera.xyz;
        if g.forward.w > 0.5 { to = g.forward.xyz * dot(to, g.forward.xyz); }
        let far = length(to);
        let dir = to / max(far, 1e-3);
        let along = dot(p, dir);
        var aside = length(p - dir * along);
        if g.forward.w > 0.5 {
            let q = p - (r.xyz - g.camera.xyz);
            aside = length(q - g.forward.xyz * dot(q, g.forward.xyz));
        } else {
            aside *= far / max(along, 1e-3);
        }
        most = max(most, g.open[i / 4][i % 4] * (1.0 - smoothstep(0.6, 1.0, aside / r.w)) * smoothstep(0.2, 1.0, far - along) * step(0.0, along));
    }
    return most * g.origin.w;
}
/// The same without an edge: 1 and more in the middle of an opening, falling softly to 0 at `reach` times its radius.
/// Only what stands on the camera's side of a place counts. Openings that lie near each other add up and flow together. For `Surface.veil`, with noise of your own.
fn hiding(at: vec3<f32>, reach: f32) -> f32 {
    let p = at - g.origin.xyz - g.camera.xyz;
    var all_ = 0.0;
    var most = 0.0;
    for (var i = 0; i < 16; i++) {
        let r = g.reveal[i];
        if r.w <= 0.0 { break; }
        var to = r.xyz - g.camera.xyz;
        if g.forward.w > 0.5 { to = g.forward.xyz * dot(to, g.forward.xyz); }
        let far = length(to);
        let dir = to / max(far, 1e-3);
        let along = dot(p, dir);
        var aside = length(p - dir * along);
        if g.forward.w > 0.5 {
            let q = p - (r.xyz - g.camera.xyz);
            aside = length(q - g.forward.xyz * dot(q, g.forward.xyz));
        } else {
            aside *= far / max(along, 1e-3);
        }
        let near = max(1.0 - aside / (r.w * reach), 0.0);
        if near <= 0.0 { continue; }
        // A tall wall behind the place reaches closer to the camera than the place itself, and hides nothing.
        let flat_ = length(dir.xz);
        let before = mix(1.0, smoothstep(-2.0, 0.5, dot((r.xyz - g.camera.xyz - p).xz, dir.xz / max(flat_, 1e-3))), smoothstep(0.05, 0.2, flat_));
        let ahead = smoothstep(0.2, 2.4, far - along) * step(0.0, along) * before;
        all_ += g.open[i / 4][i % 4] * near * near * (3.0 - 2.0 * near) * 1.25 * ahead;
        most = max(most, ahead);
    }
    // However many openings add up, what passes through the depth of a place does so gradually and not with a cut.
    return min(all_, 1.4 * most) * g.origin.w;
}
/// How much a place is lit although something stands between it and the sun: only what lies in an opening.
fn lifted(p: vec3<f32>) -> f32 {
    var most = 0.0;
    if g.grid.w <= 0.0 { return most; }
    for (var i = 0; i < 16; i++) {
        let r = g.reveal[i];
        if r.w <= 0.0 { break; }
        most = max(most, (1.0 - smoothstep(0.3, 2.2, distance(p, r.xyz) / r.w)) * g.open[i / 4][i % 4]);
    }
    return most * g.grid.w;
}
/// How much of the sun a cloud takes away over a place, 0..1.
fn cloud(at: vec3<f32>) -> f32 {
    // Along the light, so that a roof and the ground in its shadow lie under the same cloud.
    let l = g.suns[0].dir.xyz;
    let q = (at.xz - l.xz / max(l.y, 0.2) * at.y - g.haze.yz) * 0.011;
    let n = noise3(vec3<f32>(q.x, g.camera.w * 0.006, q.y)) * 0.68 + noise3(vec3<f32>(q.x * 2.7 + 9.0, 2.0, q.y * 2.7)) * 0.22 + noise3(vec3<f32>(q.x * 6.1, 7.0, q.y * 6.1 + 4.0)) * 0.1;
    return smoothstep(0.5, 0.68, n);
}

fn fog_amount(p: vec3<f32>) -> f32 {
    let d = p - g.camera.xyz;
    let dist = length(d);
    var thickness = g.fog.w * dist;
    if g.fog_height.y > 0.0 {
        // Even below the height, fading over a metre above it; integrated along the ray.
        let a = fog_column(g.camera.y);
        let b = fog_column(p.y);
        var mean = exp(-max(p.y - g.fog_height.x, 0.0));
        if abs(d.y) > 1e-3 { mean = (b - a) / d.y; }
        thickness += g.fog_height.y * dist * mean;
    }
    return 1.0 - exp(-thickness);
}
/// The air just above the horizon in a direction: the sky there, brighter towards the sun.
fn air(d: vec3<f32>) -> vec3<f32> {
    let c = g.sky_horizon.rgb;
    let shown = g.ground.w * f32(min(g.counts.x, 1u));
    if shown <= 0.0 { return c; }
    let flat_ = normalize(vec3<f32>(d.x, 0.0, d.z) + vec3<f32>(1e-5, 0.0, 0.0));
    return sunned(c, flat_, dot(c, vec3<f32>(0.2126, 0.7152, 0.0722)), shown);
}
/// The colour of the first sun without its strength. Seen itself, a low one is redder than what it lights.
fn sun_hue() -> vec3<f32> {
    let c = g.suns[0].color.rgb;
    return c / max(max(c.r, c.g), max(c.b, 1e-4));
}
/// 1 when the first sun stands at the horizon, 0 when it is high.
fn sun_low() -> f32 { return 1.0 - smoothstep(0.08, 0.42, g.suns[0].dir.y); }
/// The sky `c` with the light of the first sun in its haze.
fn sunned(c: vec3<f32>, d: vec3<f32>, bright: f32, shown: f32) -> vec3<f32> {
    // Where it is on fire, the blue is gone: added to it, orange would only give a pale violet.
    let burnt = sun_low() * min(shown, 1.0) * exp(-max(d.y, 0.0) * 3.0) * (0.35 + 0.65 * pow(0.5 + 0.5 * dot(d, g.suns[0].dir.xyz), 2.0));
    return c * (1.0 - burnt * vec3<f32>(0.35, 0.38, 0.8)) + sun_haze(d, bright, shown);
}
fn sun_haze(d: vec3<f32>, bright: f32, shown: f32) -> vec3<f32> {
    let hue = sun_hue();
    let along = dot(d, g.suns[0].dir.xyz);
    let toward = max(along, 0.0);
    let day = hue * (0.35 * pow(toward, 5.0) + 0.9 * pow(toward, 60.0));
    let low = sun_low();
    if low <= 0.0 { return bright * shown * day; }
    // A low sun sets the air along the horizon on fire: gold around it, then orange, and a last rose far to the sides.
    let up = max(d.y, 0.0);
    let gold = hue * vec3<f32>(1.0, 0.68, 0.3) * (1.1 * pow(toward, 9.0) + 2.4 * pow(toward, 90.0)) * exp(-up * 1.6);
    let orange = hue * vec3<f32>(1.0, 0.52, 0.14) * 1.5 * pow(0.5 + 0.5 * along, 4.0) * exp(-up * 6.5);
    let rose = hue * vec3<f32>(1.0, 0.62, 0.3) * 0.12 * exp(-up * 9.0);
    return bright * shown * mix(day, gold + orange + rose, low);
}
/// A light at a point behind the fog that lies before it.
fn fogged(c: vec3<f32>, p: vec3<f32>, alpha: f32) -> vec3<f32> {
    let f = fog_amount(p);
    if g.haze.x <= 0.0 || g.haze.x > 1.5 { return mix(c, g.fog.rgb * alpha, f); }
    // Blue light is scattered most, so the air before near hills is blue and that before far ones pale.
    let much = 1.0 - pow(vec3<f32>(max(1.0 - f, 1e-5)), mix(vec3<f32>(1.0), vec3<f32>(0.8, 1.0, 1.28), g.haze.x));
    return mix(c, mix(g.fog.rgb, air(p - g.camera.xyz), g.haze.x) * alpha, much);
}
fn fog_column(y: f32) -> f32 {
    let h = y - g.fog_height.x;
    return select(1.0 - exp(-h), h, h < 0.0);
}

fn view_direction(p: vec3<f32>) -> vec3<f32> {
    return select(normalize(g.camera.xyz - p), -g.forward.xyz, g.forward.w > 0.5);
}
fn view_depth(p: vec3<f32>) -> f32 {
    return dot(p - g.camera.xyz, g.forward.xyz);
}

fn hash3(p: vec3<f32>) -> f32 {
    let q = fract(p * 0.1031);
    let r = q + dot(q, q.zyx + 31.32);
    return fract((r.x + r.y) * r.z);
}
/// Smooth noise, 0..1. One look-up.
fn noise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    // Every storey of the grid is the one below it, moved. Wrapped by hand, which keeps far places exact.
    let at = i.xy + vec2<f32>(37.0, 17.0) * i.z;
    let v = textureSampleLevel(noise_grid, noise_smp, (at - floor(at / 256.0) * 256.0 + u.xy + 0.5) / 256.0, 0.0).rg;
    return mix(v.x, v.y, u.z);
}
/// Smooth noise in the plane, 0..1. One look-up, cheaper than `noise3`.
fn plane_noise(p: vec2<f32>) -> f32 { return plane_noise_at(p, vec2<f32>(0.0)); }
/// The same for places far from the middle of a great land: `c` where a tile begins, `l` the metres on it. Their sum
/// would only be known to a millimetre or two.
fn plane_noise_at(c: vec2<f32>, l: vec2<f32>) -> f32 {
    let b = floor(c);
    let q = l + (c - b);
    let i = floor(q);
    let f = q - i;
    let at = b + i;
    return textureSampleLevel(noise_grid, noise_smp, (at - floor(at / 256.0) * 256.0 + f * f * (3.0 - 2.0 * f) + 0.5) / 256.0, 0.0).r;
}
/// Four layers of it, each turned, so that no direction of a grid shows, 0..1. Also only one look-up. Repeats after 125.
fn plane_fbm(p: vec2<f32>) -> f32 { return plane_fbm_at(p, vec2<f32>(0.0)); }
/// See `plane_noise_at`.
fn plane_fbm_at(c: vec2<f32>, l: vec2<f32>) -> f32 {
    return textureSampleLevel(noise_layers, noise_smp, (c - floor(c / 125.0) * 125.0 + l) / 125.0, 0.0).r;
}
/// Several layers of noise, 0..1.
fn fbm3(p: vec3<f32>) -> f32 {
    return noise3(p) * 0.533 + noise3(p * 2.03 + 17.1) * 0.267 + noise3(p * 4.01 + 5.3) * 0.133 + noise3(p * 8.05 + 9.7) * 0.067;
}

/// What is known of a place in the world. Borders are wide and cloudy and drift slowly.
fn known(at: vec3<f32>) -> Known {
    if g.shroud.w <= 0.0 { return Known(1.0, 1.0, 0.0); }
    let p = at.xz - g.origin.xz - g.shroud.xy;
    // The cells are coarse: a few of them around the place, turned, so that no grid shows.
    let r = 1.0 + g.shroud_more.y;
    let a = shroud_cells(p + vec2<f32>(0.8, 0.6) * r);
    let b = shroud_cells(p + vec2<f32>(-0.6, 0.8) * r);
    let c = shroud_cells(p + vec2<f32>(-0.8, -0.6) * r);
    let d = shroud_cells(p + vec2<f32>(0.6, -0.8) * r);
    let least = min(min(a, b), min(c, d));
    if least.r > 0.999 { return Known(1.0, 1.0, least.b); }
    let k = (a + b + c + d) * 0.17 + shroud_cells(p) * 0.32;
    let t = g.camera.w;
    let q = vec3<f32>(at.x, at.y * 0.6 - t * 0.12, at.z);
    let cloud = noise3(q * 0.055 + 90.0) * 0.5 + noise3(q * 0.15 + 3.0) * 0.33 + noise3(q * 0.42 + 30.0) * 0.17;
    // Everything pales into the dark over many metres, here sooner than there, like ink in water.
    let v = smoothstep(vec3<f32>(0.0), vec3<f32>(1.0), clamp(k * 1.5 - 0.5 * cloud * (2.0 - k), vec3<f32>(0.0), vec3<f32>(1.0)));
    let w = mix(vec3<f32>(1.0, 1.0, v.z), v, vec3<f32>(g.shroud.w, g.shroud.w, 1.0));
    return Known(w.x, max(w.x, w.y), w.z);
}
fn shroud_cells(p: vec2<f32>) -> vec3<f32> { return textureSampleLevel(shroud_tex, shroud_smp, p * g.shroud.z, 0.0).rgb; }
/// How much the pixel that is being drawn shows a memory and not what is there now, 0 to 1. A `surface` leaves out by it what
/// came later, such as dirt, holes and wrecks.
fn dreamt() -> f32 {
    look_up();
    return (1.0 - max(shown.sight, shown.seen)) * smoothstep(0.0, 0.25, shown.memory);
}
/// What lies over places that nobody knows: soft billows in the color of `unknown_color`, pale on top and deep between.
/// They breathe and sway and never travel, so that they are not taken for the smoke of a fire. They hang in the line of
/// sight and not on what is below them, so nothing shows through, no roof and no street. The fourth number is how thick
/// they are there.
///
/// Seen from above they lie in a plane. Towards the horizon that plane would be drawn out into flat bands, and above it
/// there is none, so there they rise into a wide bowl around the camera.
fn unknown(at: vec3<f32>) -> vec4<f32> {
    let eye = g.camera.xyz + g.origin.xyz;
    let ray = at - eye;
    let t = g.camera.w;
    let flat_ = max(length(ray.xz), 1e-3);
    let falls = -ray.y / flat_;
    // From close over the clouds, or from within them, there would be nothing but one flat color.
    let high = max(eye.y - g.shroud_more.z - 14.0, 12.0);
    // How much of the plane is left: all of it where the ray falls at 18 degrees and more.
    let plane = smoothstep(0.06, 0.32, falls);
    let wall = (80.0 + high / 0.32) / sqrt(1.0 + min(falls, 0.0) * min(falls, 0.0));
    let away = mix(wall, high / max(falls, 0.06), plane);
    let p = eye.xz + ray.xz / flat_ * away;
    // Metres above the plane. The noise goes on in that direction too, or everything would be drawn out upwards.
    let up = select(high - falls * away, 0.0, plane >= 1.0);
    let q = p + vec2<f32>(sin(t * 0.11 + p.y * 0.013), cos(t * 0.083 + p.x * 0.011)) * 5.0;
    let soft = noise3(vec3<f32>(q.x * 0.012, up * 0.012 + t * 0.03, q.y * 0.012)) * 0.6 + noise3(vec3<f32>(q.x * 0.029 + 5.0, up * 0.029 + t * 0.045, q.y * 0.029)) * 0.3 + noise3(vec3<f32>(q.x * 0.071 + 11.0, up * 0.071 + t * 0.05, q.y * 0.071)) * 0.1;
    let thick = smoothstep(0.22, 0.78, soft);
    let dark = g.shroud_dark.rgb;
    // On top the color pales, as mist does under an evening sky.
    let pale = mix(dark, vec3<f32>(dot(dark, vec3<f32>(0.2, 0.6, 0.2))), 0.25);
    var c = mix(dark * 1.45, pale * 3.3, thick * thick) * (0.93 + 0.07 * sin(t * 0.35 + soft * 9.0));
    // Here and there a breath of rose, as far as there is color at all.
    let rose = smoothstep(0.45, 0.85, noise3(vec3<f32>(q.x * 0.008 + 70.0, up * 0.008 + t * 0.02, q.y * 0.008)));
    c += max(dark.b - dark.r, 0.0) * vec3<f32>(0.5, 0.1, 0.09) * rose * thick;
    let lights = g.shroud_more.w;
    if lights > 0.0 {
        // A night sky: the billows deepen to indigo, slow veils cross them, and small lights come and go.
        let veil = noise3(vec3<f32>(q.x * 0.006 + 40.0, up * 0.022 + t * 0.02, q.y * 0.022 + soft * 1.4));
        let ribbon = exp(-pow((veil - 0.55) * 7.0, 2.0));
        var night = c * vec3<f32>(0.8, 0.72, 0.95) + dark * vec3<f32>(1.2, 2.6, 2.4) * ribbon;
        // In the bowl they keep to the direction, as stars do: in the plane they would be drawn out into dashes.
        let lie = smoothstep(0.6, 1.0, plane);
        var light = 0.0;
        if lie > 0.0 { light += small_light(p * 0.22, 0.0) * lie; }
        if lie < 1.0 {
            let around = vec2<f32>(atan2(ray.z, ray.x), atan2(ray.y, flat_)) * 240.0 / 6.2831853;
            light += small_light(around, 240.0) * (1.0 - lie);
        }
        night += vec3<f32>(0.55, 0.68, 1.0) * max(dark.b, 0.006) * 14.0 * light;
        c = mix(c, night, lights);
    }
    return vec4<f32>(c, thick);
}
/// The small lights of a night, one in some cells of a grid. Where `turn` is not 0, the grid closes after so many cells.
fn small_light(at: vec2<f32>, turn: f32) -> f32 {
    var cell = floor(at);
    if turn > 0.0 { cell.x -= floor(cell.x / turn) * turn; }
    let h = hash3(vec3<f32>(cell.x, 5.0, cell.y));
    if h <= 0.86 { return 0.0; }
    let star = vec2<f32>(hash3(vec3<f32>(cell.x, 9.0, cell.y)), hash3(vec3<f32>(cell.y, 2.0, cell.x))) * 0.6 + 0.2;
    let d = length(fract(at) - star);
    let twinkle = pow(0.5 + 0.5 * sin(g.camera.w * (0.5 + h) + h * 60.0), 3.0);
    return exp(-d * d * 300.0) * (0.25 + 0.75 * twinkle);
}
/// Lays the shroud over a light value `c` of a surface with this color and normal.
fn shrouded(c: vec3<f32>, albedo: vec3<f32>, n: vec3<f32>, at: vec3<f32>) -> vec3<f32> {
    if shown.sight >= 0.999 { return c; }
    let weights = vec3<f32>(0.3, 0.55, 0.15);
    // Where it was seen before, nothing of the clouds is left.
    var clouds = vec4<f32>(0.0);
    if shown.seen < 0.999 { clouds = unknown(at); }
    var o = clouds.rgb;
    if shown.memory > 0.0 && shown.seen < 0.999 {
        // An afternoon long ago: soft light from one side, no hard shadows, pale colors.
        let light = 0.5 + 0.22 * n.y + 0.5 * max(dot(n, vec3<f32>(-0.55, 0.62, 0.56)), 0.0);
        // Like an old photograph: nothing in it is quite black or white, and here and there it has bleached.
        let print = pow(max(mix(vec3<f32>(dot(albedo, weights)), albedo, g.shroud_past.w), vec3<f32>(0.0)), vec3<f32>(0.72));
        let bleached = smoothstep(0.35, 0.8, noise3(vec3<f32>(at.x * 0.045, at.y * 0.05, at.z * 0.045)));
        let faded = mix(0.05 + 0.75 * print, 0.17 + 0.5 * print, bleached);
        let breath = 0.9 + 0.2 * noise3(vec3<f32>(at.x * 0.09, g.camera.w * 0.07, at.z * 0.09));
        // The same clouds go over it as a thin pale mist, thicker where the memory ends.
        let mist = clouds.a * mix(0.75, 0.26, smoothstep(0.3, 1.0, shown.memory));
        o = mix(o, mix(faded * light * breath, vec3<f32>(0.28, 0.34, 0.46), mist) * g.shroud_past.rgb, shown.memory);
    }
    if shown.seen > 0.0 {
        let grey = mix(vec3<f32>(dot(c, weights)) * vec3<f32>(0.94, 1.0, 1.08), c, g.shroud_more.x) * g.shroud_dark.w;
        o = mix(o, grey, shown.seen);
    }
    return mix(o, c, shown.sight);
}

/// Distance from the camera plane in metres to the nearest solid thing at a place of the picture,
/// for materials that are blended over it.
fn scene_depth(screen_uv: vec2<f32>) -> f32 {
    let size = vec2<i32>(textureDimensions(solid_tex));
    let s = textureLoad(solid_tex, clamp(vec2<i32>(screen_uv * vec2<f32>(size)), vec2<i32>(0), size - 1), 0);
    return select(s.w + s.z, 1e6, s.w <= 0.0);
}
