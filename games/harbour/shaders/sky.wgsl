// Night, fog and rain clouds in one veil over the map.
fn fragment(in: FragmentIn, color: vec4<f32>) -> vec4<f32> {
    let p = in.uv * vec2<f32>(3.0, 1.8) + params.look * 2.0;
    let mist = fbm2(p + vec2<f32>(in.time * 0.03, in.time * 0.01));
    let edge = distance(in.uv, vec2<f32>(0.5, 0.5));
    let fog = params.fog * smoothstep(0.25, 0.75, mist + edge * 0.3);
    let night = params.night * (0.5 + edge * 0.3) + params.wet * 0.16;
    let c = mix(vec3<f32>(0.05, 0.10, 0.24), vec3<f32>(0.90, 0.92, 0.90) * (1.0 - params.night * 0.6), fog / max(fog + night, 0.001));
    return vec4<f32>(c, clamp(fog + night * (1.0 - fog), 0.0, 0.9) + edge * edge * 0.18 * (1.0 - fog));
}
