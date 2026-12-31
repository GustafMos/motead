// Flat pictures in the 3D scene: Sprite3D, Label3D and Particles3D. One instance is one quad.

@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var smp: sampler;

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) corner: vec2<f32>,
    @location(2) world: vec3<f32>,
    @location(3) @interpolate(flat) color: vec4<f32>,
    @location(4) @interpolate(flat) normal: vec3<f32>,
    @location(5) @interpolate(flat) info: vec4<u32>,
    @location(6) light: vec3<f32>,
}

// info: flags (1 soft dot, 2 lit, 4 additive, 8 lit as a cloud, 16 fades at solid things), pick id, bits of the metres over
// which it fades
@vertex
fn vs_plain(
    @builtin(vertex_index) i: u32,
    @location(0) center: vec4<f32>,
    @location(1) right: vec4<f32>,
    @location(2) up: vec4<f32>,
    @location(3) uv: vec4<f32>,
    @location(4) color: vec4<f32>,
    @location(5) info: vec4<u32>,
) -> Out {
    return corner(i, center, right, up, uv, color, info);
}
fn corner(i: u32, center: vec4<f32>, right: vec4<f32>, up: vec4<f32>, uv: vec4<f32>, color: vec4<f32>, info: vec4<u32>) -> Out {
    let c = vec2<f32>(f32(i & 1u), f32(i >> 1u));
    var o: Out;
    o.world = center.xyz + right.xyz * (c.x - 0.5) + up.xyz * (0.5 - c.y);
    o.pos = g.view_proj * vec4<f32>(o.world, 1.0);
    o.uv = mix(uv.xy, uv.zw, c);
    o.corner = c * 2.0 - 1.0;
    o.color = color;
    o.normal = normalize(cross(right.xyz, up.xyz));
    o.info = info;
    o.light = vec3<f32>(1.0);
    return o;
}

/// For the picture itself: a cloud gets its light at the corners, which costs next to nothing however large it is.
@vertex
fn vs_main(
    @builtin(vertex_index) i: u32,
    @location(0) center: vec4<f32>,
    @location(1) right: vec4<f32>,
    @location(2) up: vec4<f32>,
    @location(3) uv: vec4<f32>,
    @location(4) color: vec4<f32>,
    @location(5) info: vec4<u32>,
) -> Out {
    var o = corner(i, center, right, up, uv, color, info);
    if (info.x & 8u) != 0u {
        // Round, as seen from the camera.
        let n = normalize(normalize(o.world - center.xyz) - g.forward.xyz);
        o.light = cloud_light(center.xyz, n, o.pos);
    }
    return o;
}

/// Light on a white cloud at a point: it goes in on one side and comes out softened on all others.
fn cloud_light(p: vec3<f32>, n: vec3<f32>, clip: vec4<f32>) -> vec3<f32> {
    let depth = view_depth(p);
    var sum = g.ambient.rgb;
    if g.ambient.w < 0.5 {
        sum = textureSampleLevel(irradiance_tex, env_smp, sky_uv(normalize(n + vec3<f32>(0.0, 0.6, 0.0))), 0.0).rgb * g.env.x;
    }
    for (var i = 0u; i < g.counts.x; i++) {
        let sun = g.suns[i];
        let wrap = 0.5 + 0.5 * dot(n, sun.dir.xyz);
        var c = sun.color.rgb * (0.2 + 0.65 * wrap * wrap);
        if sun.dir.w > 0.0 { c *= 0.25 + 0.75 * sun_shadow(p, sun.dir.xyz, depth); }
        sum += c;
    }
    let slice = u32(clamp(log2(max(depth, 1e-4)) * g.grid.x + g.grid.y, 0.0, f32(g.counts.w) - 1.0));
    let at_screen = clamp(clip.xy / max(clip.w, 1e-4) * vec2<f32>(0.5, -0.5) + 0.5, vec2<f32>(0.0), vec2<f32>(0.9999));
    let tile = vec2<u32>(at_screen * vec2<f32>(g.counts.yz));
    let cell = textureLoad(grid_tex, texel(tile.x + (tile.y + slice * g.counts.z) * g.counts.y), 0);
    let first = u32(cell.x);
    for (var i = 0u; i < min(u32(cell.y), 12u); i++) {
        let packed = textureLoad(grid_tex, texel(first + i / 4u), 0);
        let at = u32(packed[i % 4u]);
        let a = textureLoad(light_tex, texel(at), 0);
        let to = a.xyz - p;
        let dist = length(to);
        if dist >= a.w { continue; }
        let b = textureLoad(light_tex, texel(at + 1u), 0);
        let d = textureLoad(light_tex, texel(at + 2u), 0);
        let e = textureLoad(light_tex, texel(at + 3u), 0);
        let x = dist / a.w;
        let w = max(1.0 - x * x * x * x, 0.0);
        // Nothing in a cloud is nearer to a lamp than some of its own size.
        var strength = w * w / max(dist, 1.0) * (0.6 + 0.4 * dot(n, to / max(dist, 1e-4)));
        if d.w > -1.5 {
            let cone = clamp((dot(-to / max(dist, 1e-4), d.xyz) - d.w) * e.x, 0.0, 1.0);
            strength *= cone * cone * (3.0 - 2.0 * cone);
        }
        sum += b.rgb * strength;
    }
    return sum;
}

/// The picture's own colors are sRGB; so are tints, which arrive as such.
fn picture(v: Out) -> vec4<f32> {
    var t = textureSample(tex, smp, v.uv);
    if (v.info.x & 1u) != 0u {
        let d = clamp(1.0 - length(v.corner), 0.0, 1.0);
        t = vec4<f32>(1.0, 1.0, 1.0, d * d * (3.0 - 2.0 * d));
    }
    let c = t * v.color;
    let s = max(c.rgb, vec3<f32>(0.0));
    return vec4<f32>(select(pow((s + 0.055) / 1.055, vec3<f32>(2.4)), s / 12.92, s <= vec3<f32>(0.04045)), c.a);
}

@fragment
fn fs_main(v: Out) -> @location(0) vec4<f32> {
    let c = picture(v);
    if c.a < 0.004 { discard; }
    var rgb = c.rgb * v.light;
    known_at = v.world + g.origin.xyz;
    looked_up = false;
    look_up();
    var alpha = c.a;
    if (v.info.x & 16u) != 0u {
        let behind = scene_depth(v.pos.xy * g.viewport.zw) - view_depth(v.world);
        alpha *= smoothstep(0.0, 1.0, behind / bitcast<f32>(v.info.z));
    }
    if (v.info.x & 2u) != 0u {
        var s: Shading;
        s.v = view_direction(v.world);
        s.n = v.normal * select(-1.0, 1.0, dot(v.normal, s.v) > 0.0);
        s.diffuse = rgb;
        s.f0 = vec3<f32>(0.04);
        s.shine = 1.0;
        s.a2 = 0.8;
        rgb = direct_light(s, v.world, s.n, v.pos.xy, view_depth(v.world)) + ambient_light(s, 0.95, 1.0);
    }
    if (v.info.x & 4u) != 0u {
        return vec4<f32>(rgb * alpha * (1.0 - fog_amount(v.world)) * max(shown.sight, shown.seen * 0.4), 0.0);
    }
    // Smoke and rain are of this moment: out of sight there is only little of them.
    alpha *= max(shown.sight, shown.seen * 0.5);
    return vec4<f32>(fogged(rgb, v.world, 1.0) * alpha, alpha);
}

@fragment
fn fs_shadow(v: Out) {
    if picture(v).a < 0.5 { discard; }
}

@fragment
fn fs_id(v: Out) -> @location(0) vec4<f32> {
    if picture(v).a < 0.1 || v.info.y == 0u { discard; }
    return unpack4x8unorm(v.info.y);
}
