// The background of the 3D scene, drawn where nothing else is.

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
}
@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> Out {
    var o: Out;
    o.ndc = vec2<f32>(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0);
    // Depth runs from 1 near to 0 far.
    o.pos = vec4<f32>(o.ndc, 0.0, 1.0);
    return o;
}

fn flat_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let h = vec4<f32>(hash3(vec3<f32>(i, 5.0)), hash3(vec3<f32>(i + vec2<f32>(1.0, 0.0), 5.0)), hash3(vec3<f32>(i + vec2<f32>(0.0, 1.0), 5.0)), hash3(vec3<f32>(i + 1.0, 5.0)));
    return mix(mix(h.x, h.y, u.x), mix(h.z, h.w, u.x), u.y);
}
/// Billows: large shapes, bent, with ever finer ones on them. Each octave is turned, so that no grid shows.
fn billows(p: vec2<f32>, octaves: i32) -> f32 {
    var q = p + 0.55 * vec2<f32>(flat_noise(p * 0.9 + 3.1), flat_noise(p * 0.9 + 17.7));
    var sum = 0.0;
    var k = 0.5;
    for (var i = 0; i < octaves; i++) {
        sum += k * flat_noise(q);
        q = vec2<f32>(q.x * 0.8 - q.y * 0.6, q.x * 0.6 + q.y * 0.8) * 2.13 + 7.7;
        k *= 0.5;
    }
    return sum / (1.0 - k * 2.0);
}
/// Sun or moon, stars and clouds over the gradient, seen from below.
fn weather_sky(d: vec3<f32>, under: vec3<f32>) -> vec3<f32> {
    var c = under;
    let bright = max(dot(under, vec3<f32>(0.2126, 0.7152, 0.0722)), 1e-4);
    let up = max(d.y, 0.0);
    let sun = g.suns[0].dir.xyz;
    let low = sun_low();
    let hue = sun_hue() * mix(vec3<f32>(1.0), vec3<f32>(1.0, 0.62, 0.3), low);
    let toward = max(dot(d, sun), 0.0);
    let shown = g.ground.w * f32(min(g.counts.x, 1u));
    // Clouds lie on a shell above, so that they crowd together towards the horizon.
    let cover = g.sky_top.w;
    let at = d.xz / (up + 0.16);
    let drift = g.wind.xy * g.camera.w * 0.0016;
    var lies = 0.0;
    var light = 0.0;
    var veil = 0.0;
    if cover > 0.0 && up > 0.0 {
        let p = at * 1.25 - drift;
        let n = billows(p, 6);
        let least = mix(0.71, 0.24, cover);
        lies = smoothstep(least, least + mix(0.13, 0.3, cover), n) * smoothstep(0.0, 0.09, up);
        // Bright where there is less cloud on the way to the sun; the thick middle is darker.
        let less = n - billows(p + normalize(sun.xz + 1e-4) * 0.16, 4);
        light = clamp(0.62 + less * 3.4 - smoothstep(least, least + 0.5, n) * 0.38, 0.0, 1.0);
        // High and thin, drawn out by the wind.
        let along = normalize(g.wind.xy + 1e-4);
        let high = vec2<f32>(dot(at, along) * 0.35, dot(at, vec2<f32>(-along.y, along.x)) * 1.6) - vec2<f32>(length(drift) * 0.2, 0.0);
        veil = smoothstep(0.5, 0.85, billows(high + 40.0, 4)) * 0.4 * smoothstep(0.02, 0.3, up);
    }
    if g.sky_horizon.w > 0.0 && up > 0.0 {
        let q = d * 190.0;
        let cell = floor(q);
        let one = hash3(cell);
        if one > 0.99 {
            let off = length(fract(q) - 0.5 - 0.25 * (vec3<f32>(fract(one * 913.0), fract(one * 3571.0), fract(one * 7919.0)) - 0.5));
            let size = fract(one * 517.0);
            c += vec3<f32>(0.75, 0.85, 1.0) * smoothstep(0.34, 0.0, off) * (0.1 + 0.9 * size * size * size) * g.sky_horizon.w * smoothstep(0.02, 0.3, up) * 0.9;
        }
    }
    // The sky is brighter around the sun.
    c = sunned(c, d, bright, shown);
    c = mix(c, mix(under, vec3<f32>(bright), 0.4) * 1.12 + hue * bright * 0.25 * shown, veil);
    let away = acos(clamp(dot(d, sun), -1.0, 1.0)) / 0.017;
    c += hue * min(shown * 4.0, 1.0) * (1.0 - smoothstep(0.85, 1.05, away)) * (0.5 + mix(5.0, 2.2, low) * shown);
    // Clouds take the color of the horizon below and of the sun on top; a closed ceiling is grey.
    let shade = mix(under, vec3<f32>(bright), 0.55) * mix(0.8, 0.62, cover);
    let lit = (mix(g.sky_horizon.rgb, vec3<f32>(bright), 0.35) * 1.2 + hue * bright * 1.15 * shown) * mix(1.0, 0.86, cover);
    let rim = hue * bright * shown * pow(toward, 12.0) * (1.0 - lies) * 2.2;
    return mix(c, mix(shade, lit, light) + rim, lies * 0.97);
}

@fragment
fn fs_main(v: Out) -> @location(0) vec4<f32> {
    let far = g.inv_view_proj * vec4<f32>(v.ndc, 1e-6, 1.0);
    let near = g.inv_view_proj * vec4<f32>(v.ndc, 1.0, 1.0);
    let d = normalize(far.xyz / far.w - near.xyz / near.w);
    var c = g.sky_top.rgb;
    if g.env.w > 1.5 {
        c = textureSampleLevel(env_tex, env_smp, sky_uv(d), 0.0).rgb;
        if g.counts.x > 0u {
            // A disc a little larger than the real sun, darker at the rim.
            let x = acos(clamp(dot(d, g.suns[0].dir.xyz), -1.0, 1.0)) / 0.012;
            let disc = (1.0 - smoothstep(0.85, 1.0, x)) * (1.0 - 0.5 * (1.0 - sqrt(max(1.0 - x * x, 0.0))));
            c += disc * g.suns[0].color.rgb * smoothstep(-0.02, 0.05, d.y) * 25.0;
        }
    } else if g.env.w > 0.5 {
        c = sky_gradient(d, g.sky_top.rgb, g.sky_horizon.rgb, g.ground.rgb);
        if g.sky_top.w + g.sky_horizon.w + g.ground.w > 0.0 { c = weather_sky(d, c); }
    }
    // Fog has no end in the sky, so it hides the horizon and thins out above.
    if g.fog.w > 0.0 || g.fog_height.y > 0.0 {
        let base = 1.0 - exp(-(g.fog.w + g.fog_height.y * 0.2) * 500.0);
        var haze = g.fog.rgb;
        if g.haze.x > 0.0 && g.haze.x < 1.5 { haze = mix(haze, air(d), g.haze.x); }
        c = mix(c, haze, base * exp(-max(d.y, 0.0) * 7.0));
    }
    return vec4<f32>(c, 1.0);
}
