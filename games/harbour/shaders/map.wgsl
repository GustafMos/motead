// The painted map; light glides over the water.
fn fragment(in: FragmentIn, color: vec4<f32>) -> vec4<f32> {
    let sea = smoothstep(0.03, 0.12, color.b - color.r);
    let a = noise2(in.uv * vec2<f32>(90.0, 330.0) + vec2<f32>(in.time * 0.35, in.time * 0.2));
    let b = noise2(in.uv * vec2<f32>(70.0, 260.0) - vec2<f32>(in.time * 0.25, -in.time * 0.3));
    let glint = smoothstep(0.80, 1.0, a * b * 1.75);
    return vec4<f32>(color.rgb + sea * glint * vec3<f32>(0.16, 0.18, 0.15), 1.0);
}
