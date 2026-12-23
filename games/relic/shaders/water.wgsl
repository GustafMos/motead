// `albedo_texture` is not a picture but the height of the sea bed (art/seabed.png): it gives depth, foam and colour.
fn wave(p: vec2<f32>, t: f32) -> f32 {
    return sin(p.x * 0.35 + t * 1.1) * 0.5 + sin(p.y * 0.42 - t * 0.9 + p.x * 0.17) * 0.35 + sin((p.x + p.y) * 0.9 + t * 1.7) * 0.15;
}
fn displace(position: vec3<f32>, normal: vec3<f32>, uv: vec2<f32>, time: f32) -> vec3<f32> {
    return position + vec3<f32>(0.0, wave(position.xz, time) * 0.09, 0.0);
}
fn ripples(p: vec2<f32>, t: f32) -> f32 {
    return noise2w(p * 0.9 + vec2<f32>(t * 0.35, t * 0.22)) + 0.6 * noise2w(p * 2.1 - vec2<f32>(t * 0.5, -t * 0.3));
}
fn noise2w(p: vec2<f32>) -> f32 { return noise3(vec3<f32>(p.x, 0.5, p.y)); }
fn surface(in: SurfaceIn, base: Surface) -> Surface {
    var s = base;
    let p = in.world_position.xz;
    let t = in.time;
    // linear light back to the grey value, then to metres
    let g = pow(max(base.albedo.r, 0.0), 1.0 / 2.2);
    let depth = max(5.0 - g * 6.4, 0.0) + wave(p, t) * 0.12;
    let far = smoothstep(60.0, 260.0, in.depth);
    let e = 0.22;
    let r = ripples(p, t);
    let strength = 0.42 * (1.0 - far * 0.8);
    let n = vec3<f32>((r - ripples(p + vec2<f32>(e, 0.0), t)) * strength / e * 0.35, 1.0, (r - ripples(p + vec2<f32>(0.0, e), t)) * strength / e * 0.35);
    s.normal = normalize(n);
    let shallow = params.shallow.rgb;
    let deep = params.deep.rgb;
    let k = 1.0 - exp(-depth * 0.75);
    var c = mix(shallow, deep, k);
    let fres = pow(1.0 - clamp(dot(in.view, s.normal), 0.0, 1.0), 4.0);
    // foam: a line on the shore and rings that run towards it
    let nz = noise3(vec3<f32>(p.x * 1.4, t * 0.25, p.y * 1.4));
    let ring = sin(depth * 5.2 + t * 1.5 + nz * 2.5);
    var foam = smoothstep(0.30, 0.05, depth + (nz - 0.5) * 0.3);
    foam = max(foam, smoothstep(0.72, 0.95, ring) * smoothstep(1.5, 0.25, depth) * smoothstep(0.35, 0.6, nz) * 0.8);
    let caps = smoothstep(0.80, 0.90, noise3(vec3<f32>(p.x * 0.55 + t * 0.4, t * 0.12, p.y * 1.3))) * smoothstep(2.0, 4.0, depth) * 0.3 * (1.0 - far);
    foam = max(foam, caps);
    c = mix(c, vec3<f32>(0.93, 0.96, 0.92), foam);
    s.albedo = c;
    s.alpha = clamp(mix(0.45, 0.94, k) + foam + fres * 0.4, 0.0, 1.0);
    s.roughness = mix(0.12, 0.8, foam);
    s.metallic = 0.0;
    return s;
}
