// Full screen passes: bloom, blur, ambient occlusion, tone mapping and the final copy.

struct Post {
    src: vec4<f32>,      // size of one source texel; blur direction in texels
    a: vec4<f32>,        // meaning depends on the pass, see each function
    b: vec4<f32>,
    c: vec4<f32>,
    d: vec4<f32>,
    e: vec4<f32>,
}
@group(0) @binding(0) var<uniform> p: Post;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var smp: sampler;
@group(0) @binding(3) var other: texture_2d<f32>;

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}
@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> Out {
    let c = vec2<f32>(f32(i & 1u) * 2.0, f32(i >> 1u) * 2.0);
    return Out(vec4<f32>(c * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0), c);
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}
fn to_srgb(c0: vec3<f32>) -> vec3<f32> {
    let c = clamp(c0, vec3<f32>(0.0), vec3<f32>(1.0));
    return select(1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055, c * 12.92, c <= vec3<f32>(0.0031308));
}
fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

/// Halve the size. a: threshold (negative: off), 1 when the source is sRGB.
@fragment
fn fs_down(v: Out) -> @location(0) vec4<f32> {
    // 13 samples in five overlapping boxes; the first pass weights them against flicker.
    let t = p.src.xy;
    var s: array<vec3<f32>, 13>;
    var o = array<vec2<f32>, 13>(vec2<f32>(-2.0, -2.0), vec2<f32>(0.0, -2.0), vec2<f32>(2.0, -2.0), vec2<f32>(-2.0, 0.0), vec2<f32>(0.0, 0.0), vec2<f32>(2.0, 0.0), vec2<f32>(-2.0, 2.0), vec2<f32>(0.0, 2.0), vec2<f32>(2.0, 2.0), vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, 1.0));
    for (var i = 0; i < 13; i++) {
        s[i] = textureSampleLevel(src, smp, v.uv + o[i] * t, 0.0).rgb;
        if p.a.y > 0.5 { s[i] = to_linear(s[i]); }
    }
    var box = array<vec3<f32>, 5>((s[9] + s[10] + s[11] + s[12]) * 0.25, (s[0] + s[1] + s[3] + s[4]) * 0.25, (s[1] + s[2] + s[4] + s[5]) * 0.25, (s[3] + s[4] + s[6] + s[7]) * 0.25, (s[4] + s[5] + s[7] + s[8]) * 0.25);
    var sum = vec4<f32>(0.0);
    for (var i = 0; i < 5; i++) {
        var w = select(0.125, 0.5, i == 0);
        var c = box[i];
        if p.a.x >= 0.0 {
            // Soft threshold on brightness.
            let l = max(c.r, max(c.g, c.b));
            let knee = p.a.x * 0.5 + 1e-4;
            let x = clamp(l - p.a.x + knee, 0.0, 2.0 * knee);
            c *= max(x * x / (4.0 * knee), l - p.a.x) / max(l, 1e-4);
            w /= 1.0 + luma(c);
        }
        sum += vec4<f32>(c * w, w);
    }
    return vec4<f32>(sum.rgb / sum.w, 1.0);
}

/// Double the size with a tent filter; added to the level above. a.x: strength.
@fragment
fn fs_up(v: Out) -> @location(0) vec4<f32> {
    let t = p.src.xy;
    var c = textureSampleLevel(src, smp, v.uv, 0.0).rgb * 4.0;
    c += (textureSampleLevel(src, smp, v.uv + vec2<f32>(-t.x, 0.0), 0.0).rgb + textureSampleLevel(src, smp, v.uv + vec2<f32>(t.x, 0.0), 0.0).rgb + textureSampleLevel(src, smp, v.uv + vec2<f32>(0.0, -t.y), 0.0).rgb + textureSampleLevel(src, smp, v.uv + vec2<f32>(0.0, t.y), 0.0).rgb) * 2.0;
    c += textureSampleLevel(src, smp, v.uv + vec2<f32>(-t.x, -t.y), 0.0).rgb + textureSampleLevel(src, smp, v.uv + vec2<f32>(t.x, -t.y), 0.0).rgb + textureSampleLevel(src, smp, v.uv + vec2<f32>(-t.x, t.y), 0.0).rgb + textureSampleLevel(src, smp, v.uv + t, 0.0).rgb;
    return vec4<f32>(c / 16.0 * p.a.x, 1.0);
}

/// One direction of a Gaussian blur. src.zw: direction, a.x: standard deviation in texels.
@fragment
fn fs_gauss(v: Out) -> @location(0) vec4<f32> {
    var sum = textureSampleLevel(src, smp, v.uv, 0.0);
    var total = 1.0;
    for (var i = 1; i < 12; i += 2) {
        // Two texels per sample, placed between them by weight.
        let x = f32(i);
        let k = 0.5 / (p.a.x * p.a.x);
        let w0 = exp(-x * x * k);
        let w1 = exp(-(x + 1.0) * (x + 1.0) * k);
        let w = w0 + w1;
        if w < 1e-4 { break; }
        let d = (x + w1 / w) * p.src.zw;
        sum += (textureSampleLevel(src, smp, v.uv + d, 0.0) + textureSampleLevel(src, smp, v.uv - d, 0.0)) * w;
        total += 2.0 * w;
    }
    return sum / total;
}

/// Plain copy. a.x: 1 when the target converts to sRGB by itself. a.y: 1 keeps the alpha.
@fragment
fn fs_copy(v: Out) -> @location(0) vec4<f32> {
    let c = textureSampleLevel(src, smp, v.uv, 0.0);
    return vec4<f32>(select(c.rgb, to_linear(c.rgb), p.a.x > 0.5), select(1.0, c.a, p.a.y > 0.5));
}

/// Curves for bright light. Narkowicz's ACES fit, scaled so that white stays reachable.
fn tonemap(c: vec3<f32>, kind: f32) -> vec3<f32> {
    if kind < 0.5 { return c; }
    if kind < 1.5 { return c * (1.0 + c / 16.0) / (1.0 + c); }
    if kind < 2.5 {
        let x = c * 0.8;
        return x * (2.51 * x + 0.03) / (x * (2.43 * x + 0.59) + 0.14);
    }
    // AgX, after Troy Sobotka; polynomial by Benjamin Wrensch.
    let into = mat3x3<f32>(0.842479062253094, 0.0423282422610123, 0.0423756549057051, 0.0784335999999992, 0.878468636469772, 0.0784336, 0.0792237451477643, 0.0791661274605434, 0.879142973793104);
    let out = mat3x3<f32>(1.19687900512017, -0.0528968517574562, -0.0529716355144438, -0.0980208811401368, 1.15190312990417, -0.0980434501171241, -0.0990297440797205, -0.0989611768448433, 1.15107367264116);
    let v = clamp((log2(max(into * c, vec3<f32>(1e-10))) + 12.47393) / (4.026069 + 12.47393), vec3<f32>(0.0), vec3<f32>(1.0));
    let v2 = v * v;
    let v4 = v2 * v2;
    let x = 15.5 * v4 * v2 - 40.14 * v4 * v + 31.96 * v4 - 6.868 * v2 * v + 0.4298 * v2 + 0.1191 * v - 0.00232;
    // A little more punch than the neutral base look.
    let l = luma(x);
    let look = mix(vec3<f32>(l), pow(max(x, vec3<f32>(0.0)), vec3<f32>(1.15)), 1.2);
    return to_linear(clamp(out * look, vec3<f32>(0.0), vec3<f32>(1.0)));
}

fn grainy(at: vec2<f32>, k: f32) -> f32 {
    let q = fract(vec3<f32>(at.xyx + k * 17.13) * vec3<f32>(0.1031, 0.1030, 0.0973));
    let r = q + dot(q, q.yzx + 33.33);
    return fract((r.x + r.y) * r.z) - 0.5;
}

/// Light values to the picture. a: bloom, vignette, contrast, saturation. b: exposure, curve,
/// time, 1 when the source is a finished sRGB picture. c: aspect, 1, sharpness, grain. d, e: tint of shadows and
/// of light, and the size in pixels. `other` is the bloom texture.
@fragment
fn fs_final(v: Out) -> @location(0) vec4<f32> {
    let s = textureSampleLevel(src, smp, v.uv, 0.0);
    let glow = textureSampleLevel(other, smp, v.uv, 0.0).rgb * p.a.x;
    var c = s.rgb;
    if p.c.z > 0.0 {
        // Away from the middle of the four neighbours, but never beyond the brightest and darkest of them.
        let t = max(p.src.xy, 1.0 / vec2<f32>(p.d.w, p.e.w));
        let n0 = textureSampleLevel(src, smp, v.uv + vec2<f32>(t.x, 0.0), 0.0).rgb;
        let n1 = textureSampleLevel(src, smp, v.uv - vec2<f32>(t.x, 0.0), 0.0).rgb;
        let n2 = textureSampleLevel(src, smp, v.uv + vec2<f32>(0.0, t.y), 0.0).rgb;
        let n3 = textureSampleLevel(src, smp, v.uv - vec2<f32>(0.0, t.y), 0.0).rgb;
        let low = min(c, min(min(n0, n1), min(n2, n3)));
        let high = max(c, max(max(n0, n1), max(n2, n3)));
        c = clamp(c + (c - (n0 + n1 + n2 + n3) * 0.25) * p.c.z * 1.5, low, high);
    }
    if p.b.w > 0.5 {
        c = to_linear(c) + glow;
    } else {
        c = tonemap(max(c + glow, vec3<f32>(0.0)) * p.b.x, p.b.y);
    }
    let q = (v.uv - 0.5) * vec2<f32>(p.c.x, p.c.y);
    c *= 1.0 - p.a.y * smoothstep(0.25, 1.0, dot(q, q) * 2.0);
    c = max(mix(vec3<f32>(luma(c)), c, p.a.w), vec3<f32>(0.0));
    var e = to_srgb(c);
    let tone = luma(e);
    e *= mix(mix(p.d.xyz, vec3<f32>(1.0), smoothstep(0.0, 0.55, tone)), p.e.xyz, smoothstep(0.4, 1.0, tone));
    if p.c.w > 0.0 {
        // Two sizes of grain, new 18 times a second.
        let k = floor(p.b.z * 18.0) % 64.0;
        let g0 = grainy(floor(v.pos.xy), k) + grainy(floor(v.pos.xy) + vec2<f32>(1.0, 0.0), k) * 0.5 + grainy(floor(v.pos.xy) + vec2<f32>(0.0, 1.0), k) * 0.5;
        e += g0 * 0.045 * p.c.w * (0.35 + 2.6 * tone * (1.0 - tone));
    }
    e = (e - 0.5) * p.a.z + 0.5;
    // Half a step of noise hides the steps of 8 bit gradients and leaves even areas alone.
    let n = fract(52.9829189 * fract(dot(v.pos.xy, vec2<f32>(0.06711056, 0.00583715))));
    e += (n - 0.5) / 255.0;
    return vec4<f32>(e, 1.0);
}

/// Ambient occlusion from normals and depth. a: strength, radius in metres, height of the view
/// at 1 m in uv, 1 for orthogonal. b: camera axes scale x, y. c: forward.
/// `other` holds nothing here.
struct Ao {
    right: vec4<f32>,
    up: vec4<f32>,
    forward: vec4<f32>,
}
@group(1) @binding(0) var<uniform> cam: Ao;

fn view_pos(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let n = (uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0)) * p.b.xy;
    return vec3<f32>(n * select(depth, 1.0, p.a.w > 0.5), depth);
}
/// See `fs_prepass` in mesh.wgsl.
fn unfold(o: vec2<f32>) -> vec3<f32> {
    let y = 1.0 - abs(o.x) - abs(o.y);
    let p = select((1.0 - abs(o.yx)) * select(vec2<f32>(-1.0), vec2<f32>(1.0), o >= vec2<f32>(0.0)), o, y >= 0.0);
    return normalize(vec3<f32>(p.x, y, p.y));
}
@fragment
fn fs_ssao(v: Out) -> @location(0) vec4<f32> {
    let s = textureSampleLevel(src, smp, v.uv, 0.0);
    if s.w <= 0.0 || s.w > 500.0 { return vec4<f32>(1.0); }
    // What 16 bits leave of the depth counts too: 30 m away they are 1.6 cm, enough to shade flat floors in stripes.
    let at = view_pos(v.uv, s.w + s.z);
    // View space with depth growing away from the camera.
    let w = unfold(s.xy);
    let n = vec3<f32>(dot(w, cam.right.xyz), dot(w, cam.up.xyz), dot(w, cam.forward.xyz));
    let radius = p.a.y;
    let reach = clamp(radius / (select(s.w, 1.0, p.a.w > 0.5) * 2.0 * p.b.y), 0.004, 0.25);
    let turn = fract(52.9829189 * fract(dot(v.pos.xy, vec2<f32>(0.06711056, 0.00583715)))) * 6.2831853;
    var sum = 0.0;
    for (var i = 0; i < 14; i++) {
        let r = sqrt((f32(i) + 0.5) / 14.0);
        let a = f32(i) * 2.3999632 + turn;
        let uv = v.uv + vec2<f32>(cos(a) * p.b.y / p.b.x, sin(a)) * r * reach;
        let there = textureSampleLevel(src, smp, uv, 0.0);
        let q = there.w + there.z;
        if q <= 0.0 { continue; }
        let d = view_pos(uv, q) - at;
        let len = length(d);
        // How far the sample rises over the surface, ignoring what is out of reach.
        sum += max(dot(n, d) / max(len, 1e-4) - 0.12, 0.0) * clamp(1.0 - len / radius, 0.0, 1.0);
    }
    return vec4<f32>(pow(clamp(1.0 - sum / 14.0 * 3.2, 0.0, 1.0), 1.0 + p.a.x) * p.a.x + 1.0 - p.a.x);
}
/// The picture in `src` as it is, with the occlusion in `other` as alpha.
@fragment
fn fs_solid(v: Out) -> @location(0) vec4<f32> {
    return vec4<f32>(textureLoad(src, vec2<i32>(v.pos.xy), 0).rgb, textureSampleLevel(other, smp, v.uv, 0.0).a);
}
/// 4 x 4 blur that keeps edges. `other` holds normals and depth.
@fragment
fn fs_ssao_blur(v: Out) -> @location(0) vec4<f32> {
    let depth = textureSampleLevel(other, smp, v.uv, 0.0).w;
    var sum = vec2<f32>(0.0);
    for (var y = 0; y < 4; y++) {
        for (var x = 0; x < 4; x++) {
            let uv = v.uv + (vec2<f32>(f32(x), f32(y)) - 1.5) * p.src.xy;
            let d = textureSampleLevel(other, smp, uv, 0.0).w;
            let w = exp(-abs(d - depth) / max(depth * 0.02, 1e-3)) + 1e-4;
            sum += vec2<f32>(textureSampleLevel(src, smp, uv, 0.0).r * w, w);
        }
    }
    return vec4<f32>(sum.x / sum.y);
}
