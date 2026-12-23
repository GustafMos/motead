// The Dark: a boiling front edge on the right side, solid black behind it. `reach` is how far the edge moves in pixels.
fn fragment(in: FragmentIn, color: vec4<f32>) -> vec4<f32> {
    let p = in.uv * in.size;
    let t = in.time;
    let n = fbm2(vec2<f32>(p.x * 0.010 - t * 0.8, p.y * 0.012 + t * 0.25)) * 0.65 + fbm2(vec2<f32>(p.x * 0.03 - t * 1.7, p.y * 0.034 - t * 0.5)) * 0.35;
    let edge = in.size.x - p.x - params.reach * (0.15 + n * 1.5);
    let a = smoothstep(-2.0, 34.0, edge);
    let rim = smoothstep(-2.0, 16.0, edge) * (1.0 - smoothstep(16.0, 90.0, edge));
    let c = mix(vec3<f32>(0.012, 0.010, 0.03), params.rim.rgb, rim * (0.25 + 0.75 * n) * 0.8);
    return vec4<f32>(c, a * params.strength);
}
