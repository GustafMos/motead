// Bakes the sky for lighting: the sky itself, its reflections at rising roughness, and its
// diffuse light. Runs only when the sky changes.

struct Bake {
    top: vec4<f32>,
    horizon: vec4<f32>,
    ground: vec4<f32>,
    sun: vec4<f32>,       // direction, energy
    settings: vec4<f32>,  // sky kind, roughness
}
@group(0) @binding(0) var<uniform> b: Bake;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var smp: sampler;
const PI: f32 = 3.14159265;

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}
@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> Out {
    let c = vec2<f32>(f32(i & 1u) * 2.0, f32(i >> 1u) * 2.0);
    return Out(vec4<f32>(c * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0), c);
}

fn sky_uv(d: vec3<f32>) -> vec2<f32> {
    let e = asin(clamp(d.y, -1.0, 1.0)) / (PI * 0.5);
    return vec2<f32>(atan2(d.x, -d.z) / (2.0 * PI) + 0.5, 0.5 - 0.5 * sign(e) * sqrt(abs(e)));
}
fn direction(uv: vec2<f32>) -> vec3<f32> {
    let s = 1.0 - 2.0 * uv.y;
    let e = sign(s) * s * s * PI * 0.5;
    let a = (uv.x - 0.5) * 2.0 * PI;
    return vec3<f32>(cos(e) * sin(a), sin(e), -cos(e) * cos(a));
}

/// Light scattered once in an atmosphere of air and dust (Nishita's model).
fn atmosphere(d0: vec3<f32>, sun: vec3<f32>) -> vec3<f32> {
    let ground_r = 6371e3;
    let top_r = 6471e3;
    let rayleigh = vec3<f32>(5.5e-6, 13.0e-6, 22.4e-6);
    let mie = 6e-6;
    // Below the horizon the ground reflects the light from just above it.
    let below = clamp(-d0.y * 6.0, 0.0, 1.0);
    let d = normalize(vec3<f32>(d0.x, max(d0.y, 0.001), d0.z));
    let o = vec3<f32>(0.0, ground_r + 200.0, 0.0);
    let bq = dot(o, d);
    let len = -bq + sqrt(max(bq * bq - dot(o, o) + top_r * top_r, 0.0));
    let step = len / 24.0;
    var depth = vec2<f32>(0.0);
    var sum_r = vec3<f32>(0.0);
    var sum_m = vec3<f32>(0.0);
    for (var i = 0; i < 24; i++) {
        let p = o + d * step * (f32(i) + 0.5);
        let h = length(p) - ground_r;
        let dens = exp(vec2<f32>(-h / 8000.0, -h / 1200.0)) * step;
        depth += dens;
        let q = dot(p, sun);
        let l = -q + sqrt(max(q * q - dot(p, p) + top_r * top_r, 0.0));
        var light = vec2<f32>(0.0);
        for (var j = 0; j < 6; j++) {
            let lp = p + sun * l / 6.0 * (f32(j) + 0.5);
            let lh = max(length(lp) - ground_r, 0.0);
            light += exp(vec2<f32>(-lh / 8000.0, -lh / 1200.0)) * l / 6.0;
        }
        let tau = rayleigh * (depth.x + light.x) + mie * 1.1 * (depth.y + light.y);
        // Points in the shadow of the earth stay dark.
        let shade = smoothstep(-0.15, 0.05, dot(normalize(p), sun));
        sum_r += exp(-tau) * dens.x * shade;
        sum_m += exp(-tau) * dens.y * shade;
    }
    let mu = dot(d, sun);
    let k = 0.76;
    let phase_r = 3.0 / (16.0 * PI) * (1.0 + mu * mu);
    let phase_m = 3.0 / (8.0 * PI) * ((1.0 - k * k) * (1.0 + mu * mu)) / ((2.0 + k * k) * pow(1.0 + k * k - 2.0 * k * mu, 1.5));
    var c = (sum_r * rayleigh * phase_r + sum_m * mie * phase_m) * 11.0;
    // Second and later bounces, roughly, and a little light at night.
    c += (sum_r * rayleigh) * 0.25 + vec3<f32>(0.0012, 0.002, 0.004);
    return mix(c, b.ground.rgb * (dot(c, vec3<f32>(0.3333)) * 0.9), below);
}

@fragment
fn fs_sky(v: Out) -> @location(0) vec4<f32> {
    let d = direction(v.uv);
    if b.settings.x > 1.5 {
        return vec4<f32>(atmosphere(d, b.sun.xyz) * b.sun.w, 1.0);
    }
    if b.settings.x < 0.5 {
        return vec4<f32>(b.top.rgb, 1.0);
    }
    if d.y >= 0.0 {
        return vec4<f32>(mix(b.horizon.rgb, b.top.rgb, pow(d.y, 0.55)), 1.0);
    }
    return vec4<f32>(mix(b.horizon.rgb, b.ground.rgb, 1.0 - exp(d.y * 9.0)), 1.0);
}

fn spread(i: u32, n: u32) -> vec2<f32> {
    // Golden ratio lattice.
    return vec2<f32>((f32(i) + 0.5) / f32(n), fract(f32(i) * 0.61803399));
}
fn basis(n: vec3<f32>) -> mat3x3<f32> {
    let u = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), abs(n.y) < 0.9);
    let t = normalize(cross(u, n));
    return mat3x3<f32>(t, cross(n, t), n);
}

@fragment
fn fs_reflection(v: Out) -> @location(0) vec4<f32> {
    let n = direction(v.uv);
    let m = basis(n);
    let a = b.settings.y * b.settings.y;
    var sum = vec4<f32>(0.0);
    for (var i = 0u; i < 64u; i++) {
        let x = spread(i, 64u);
        let c = sqrt((1.0 - x.x) / (1.0 + (a * a - 1.0) * x.x));
        let s = sqrt(1.0 - c * c);
        let h = m * vec3<f32>(s * cos(x.y * 2.0 * PI), s * sin(x.y * 2.0 * PI), c);
        let l = reflect(-n, h);
        let w = dot(n, l);
        if w > 0.0 {
            sum += vec4<f32>(textureSampleLevel(src, smp, sky_uv(l), 0.0).rgb * w, w);
        }
    }
    return vec4<f32>(sum.rgb / max(sum.a, 1e-4), 1.0);
}

@fragment
fn fs_irradiance(v: Out) -> @location(0) vec4<f32> {
    let m = basis(direction(v.uv));
    var sum = vec3<f32>(0.0);
    for (var i = 0u; i < 256u; i++) {
        let x = spread(i, 256u);
        let s = sqrt(x.x);
        let l = m * vec3<f32>(s * cos(x.y * 2.0 * PI), s * sin(x.y * 2.0 * PI), sqrt(1.0 - x.x));
        sum += textureSampleLevel(src, smp, sky_uv(l), 0.0).rgb;
    }
    sum /= 256.0;
    // Real surroundings are less saturated than a bare sky, which would dye all shadows.
    sum = mix(sum, vec3<f32>(dot(sum, vec3<f32>(0.2126, 0.7152, 0.0722))), 0.35);
    return vec4<f32>(sum, 1.0);
}
