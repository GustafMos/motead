// The background of the 3D scene, drawn where nothing else is.

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
}
@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> Out {
    var o: Out;
    o.ndc = vec2<f32>(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0);
    // Depth runs from 1 near to 0 far.
    o.pos = vec4<f32>(o.ndc, 0.0, 1.0);
    return o;
}

@fragment
fn fs_main(v: Out) -> @location(0) vec4<f32> {
    let far = g.inv_view_proj * vec4<f32>(v.ndc, 1e-6, 1.0);
    let near = g.inv_view_proj * vec4<f32>(v.ndc, 1.0, 1.0);
    let d = normalize(far.xyz / far.w - near.xyz / near.w);
    var c = g.sky_top.rgb;
    if g.env.w > 1.5 {
        c = textureSampleLevel(env_tex, env_smp, sky_uv(d), 0.0).rgb;
        if g.counts.x > 0u {
            // A disc a little larger than the real sun, darker at the rim.
            let x = acos(clamp(dot(d, g.suns[0].dir.xyz), -1.0, 1.0)) / 0.012;
            let disc = (1.0 - smoothstep(0.85, 1.0, x)) * (1.0 - 0.5 * (1.0 - sqrt(max(1.0 - x * x, 0.0))));
            c += disc * g.suns[0].color.rgb * smoothstep(-0.02, 0.05, d.y) * 25.0;
        }
    } else if g.env.w > 0.5 {
        c = sky_gradient(d, g.sky_top.rgb, g.sky_horizon.rgb, g.ground.rgb);
    }
    // Fog has no end in the sky, so it hides the horizon and thins out above.
    if g.fog.w > 0.0 || g.fog_height.y > 0.0 {
        let base = 1.0 - exp(-(g.fog.w + g.fog_height.y * 0.2) * 500.0);
        c = mix(c, g.fog.rgb, base * exp(-max(d.y, 0.0) * 7.0));
    }
    return vec4<f32>(c, 1.0);
}
