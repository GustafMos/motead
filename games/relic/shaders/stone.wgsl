// Old masonry: blotches, courses of blocks, moss on what looks up, lighter edges near the top.
fn surface(in: SurfaceIn, base: Surface) -> Surface {
    var s = base;
    let p = in.world_position;
    let up = in.normal.y;
    let big = fbm3(p * 0.7);
    let fine = noise3(p * 7.0);
    var c = base.albedo * (0.72 + 0.38 * big + 0.16 * fine);
    // courses: horizontal joints and staggered vertical ones on walls
    let row = p.y / params.course;
    let along = select(p.x, p.z, abs(in.normal.x) > abs(in.normal.z));
    let col = along / (params.course * 2.1) + 0.5 * floor(row) + 0.13 * hash3(vec3<f32>(floor(row), 1.0, 2.0));
    let jy = min(fract(row), 1.0 - fract(row)) * params.course;
    let jx = min(fract(col), 1.0 - fract(col)) * params.course * 2.1;
    let wall = smoothstep(0.5, 0.3, abs(up));
    let joint = 1.0 - smoothstep(0.012, 0.045, min(jx, jy));
    c = c * (1.0 - 0.38 * joint * wall);
    let block = hash3(vec3<f32>(floor(row), floor(col), 3.0));
    c = c * mix(1.0, 0.88 + 0.22 * block, wall);
    let moss = smoothstep(0.35, 0.9, up) * smoothstep(0.42, 0.62, fbm3(p * 0.9 + 7.0)) * params.moss;
    c = mix(c, vec3<f32>(0.16, 0.25, 0.07), moss * 0.8);
    s.albedo = c;
    s.roughness = 0.92;
    return s;
}
