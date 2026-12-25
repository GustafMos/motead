// Bakes the noise that surfaces look up. See noise.rs and `noise3` in scene.wgsl.

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

/// The same on every card: whole numbers only.
fn dice(x: i32, y: i32, z: i32) -> f32 {
    var h = bitcast<u32>(x) * 0x8da6b343u ^ bitcast<u32>(y) * 0xd8163841u ^ bitcast<u32>(z) * 0xcb1ab31fu;
    h = (h ^ (h >> 16u)) * 0x7feb352du;
    h = (h ^ (h >> 15u)) * 0x846ca68bu;
    return f32((h ^ (h >> 16u)) >> 8u) / 16777215.0;
}

/// Red: one value per point of a grid. Green: the grid above it, which is the same one 37 and 17 points further.
@fragment
fn fs_grid(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let i = vec2<i32>(at.xy);
    return vec4<f32>(dice(i.x, i.y, 0), dice((i.x + 37) & 255, (i.y + 17) & 255, 0), 0.0, 1.0);
}

const TILE: f32 = 125.0;

/// Four layers of smooth noise, each twice as fine as the last and turned by the angle of a triangle of 3, 4 and 5.
/// So every layer still meets itself at the edge of the tile.
@fragment
fn fs_layers(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let p = at.xy * TILE / 2048.0;
    var weight = array<f32, 4>(0.5, 0.28, 0.15, 0.07);
    var x = vec2<f32>(1.0, 0.0);
    var sum = 0.0;
    for (var k = 0; k < 4; k += 1) {
        let q = vec2<f32>(p.x * x.x - p.y * x.y, p.x * x.y + p.y * x.x);
        let i = floor(q);
        let f = q - i;
        let u = f * f * (3.0 - 2.0 * f);
        var v = array<f32, 4>();
        for (var c = 0; c < 4; c += 1) {
            // A corner is known by where it lies on the tile, in thousandths.
            let o = (i + vec2<f32>(f32(c & 1), f32(c >> 1u))) / dot(x, x);
            let b = vec2<i32>(round(vec2<f32>(o.x * x.x + o.y * x.y, o.y * x.x - o.x * x.y) * 1000.0));
            let t = ((b % 125000) + 125000) % 125000;
            v[c] = dice(t.x, t.y, k + 1);
        }
        sum += weight[k] * mix(mix(v[0], v[1], u.x), mix(v[2], v[3], u.x), u.y);
        x = vec2<f32>(x.x * 0.8 - x.y * 0.6, x.x * 0.6 + x.y * 0.8) * 2.0;
    }
    return vec4<f32>(sum, 0.0, 0.0, 1.0);
}
