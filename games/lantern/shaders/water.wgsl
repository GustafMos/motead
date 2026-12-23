// Black water with a moving skin and slow glints.
fn fragment(in: FragmentIn, color: vec4<f32>) -> vec4<f32> {
    let p = in.uv * in.size;
    let wave = sin(p.x * 0.055 + in.time * 1.7) * 2.2 + sin(p.x * 0.021 - in.time * 1.1) * 2.6 + 5.0;
    let d = p.y - wave;
    if (d < 0.0) { return vec4<f32>(0.0); }
    let skin = 1.0 - smoothstep(0.0, 2.6, d);
    let n = noise2(vec2<f32>(p.x * 0.03 + in.time * 0.35, p.y * 0.12 - in.time * 0.15)) * noise2(vec2<f32>(p.x * 0.05 - in.time * 0.5, p.y * 0.2));
    let glint = smoothstep(0.36, 0.5, n) * exp(-d * 0.025);
    let depth = clamp(d / 130.0, 0.0, 1.0);
    var c = mix(params.top.rgb, params.deep.rgb, depth);
    c = mix(c, vec3<f32>(0.72, 0.95, 0.98), max(skin * 0.75, glint * 0.4));
    return vec4<f32>(c, mix(0.66, 0.97, depth) + skin * 0.2);
}
