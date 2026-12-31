// What a real camera does to a picture: depth of field while it is still light, then the bend and the colour fringes of
// the glass, halation, the answer of the film, and its grain.
//
// The film stocks, the halation, the bend of the lens and the sizes of grain follow RSMPS
// (https://github.com/GustafMos/rsmps), MIT License, Copyright (c) 2026 RSMPS contributors; see THIRD_PARTY.md.

struct Lens {
    size: vec4<f32>,     // size of the source, and of one texel of it in uv
    focus: vec4<f32>,    // blur of what is infinitely far as a radius in texels, distance in focus, largest radius, blades
    step: vec4<f32>,     // direction of a blur in uv, its standard deviation in texels; 1 / squeeze. fs_develop: the part on the film
    glass: vec4<f32>,    // bend, zoom against empty edges, fringes, darker corners
    halo: vec4<f32>,     // strength, boost of what is white, share of the wide halo, time
    tint: vec4<f32>,     // color of the halo; 1 when there is a film
    m0: vec4<f32>,       // what the three layers of the film see; w: color
    m1: vec4<f32>,       // w: 1 for black and white
    m2: vec4<f32>,       // w: strength
    gain: vec4<f32>,     // speed of the layers
    g: vec4<f32>,        // contrast; w: grain
    s: vec4<f32>,        // w: size of a grain in pixels
    white: vec4<f32>,    // w: size of the picture in pixels, x
    fog: vec4<f32>,      // w: y
}
@group(0) @binding(0) var<uniform> u: Lens;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var smp: sampler;
@group(0) @binding(3) var a: texture_2d<f32>;
@group(0) @binding(4) var b: texture_2d<f32>;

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

// ------------------------------------------------------------ depth of field

/// Radius in texels to which a point spreads: below 0 nearer than the focus, above 0 farther.
fn spread(depth: f32) -> f32 {
    // Nothing was drawn there: the sky.
    let r = select(u.focus.x * (1.0 - u.focus.y / max(depth, 1e-3)), u.focus.x, depth <= 0.0);
    return clamp(r, -u.focus.z, u.focus.z);
}

/// Half the size, with the spread as alpha. `a` holds normals and depth, all sizes are those of the half.
@fragment
fn fs_half(v: Out) -> @location(0) vec4<f32> {
    let at = vec2<i32>(v.pos.xy) * 2;
    let most = vec2<i32>(textureDimensions(src)) - 1;
    var r: array<f32, 16>;
    for (var i = 0; i < 16; i++) {
        r[i] = spread(textureLoad(a, clamp(at + vec2<i32>(i & 3, i >> 2u) - 1, vec2<i32>(0), most), 0).w);
    }
    var sum = vec3<f32>(0.0);
    var w = 0.0;
    var near = 0.0;
    var far = 0.0;
    for (var i = 0; i < 4; i++) {
        let here = 5 + (i & 1) + 4 * (i >> 1u);
        near = min(near, r[here]);
        far = max(far, r[here]);
        // What is sharp must not be smeared into what is not, nor the smooth pixels of its outline.
        var least = 1.0;
        for (var j = 0; j < 9; j++) { least = min(least, abs(r[here + (j % 3) - 1 + 4 * (j / 3 - 1)])); }
        let k = least + 0.001;
        sum += min(textureLoad(src, min(at + vec2<i32>(i & 1, i >> 1u), most), 0).rgb, vec3<f32>(48.0)) * k;
        w += k;
    }
    if near < -0.5 { return vec4<f32>(sum / w, near); }
    return vec4<f32>(sum / w, select(far, 0.0, w < 0.1));
}

/// How far anything near spreads here, by tiles of 8 x 8.
@fragment
fn fs_tiles(v: Out) -> @location(0) vec4<f32> {
    let at = vec2<i32>(v.pos.xy) * 8;
    let most = vec2<i32>(textureDimensions(src)) - 1;
    var r = 0.0;
    for (var i = 0; i < 64; i++) {
        r = max(r, -textureLoad(src, min(at + vec2<i32>(i % 8, i / 8), most), 0).a);
    }
    return vec4<f32>(r);
}
/// The same with what reaches over from the tiles around.
@fragment
fn fs_reach(v: Out) -> @location(0) vec4<f32> {
    let at = vec2<i32>(v.pos.xy);
    let most = vec2<i32>(textureDimensions(src)) - 1;
    let n = i32(ceil(u.focus.z / 8.0));
    var r = 0.0;
    for (var y = -n; y <= n; y++) {
        for (var x = -n; x <= n; x++) {
            let there = textureLoad(src, clamp(at + vec2<i32>(x, y), vec2<i32>(0), most), 0).r;
            let away = (length(vec2<f32>(f32(x), f32(y))) - 1.5) * 8.0;
            if there > away { r = max(r, there); }
        }
    }
    return vec4<f32>(r);
}

/// Edge of an opening with straight blades, 0..1 of the circle around it.
fn blade(angle: f32) -> f32 {
    if u.focus.w < 3.0 { return 1.0; }
    let part = 6.2831853 / u.focus.w;
    let x = angle - part * floor(angle / part) - part * 0.5;
    return cos(part * 0.5) / cos(x);
}
fn taps(r: f32) -> i32 {
    return i32(clamp(r * r * 0.6, 12.0, 220.0));
}

/// One texel and not a mix of several, which would carry what is sharp into the blur.
fn point(at: vec2<f32>) -> vec4<f32> {
    return textureLoad(src, clamp(vec2<i32>(floor(at)), vec2<i32>(0), vec2<i32>(textureDimensions(src)) - 1), 0);
}

/// What lies behind the focus: gathers from all points whose disc reaches here.
@fragment
fn fs_far(v: Out) -> @location(0) vec4<f32> {
    let here = textureSampleLevel(src, smp, v.uv, 0.0);
    // Beside something sharp the background goes on behind its edge.
    let r = max(here.a, 3.0);
    var sum = vec4<f32>(here.rgb, 1.0) * select(0.001, 1.0, here.a > 0.5);
    let n = taps(r);
    for (var i = 0; i < n; i++) {
        let turn = f32(i) * 2.39996323;
        let away = sqrt((f32(i) + 0.5) / f32(n)) * r;
        let off = vec2<f32>(cos(turn) * u.step.w, sin(turn)) * away * blade(turn);
        let c = point(v.pos.xy + off);
        let w = clamp(c.a - away + 1.0, 0.0, 1.0) * step(0.25, c.a);
        sum += vec4<f32>(c.rgb, 1.0) * w;
    }
    return vec4<f32>(sum.rgb / sum.w, 1.0);
}
/// What lies before the focus and covers what is behind it with a soft edge, which is the alpha. `a` holds its reach.
@fragment
fn fs_near(v: Out) -> @location(0) vec4<f32> {
    let r = textureSampleLevel(a, smp, v.uv, 0.0).r;
    if r < 0.75 { return vec4<f32>(0.0); }
    var sum = vec4<f32>(0.0);
    let n = taps(r);
    for (var i = 0; i < n; i++) {
        let turn = f32(i) * 2.39996323;
        let away = sqrt((f32(i) + 0.5) / f32(n)) * r;
        let off = vec2<f32>(cos(turn) * u.step.w, sin(turn)) * away * blade(turn);
        let c = point(v.pos.xy + off);
        let own = max(-c.a, 1.0);
        // Its light is spread over its whole disc.
        let w = clamp(-c.a - away + 1.0, 0.0, 1.0) * smoothstep(0.4, 1.2, -c.a) / (own * own);
        sum += vec4<f32>(c.rgb, 1.0) * w;
    }
    let cover = clamp(sum.w * r * r / f32(n) * 1.1, 0.0, 1.0);
    return vec4<f32>(sum.rgb / max(sum.w, 1e-6), 1.0) * cover;
}
/// Closes the gaps between the samples.
@fragment
fn fs_fill(v: Out) -> @location(0) vec4<f32> {
    var sum = textureSampleLevel(src, smp, v.uv, 0.0) * 2.0;
    for (var i = 0; i < 8; i++) {
        let t = f32(i) * 0.7853982;
        sum += textureSampleLevel(src, smp, v.uv + vec2<f32>(cos(t), sin(t)) * 1.3 * u.size.zw, 0.0);
    }
    return sum / 10.0;
}
/// The whole picture, still light. `a`: normals and depth, `b`: the far layer.
@fragment
fn fs_far_in(v: Out) -> @location(0) vec4<f32> {
    let at = vec2<i32>(v.pos.xy);
    let most = vec2<i32>(textureDimensions(src)) - 1;
    let c = textureLoad(src, at, 0);
    let r = spread(textureLoad(a, at, 0).w);
    let k = smoothstep(0.6, 2.4, r);
    var out = mix(c.rgb, textureSampleLevel(b, smp, v.uv, 0.0).rgb, k);
    if k < 0.5 { return vec4<f32>(out, c.a); }
    // The smooth outline of something sharp reaches further than one depth for each pixel says: that part stays on top.
    var least = r;
    var off = vec2<i32>(0);
    for (var i = 0; i < 9; i++) {
        let o = vec2<i32>(i % 3, i / 3) - 1;
        let n = abs(spread(textureLoad(a, clamp(at + o, vec2<i32>(0), most), 0).w));
        if n < least { least = n; off = o; }
    }
    if least < 0.6 {
        let front = textureLoad(src, clamp(at + off, vec2<i32>(0), most), 0).rgb;
        let behind = textureLoad(src, clamp(at - off, vec2<i32>(0), most), 0).rgb;
        let span = front - behind;
        out = mix(out, front, clamp(dot(c.rgb - behind, span) / max(dot(span, span), 5e-4), 0.0, 0.5));
    }
    return vec4<f32>(out, c.a);
}
/// `a`: the near layer.
@fragment
fn fs_near_in(v: Out) -> @location(0) vec4<f32> {
    let c = textureLoad(src, vec2<i32>(v.pos.xy), 0);
    let near = textureSampleLevel(a, smp, v.uv, 0.0);
    return vec4<f32>(c.rgb * (1.0 - near.a) + near.rgb, c.a);
}

// ------------------------------------------------------------ glass and film

/// Light that reaches the back of the film: mostly red and green, blue stays in the layers above.
fn returned(c: vec3<f32>) -> f32 {
    let top = max(c.r, max(c.g, c.b));
    // Whites that were cut off get their brightness back.
    return dot(c * (1.0 + u.halo.y * pow(top, 6.0)), vec3<f32>(0.6, 0.35, 0.05));
}
@fragment
fn fs_returned(v: Out) -> @location(0) vec4<f32> {
    return vec4<f32>(returned(to_linear(textureSampleLevel(src, smp, v.uv, 0.0).rgb)));
}
@fragment
fn fs_copy(v: Out) -> @location(0) vec4<f32> {
    return textureSampleLevel(src, smp, v.uv, 0.0);
}
/// One direction of a Gaussian blur.
@fragment
fn fs_gauss(v: Out) -> @location(0) vec4<f32> {
    var sum = textureSampleLevel(src, smp, v.uv, 0.0);
    var total = 1.0;
    let k = 0.5 / (u.step.z * u.step.z);
    let n = i32(ceil(u.step.z * 3.0));
    for (var i = 1; i <= n; i += 2) {
        let x = f32(i);
        let w0 = exp(-x * x * k);
        let w1 = exp(-(x + 1.0) * (x + 1.0) * k);
        let w = w0 + w1;
        let d = (x + w1 / w) * u.step.xy;
        sum += (textureSampleLevel(src, smp, v.uv + d, 0.0) + textureSampleLevel(src, smp, v.uv - d, 0.0)) * w;
        total += 2.0 * w;
    }
    return sum / total;
}

fn chance(at: vec2<f32>, k: f32) -> f32 {
    let q = fract(vec3<f32>(at.xyx + k * 17.13) * vec3<f32>(0.1031, 0.1030, 0.0973));
    let r = q + dot(q, q.yzx + 33.33);
    return fract((r.x + r.y) * r.z);
}
/// Clumps of silver without corners, around 0.
fn clump(at: vec2<f32>, k: f32) -> f32 {
    let i = floor(at);
    let f = fract(at);
    let w = f * f * (3.0 - 2.0 * f);
    let x0 = mix(chance(i, k), chance(i + vec2<f32>(1.0, 0.0), k), w.x);
    let x1 = mix(chance(i + vec2<f32>(0.0, 1.0), k), chance(i + 1.0, k), w.x);
    return (mix(x0, x1, w.y) - 0.5) * 1.9;
}

/// Where a place on the film comes from through a bent lens.
fn bent(uv: vec2<f32>, more: f32) -> vec2<f32> {
    let size = vec2<f32>(u.white.w, u.fog.w);
    let half = 0.5 * length(size);
    let p = (uv - 0.5) * size / half * u.glass.y;
    let d = max(1.0 + u.glass.x * dot(p, p), 0.02);
    return p / d * (1.0 + more * dot(p, p)) * half / size * u.step.xy + 0.5;
}

/// The finished picture through the glass onto the film. `a`: tight halo, `b`: wide halo.
@fragment
fn fs_develop(v: Out) -> @location(0) vec4<f32> {
    let uv = (v.uv - 0.5) / u.step.xy + 0.5;
    if any(abs(uv - 0.5) > vec2<f32>(0.5)) { return vec4<f32>(0.0, 0.0, 0.0, 1.0); }
    let at = bent(uv, 0.0);
    var e = textureSampleLevel(src, smp, at, 0.0).rgb;
    if u.glass.z > 0.0 {
        // Red and blue are drawn a little larger and smaller than green, more so towards the corners.
        let k = u.glass.z * 0.006;
        e.r = textureSampleLevel(src, smp, bent(uv, -k), 0.0).r;
        e.b = textureSampleLevel(src, smp, bent(uv, k), 0.0).b;
    }
    var c = to_linear(e);
    if u.halo.x > 0.0 {
        // An even surface shows none: only light from brighter neighbours counts.
        let light = mix(textureSampleLevel(a, smp, at, 0.0).r, textureSampleLevel(b, smp, at, 0.0).r, u.halo.z);
        let sum = c + max(light - returned(c), 0.0) * u.halo.x * u.tint.rgb;
        c = sum / (1.0 + max(sum - 1.0, vec3<f32>(0.0)) * 0.6);
    }
    let q = (uv - 0.5) * 2.0;
    c *= 1.0 - u.glass.w * smoothstep(0.35, 1.05, length(q) / 1.41421356);
    if u.tint.w > 0.5 {
        // Three layers see a mix of colors, answer with a curve of their own, and give their dyes.
        var x = vec3<f32>(dot(c, u.m0.xyz), dot(c, u.m1.xyz), dot(c, u.m2.xyz));
        if u.m1.w > 0.5 { x = vec3<f32>(x.x); }
        let m = pow(max(x, vec3<f32>(0.0)) * u.gain.xyz, u.g.xyz);
        var f = clamp(m / (m + u.s.xyz) / u.white.xyz, vec3<f32>(0.0), vec3<f32>(1.0));
        let d = -log(max(f, vec3<f32>(1e-4)));
        let even = vec3<f32>((d.x + d.y + d.z) / 3.0);
        f = exp(-max(even + (d - even) * u.m0.w, vec3<f32>(0.0)));
        c = mix(c, u.fog.xyz + (1.0 - u.fog.xyz) * f, u.m2.w);
    }
    e = to_srgb(c);
    if u.g.w > 0.0 {
        // Two sizes of clumps, mostly brightness with a little color, strongest in the middle tones.
        let cell = uv * vec2<f32>(u.white.w, u.fog.w) / u.s.w;
        let k = floor(u.halo.w * 24.0) % 64.0;
        let n = clump(cell, k) * 0.7 + clump(cell * 0.5 + 3.3, k + 11.0) * 0.5;
        let tinted = vec3<f32>(clump(cell, k + 31.0), clump(cell, k + 47.0), clump(cell, k + 59.0)) * select(0.3, 0.0, u.m1.w > 0.5);
        let l = dot(e, vec3<f32>(0.2126, 0.7152, 0.0722));
        let away = 2.0 * l - 1.0;
        e += (vec3<f32>(n) + tinted) * u.g.w * 0.3 * (1.0 - 0.65 * away * away);
    }
    let n = fract(52.9829189 * fract(dot(v.pos.xy, vec2<f32>(0.06711056, 0.00583715))));
    return vec4<f32>(e + (n - 0.5) / 255.0, 1.0);
}
