// Plants: colours from the vertices, tips move in the wind.
fn displace(position: vec3<f32>, normal: vec3<f32>, uv: vec2<f32>, time: f32) -> vec3<f32> {
    let k = position.y * position.y * params.bend * 0.25;
    return position + vec3<f32>(sin(time * 1.6 + position.x * 1.3) + 0.4 * sin(time * 3.7 + position.z * 3.0), 0.0, cos(time * 1.3 + position.z)) * k * 0.4;
}
fn surface(in: SurfaceIn, base: Surface) -> Surface {
    var s = base;
    s.albedo = in.color.rgb * base.albedo * (0.8 + 0.35 * noise3(in.world_position * 0.35));
    s.normal = normalize(mix(in.normal, vec3<f32>(0.0, 1.0, 0.0), select(0.35, 0.92, params.bend > 0.2)));
    s.roughness = 1.0;
    // branches right in front of the camera dissolve
    s.alpha = select(0.0, 1.0, in.depth > 1.2 + 1.6 * hash3(floor(vec3<f32>(in.screen_uv * vec2<f32>(480.0, 270.0), 1.0))));
    return s;
}
