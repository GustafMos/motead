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
}

// info: flags (1 soft dot, 2 lit, 4 additive), pick id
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
    let c = vec2<f32>(f32(i & 1u), f32(i >> 1u));
    var o: Out;
    o.world = center.xyz + right.xyz * (c.x - 0.5) + up.xyz * (0.5 - c.y);
    o.pos = g.view_proj * vec4<f32>(o.world, 1.0);
    o.uv = mix(uv.xy, uv.zw, c);
    o.corner = c * 2.0 - 1.0;
    o.color = color;
    o.normal = normalize(cross(right.xyz, up.xyz));
    o.info = info;
    return o;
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
    var rgb = c.rgb;
    if (v.info.x & 2u) != 0u {
        var s: Shading;
        s.v = view_direction(v.world);
        s.n = v.normal * select(-1.0, 1.0, dot(v.normal, s.v) > 0.0);
        s.diffuse = rgb;
        s.f0 = vec3<f32>(0.04);
        s.a2 = 0.8;
        rgb = direct_light(s, v.world, s.n, v.pos.xy, view_depth(v.world)) + ambient_light(s, 0.95, 1.0);
    }
    let fog = fog_amount(v.world);
    if (v.info.x & 4u) != 0u {
        return vec4<f32>(rgb * c.a * (1.0 - fog), 0.0);
    }
    return vec4<f32>(mix(rgb, g.fog.rgb, fog) * c.a, c.a);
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
