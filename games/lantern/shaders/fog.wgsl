// Slow mist in two layers, thicker near the bottom of the level.
fn fragment(in: FragmentIn, color: vec4<f32>) -> vec4<f32> {
    let p = in.uv * in.size;
    let a = fbm2(p * vec2<f32>(0.0040, 0.0085) + vec2<f32>(in.time * 0.035, in.time * 0.01));
    let b = fbm2(p * vec2<f32>(0.0090, 0.0190) - vec2<f32>(in.time * 0.06, in.time * 0.012) + 7.0);
    let m = smoothstep(0.38, 0.85, a * 0.62 + b * 0.38);
    return vec4<f32>(params.tint.rgb, m * params.amount * (0.55 + 0.9 * in.uv.y));
}
