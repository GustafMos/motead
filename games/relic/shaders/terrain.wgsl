// Vertex colours carry the ground type; this adds facets, grain, grass speckles and wet sand.
fn surface(in: SurfaceIn, base: Surface) -> Surface {
    var s = base;
    let p = in.world_position;
    let facet = normalize(cross(dpdy(p), dpdx(p)));
    let up = select(-facet, facet, dot(facet, in.normal) > 0.0);
    s.normal = normalize(mix(in.normal, up, 0.55));
    let grain = fbm3(p * vec3<f32>(1.6, 1.6, 1.6));
    let fine = noise3(p * 9.0);
    var c = in.color.rgb;
    c = c * (0.78 + 0.32 * grain + 0.14 * fine);
    // rock strata on steep faces
    let steep = 1.0 - smoothstep(0.55, 0.8, up.y);
    let strata = 0.82 + 0.3 * smoothstep(0.35, 0.65, noise3(vec3<f32>(p.x * 0.12, p.y * 2.2, p.z * 0.12)));
    c = mix(c, c * strata, steep);
    // wet edge
    let wet = 1.0 - smoothstep(0.05, 0.5, p.y + 0.08 * sin(in.time * 0.9 + p.x * 0.15));
    c = c * (1.0 - 0.4 * wet);
    s.albedo = c;
    s.roughness = mix(0.95, 0.35, wet);
    return s;
}
