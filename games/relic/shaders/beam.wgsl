// Light beam: bright core, soft rim, dust drifting along it.
fn surface(in: SurfaceIn, base: Surface) -> Surface {
    var s = base;
    let rim = abs(dot(in.normal, in.view));
    let dust = 0.7 + 0.5 * noise3(in.world_position * 3.0 + vec3<f32>(in.time * 1.4, in.time * 0.3, 0.0));
    s.emission = base.emission * pow(rim, 1.6) * dust;
    s.albedo = vec3<f32>(0.0);
    return s;
}
