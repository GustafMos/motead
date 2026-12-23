// Everything flat: sprites, tiles, shapes, lines, text, particles and the UI. One instance is
// one quad or triangle. Colors are sRGB with straight alpha until the end of the fragment stage.

struct Globals {
    size: vec4<f32>,      // target width, height and their inverses
    view_x: vec4<f32>,    // inverse of the 2D view: x axis, y axis
    view_t: vec4<f32>,    // its translation; time in w
    ambient: vec4<f32>,   // CanvasModulate color
}
@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var data_tex: texture_2d<f32>;
@group(0) @binding(2) var light_tex: texture_2d<f32>;
@group(0) @binding(3) var linear_smp: sampler;

@group(1) @binding(0) var t0: texture_2d<f32>;
@group(1) @binding(1) var t1: texture_2d<f32>;
@group(1) @binding(2) var t2: texture_2d<f32>;
@group(1) @binding(3) var t3: texture_2d<f32>;
@group(1) @binding(4) var t4: texture_2d<f32>;
@group(1) @binding(5) var t5: texture_2d<f32>;
@group(1) @binding(6) var t6: texture_2d<f32>;
@group(1) @binding(7) var t7: texture_2d<f32>;
@group(1) @binding(8) var s0: sampler;
@group(1) @binding(9) var s1: sampler;
@group(1) @binding(10) var s2: sampler;
@group(1) @binding(11) var s3: sampler;
@group(1) @binding(12) var s4: sampler;
@group(1) @binding(13) var s5: sampler;
@group(1) @binding(14) var s6: sampler;
@group(1) @binding(15) var s7: sampler;

//PARAMS
@group(2) @binding(0) var<uniform> params: Params;

/// What a project shader gets.
struct FragmentIn {
    uv: vec2<f32>,          // 0..1 over the drawn quad or image frame
    texture_uv: vec2<f32>,  // coordinates in the image; pass to sample_texture
    position: vec2<f32>,    // pixels in the node's own space
    world_position: vec2<f32>,
    screen_uv: vec2<f32>,
    size: vec2<f32>,        // size of the quad in the node's own space
    time: f32,
    slot: u32,
    region: vec4<f32>,      // lowest and highest texture_uv of this frame of the image
}

const IMAGE: u32 = 0u;
const BOX: u32 = 1u;
const SHAPE: u32 = 2u;
const TRIANGLE: u32 = 3u;
const DOT: u32 = 4u;
const SCREEN: u32 = 5u;
const PATH: u32 = 6u;
const GROUP: u32 = 7u;
const LIGHT: u32 = 8u;
const ADD: u32 = 1u;
const MULTIPLY: u32 = 2u;
const PREMULTIPLIED: u32 = 4u;
const LIT: u32 = 8u;
const SMOOTH_EDGE: u32 = 16u;
const FILTER: u32 = 32u;

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) rect: vec4<f32>,
    @location(3) @interpolate(flat) color: vec4<f32>,
    // kind | slot << 8 | flags << 16, first data texel, clip texel, id
    @location(4) @interpolate(flat) info: vec4<u32>,
    @location(5) extra: vec2<f32>,
    /// Part of the image that may be read: lowest and highest uv.
    @location(6) @interpolate(flat) region: vec4<f32>,
}

@vertex
fn vs_main(
    @builtin(vertex_index) i: u32,
    @location(0) m: vec4<f32>,
    @location(1) t: vec4<f32>,
    @location(2) rect: vec4<f32>,
    @location(3) uv: vec4<f32>,
    @location(4) color: vec4<f32>,
    @location(5) info: vec4<u32>,
    @location(6) plane: vec4<f32>,
) -> Out {
    var o: Out;
    var corner = vec2<f32>(f32(i & 1u), f32(i >> 1u));
    let kind = info.x & 255u;
    if kind == TRIANGLE {
        // rect holds two corners and uv the third; uv.zw and t.w are coverage.
        var p = array<vec2<f32>, 4>(rect.xy, rect.zw, uv.xy, uv.xy);
        var cover = array<f32, 4>(uv.z, uv.w, t.w, t.w);
        o.local = p[i];
        o.extra = vec2<f32>(cover[i], 0.0);
        o.uv = p[i];
        if info.y != 0u {
            o.uv = p[i] * data(info.y).xy;
        }
    } else {
        // Grow by the soft margin: t.z for blur, one pixel for smooth edges.
        let size = max(abs(rect.zw), vec2<f32>(1e-6));
        let px = vec2<f32>(1.0) / max(vec2<f32>(length(m.xy), length(m.zw)), vec2<f32>(1e-6));
        var grow = vec2<f32>(t.z);
        if (kind != PATH && kind != IMAGE && kind != LIGHT) || ((info.x >> 16u) & SMOOTH_EDGE) != 0u {
            grow += px;
        }
        let c = corner * (size + grow * 2.0) - grow;
        o.local = rect.xy + c;
        o.uv = uv.xy + (uv.zw - uv.xy) * c / size;
        o.extra = vec2<f32>(0.0);
    }
    let p = m.xy * o.local.x + m.zw * o.local.y + t.xy;
    if kind == LIGHT { o.extra = p; }
    let w = dot(plane.xy, o.local) + plane.z;
    o.pos = vec4<f32>(p.x * g.size.z * 2.0 - w, w - p.y * g.size.w * 2.0, 0.0, w);
    o.rect = rect;
    o.color = color;
    o.region = vec4<f32>(min(uv.xy, uv.zw), max(uv.xy, uv.zw));
    if kind == LIGHT { o.region = uv; }
    if kind == TRIANGLE || all(o.region == vec4<f32>(0.0, 0.0, 1.0, 1.0)) {
        o.region = vec4<f32>(-1e9, -1e9, 1e9, 1e9);
    }
    if kind == GROUP {
        o.region = uv;
    }
    o.info = info;
    return o;
}

fn data(i: u32) -> vec4<f32> {
    return textureLoad(data_tex, vec2<i32>(i32(i % 1024u), i32(i / 1024u)), 0);
}

fn image_size(slot: u32) -> vec2<f32> {
    switch slot {
        case 0u: { return vec2<f32>(textureDimensions(t0)); }
        case 1u: { return vec2<f32>(textureDimensions(t1)); }
        case 2u: { return vec2<f32>(textureDimensions(t2)); }
        case 3u: { return vec2<f32>(textureDimensions(t3)); }
        case 4u: { return vec2<f32>(textureDimensions(t4)); }
        case 5u: { return vec2<f32>(textureDimensions(t5)); }
        case 6u: { return vec2<f32>(textureDimensions(t6)); }
        default: { return vec2<f32>(textureDimensions(t7)); }
    }
}

/// Texel of the node's image, or of another place in it.
fn sample_grad(slot: u32, at: vec2<f32>, region: vec4<f32>, dx: vec2<f32>, dy: vec2<f32>) -> vec4<f32> {
    var uv = at;
    if region.x > -1e8 {
        // Neighbours in a sprite sheet must not bleed in.
        let half = 0.5 / image_size(slot);
        uv = clamp(at, region.xy + half, max(region.zw - half, region.xy + half));
    }
    switch slot {
        case 0u: { return textureSampleGrad(t0, s0, uv, dx, dy); }
        case 1u: { return textureSampleGrad(t1, s1, uv, dx, dy); }
        case 2u: { return textureSampleGrad(t2, s2, uv, dx, dy); }
        case 3u: { return textureSampleGrad(t3, s3, uv, dx, dy); }
        case 4u: { return textureSampleGrad(t4, s4, uv, dx, dy); }
        case 5u: { return textureSampleGrad(t5, s5, uv, dx, dy); }
        case 6u: { return textureSampleGrad(t6, s6, uv, dx, dy); }
        default: { return textureSampleGrad(t7, s7, uv, dx, dy); }
    }
}
fn sample_texture(in: FragmentIn, uv: vec2<f32>) -> vec4<f32> {
    return sample_grad(in.slot, uv, in.region, vec2<f32>(0.0), vec2<f32>(0.0));
}

fn hash2(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(0.1031, 0.1030));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.x * 7.13);
}
/// Smooth noise, 0..1.
fn noise2(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash2(i), hash2(i + vec2<f32>(1.0, 0.0)), u.x), mix(hash2(i + vec2<f32>(0.0, 1.0)), hash2(i + vec2<f32>(1.0, 1.0)), u.x), u.y);
}
/// Several layers of noise, 0..1.
fn fbm2(p: vec2<f32>) -> f32 {
    return noise2(p) * 0.533 + noise2(p * 2.03 + 17.1) * 0.267 + noise2(p * 4.01 + 5.3) * 0.133 + noise2(p * 8.05 + 9.7) * 0.067;
}

/// Distance to a rounded box around the origin; radii are top left, top right, bottom right, bottom left.
fn sd_box(p: vec2<f32>, half: vec2<f32>, r: vec4<f32>) -> f32 {
    let side = select(vec2<f32>(r.x, r.w), vec2<f32>(r.y, r.z), p.x > 0.0);
    let c = min(select(side.x, side.y, p.y > 0.0), min(half.x, half.y));
    let q = abs(p) - half + c;
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0))) - c;
}
fn sd_ellipse(p: vec2<f32>, r: vec2<f32>) -> f32 {
    let k = length(p / r);
    if abs(r.x - r.y) < 1e-4 {
        return length(p) - r.x;
    }
    return k * (k - 1.0) / max(length(p / (r * r)), 1e-6);
}
fn sd_segment(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    // Squared distance, and on which side.
    let e = b - a;
    let w = p - a;
    let d = w - e * clamp(dot(w, e) / dot(e, e), 0.0, 1.0);
    return vec2<f32>(dot(d, d), e.x * w.y - e.y * w.x);
}
fn sd_triangle(p: vec2<f32>, h: vec2<f32>) -> f32 {
    let a = vec2<f32>(0.0, -h.y);
    let b = vec2<f32>(h.x, h.y);
    let c = vec2<f32>(-h.x, h.y);
    let x = sd_segment(p, a, b);
    let y = sd_segment(p, b, c);
    let z = sd_segment(p, c, a);
    let d = sqrt(min(x.x, min(y.x, z.x)));
    return select(d, -d, x.y > 0.0 && y.y > 0.0 && z.y > 0.0);
}
fn sd_star(q: vec2<f32>, points: f32) -> f32 {
    // Unit star: outer radius 1, inner radius 0.45.
    let an = 3.14159265 / points;
    let a = atan2(q.x, -q.y);
    let bn = abs(a - an * 2.0 * round(a / (an * 2.0)));
    let p = length(q) * vec2<f32>(cos(bn), sin(bn));
    let s = sd_segment(p, vec2<f32>(1.0, 0.0), 0.45 * vec2<f32>(cos(an), sin(an)));
    return select(sqrt(s.x), -sqrt(s.x), s.y > 0.0);
}

/// 1 inside, 0 outside, with an edge one pixel wide. `d` and `px` are in the same unit.
fn cover(d: f32, px: f32) -> f32 {
    return clamp(0.5 - d / max(px, 1e-6), 0.0, 1.0);
}

fn erf2(x: vec2<f32>) -> vec2<f32> {
    let a = abs(x);
    let r = 1.0 + (0.278393 + (0.230389 + 0.078108 * (a * a)) * a) * a;
    let q = r * r;
    return sign(x) - sign(x) / (q * q);
}
/// Gaussian blurred rounded box: exact along x, five samples along y.
fn blurred_box(p: vec2<f32>, half: vec2<f32>, radius: f32, sigma: f32) -> f32 {
    let lo = p.y - half.y;
    let hi = p.y + half.y;
    let a = clamp(-3.0 * sigma, lo, hi);
    let b = clamp(3.0 * sigma, lo, hi);
    let step = (b - a) / 5.0;
    var y = a + step * 0.5;
    var v = 0.0;
    for (var i = 0; i < 5; i++) {
        let c = min(half.y - radius - abs(p.y - y), 0.0);
        let w = half.x - radius + sqrt(max(0.0, radius * radius - c * c));
        let e = 0.5 + 0.5 * erf2((p.x + vec2<f32>(-w, w)) * (0.70710678 / sigma));
        v += (e.y - e.x) * exp(-y * y / (2.0 * sigma * sigma)) / (2.50662827 * sigma) * step;
        y += step;
    }
    return clamp(v, 0.0, 1.0);
}

/// Color of a gradient at `t`, premultiplied. `w` is the size of a pixel along it, which softens
/// stops at the same place.
fn ramp(at: u32, n: u32, t: f32, w: f32) -> vec4<f32> {
    let colors = at + 6u + (n + 3u) / 4u;
    var c = data(colors);
    c = vec4<f32>(c.rgb * c.a, c.a);
    var four = data(at + 6u);
    var last = four.x;
    for (var i = 1u; i < n; i++) {
        if i % 4u == 0u { four = data(at + 6u + i / 4u); }
        let s = four[i % 4u];
        if t < last - w { break; }
        let next = data(colors + i);
        c = mix(c, vec4<f32>(next.rgb * next.a, next.a), clamp((t - (last + s) * 0.5) / max(s - last, w) + 0.5, 0.0, 1.0));
        last = s;
    }
    return c;
}

fn gradient(at: u32, p: vec2<f32>, half: vec2<f32>, px: f32) -> vec4<f32> {
    let head = data(at + 4u);
    let place = data(at + 5u);
    let n = u32(head.z);
    let repeat = head.y > 4.5;
    let kind = head.y - select(0.0, 4.0, repeat);
    let q = p - place.xy;
    var t = 0.0;
    var w = 0.0;
    if kind > 2.5 {
        t = fract((atan2(q.x, -q.y) - head.w) / 6.2831853);
        w = px / max(6.2831853 * length(q), 1e-3);
    } else if kind > 1.5 {
        t = length(q / place.zw);
        w = px / max(min(place.z, place.w), 1e-3);
    } else {
        let dir = vec2<f32>(sin(head.w), -cos(head.w));
        let len = max(abs(half.x * dir.x) + abs(half.y * dir.y), 1e-6) * 2.0;
        t = dot(p, dir) / len + 0.5;
        w = px / len;
    }
    w = clamp(w, 1e-5, 1.0);
    // Where the end meets the start again.
    var lo = 0.0;
    var hi = 1.0;
    if repeat {
        lo = data(at + 6u).x;
        hi = max(data(at + 6u + (n - 1u) / 4u)[(n - 1u) % 4u], lo + 1e-4);
        t = lo + fract((t - lo) / (hi - lo)) * (hi - lo);
    }
    var c = ramp(at, n, t, w);
    if repeat || kind > 2.5 {
        let d = select(t - hi, t - lo, t < (lo + hi) * 0.5) / w;
        if abs(d) < 0.5 {
            c = mix(ramp(at, n, hi, 1e-5), ramp(at, n, lo, 1e-5), d + 0.5);
        }
    }
    return vec4<f32>(c.rgb / max(c.a, 1e-5), c.a);
}

fn over(top: vec4<f32>, bottom: vec4<f32>) -> vec4<f32> {
    let a = top.a + bottom.a * (1.0 - top.a);
    return vec4<f32>((top.rgb * top.a + bottom.rgb * bottom.a * (1.0 - top.a)) / max(a, 1e-5), a);
}

/// Distance to the inside of closed lines, negative in it.
fn sd_lines(p: vec2<f32>, first: u32, n: u32, even_odd: bool) -> f32 {
    var d = 1e12;
    var winding = 0;
    for (var i = 0u; i < n; i++) {
        let l = data(first + i);
        d = min(d, sd_segment(p, l.xy, l.zw).x);
        if (l.y <= p.y) != (l.w <= p.y) {
            if l.x + (p.y - l.y) / (l.w - l.y) * (l.z - l.x) > p.x {
                winding += select(-1, 1, l.w > l.y);
            }
        }
    }
    let inside = select(winding != 0, (winding & 1) != 0, even_odd);
    return select(sqrt(d), -sqrt(d), inside);
}

fn clip_cover(first: u32, frag: vec2<f32>) -> f32 {
    var at = first;
    var c = 1.0;
    for (var i = 0; i < 16; i++) {
        if at == 0u { break; }
        let m = data(at);
        let t = data(at + 1u);
        let rect = data(at + 2u);
        let plane = data(at + 3u);
        let w = dot(plane.xy, frag) + plane.z;
        let p = (m.xy * frag.x + m.zw * frag.y + t.xy) / w;
        var px = length(m.xy);
        if any(plane.xy != vec2<f32>(0.0)) {
            px = length((m.xy - p * plane.x) / w);
        }
        let h = rect.zw * 0.5;
        if t.w > 0.5 {
            let more = data(at + 4u);
            if any(abs(p - rect.xy - h) > h + px) { return 0.0; }
            c *= cover(sd_lines(p, at + 5u, u32(more.x), more.y > 0.5), px);
        } else {
            c *= cover(sd_box(p - rect.xy - h, h, data(at + 4u)), px);
        }
        at = u32(t.z);
    }
    return c;
}

/// Coverage of a path: (width, number of lines, even-odd), then its lines. Those of a stroke
/// are followed by which of their ends are flat.
fn path_cover(at: u32, p: vec2<f32>, px: f32) -> f32 {
    let head = data(at);
    let n = u32(head.y);
    if n == 0u { return 1.0; }
    if head.x <= 0.0 {
        return cover(sd_lines(p, at + 1u, n, head.z > 0.5), px);
    }
    // Lines thinner than a pixel get fainter instead.
    let half = max(head.x, px) * 0.5;
    var d = 1e6;
    for (var i = 0u; i < n; i++) {
        let l = data(at + 1u + i * 2u);
        let flat_ends = data(at + 2u + i * 2u);
        let e = l.zw - l.xy;
        let len = max(length(e), 1e-6);
        let along = dot(p - l.xy, e) / len;
        let q = p - l.xy - e * (clamp(along, 0.0, len) / len);
        var one = length(q) - half;
        if flat_ends.x > 0.5 { one = max(one, -along); }
        if flat_ends.y > 0.5 { one = max(one, along - len); }
        d = min(d, one);
    }
    return cover(d, px) * min(head.x / px, 1.0);
}

/// Color and coverage of the instance before project shader, light and clip.
fn shade(in: Out, texel: vec4<f32>, px: f32) -> vec4<f32> {
    let kind = in.info.x & 255u;
    let at = in.info.y;
    let half = in.rect.zw * 0.5;
    let p = in.local - in.rect.xy - half;
    if kind == IMAGE {
        var c = texel * in.color;
        if ((in.info.x >> 16u) & SMOOTH_EDGE) != 0u {
            let q = abs(p) - half;
            c.a *= cover(max(q.x, q.y), px);
        }
        return c;
    }
    if kind == TRIANGLE {
        // Optional block: (uv scale, has gradient), end color, (start, direction / length).
        var c = in.color;
        if at != 0u && data(at).z > 0.0 {
            let line = data(at + 2u);
            c = mix(c, data(at + 1u), clamp(dot(in.local - line.xy, line.zw), 0.0, 1.0));
        }
        return vec4<f32>(texel.rgb, texel.a * in.extra.x) * c;
    }
    if kind == DOT {
        let d = clamp(1.0 - length(p / half), 0.0, 1.0);
        return vec4<f32>(in.color.rgb, in.color.a * d * d * (3.0 - 2.0 * d));
    }
    if kind == SHAPE {
        // color2, outline color, (shape, outline width, corner radius, param), tint
        let s = data(at + 2u);
        let tint = data(at + 3u);
        var d = 0.0;
        switch u32(s.x) {
            case 0u: { d = sd_box(p, half, vec4<f32>(s.z)); }
            case 1u: { d = sd_ellipse(p, half); }
            case 2u: { d = sd_box(p, half, vec4<f32>(min(half.x, half.y))); }
            case 3u: { d = sd_triangle(p, half); }
            case 4u: { d = sd_star(p / half, max(round(s.w), 3.0)) * min(half.x, half.y); }
            default: {
                let hole = clamp(s.w / 100.0, 0.0, 0.99);
                d = max(sd_ellipse(p, half), -sd_ellipse(p, max(half * hole, vec2<f32>(1e-3))));
            }
        }
        var fill = in.color;
        let c2 = data(at);
        if any(c2 != vec4<f32>(0.0)) {
            fill = mix(fill, c2, clamp((in.local.y - in.rect.y) / in.rect.w, 0.0, 1.0));
        }
        if s.y > 0.0 {
            fill = mix(over(data(at + 1u), fill), fill, cover(d + s.y, px));
        }
        fill *= tint;
        return vec4<f32>(fill.rgb, fill.a * cover(d, px));
    }
    if kind == PATH {
        return vec4<f32>(in.color.rgb, in.color.a * path_cover(at, in.local, px));
    }
    // BOX and SCREEN
    let radius = data(at);
    let border = data(at + 1u);
    let head = data(at + 4u);
    let blur = head.x;
    let d = sd_box(p, half, radius);
    var c = in.color * texel;
    if kind == SCREEN {
        c = texel;
    } else if head.y > 0.5 && head.y < 7.5 {
        c = over(gradient(at, p, half, px), c);
    }
    let cut = data(at + 3u);
    let ch = cut.zw * 0.5;
    if head.y > 7.5 {
        // The shadow of the box's own edge, everywhere but in the opening.
        let q = in.local - cut.xy - ch;
        let r = data(at + 5u);
        var open = cover(sd_box(q, ch, r), px);
        if blur > 0.0 {
            open = blurred_box(q, ch, min(max(max(r.x, r.y), max(r.z, r.w)), min(ch.x, ch.y)), blur * 0.5);
        }
        c.a *= (1.0 - open) * cover(d, px);
        return c;
    }
    if blur > 0.0 {
        let r = min(max(max(radius.x, radius.y), max(radius.z, radius.w)), min(half.x, half.y));
        c.a *= blurred_box(p, half, r, blur * 0.5);
    } else {
        if any(border != vec4<f32>(0.0)) {
            let lo = vec2<f32>(border.w, border.x);
            let hi = vec2<f32>(border.y, border.z);
            let ih = max(half - (lo + hi) * 0.5, vec2<f32>(0.0));
            let ir = max(radius - max(vec4<f32>(lo.y, lo.y, hi.y, hi.y), vec4<f32>(lo.x, hi.x, hi.x, lo.x)), vec4<f32>(0.0));
            c = mix(over(data(at + 2u), c), c, cover(sd_box(p - (lo - hi) * 0.5, ih, ir), px));
        }
        c.a *= cover(d, px);
    }
    if cut.z >= 0.0 {
        c.a *= 1.0 - cover(sd_box(in.local - cut.xy - ch, ch, radius), px);
    }
    return c;
}

/// Final straight color; alpha includes coverage and clips.
fn color_of(in: Out) -> vec4<f32> {
    let dx = dpdx(in.uv);
    let dy = dpdy(in.uv);
    let px = max(length(dpdx(in.local)), length(dpdy(in.local)));
    let slot = (in.info.x >> 8u) & 255u;
    let flags = in.info.x >> 16u;
    var uv = in.uv;
    if (in.info.x & 255u) == SCREEN {
        uv = in.pos.xy * g.size.zw;
    }
    // Text and small images scaled up are most of the work, so the read comes before branching.
    var texel = sample_grad(slot, uv, in.region, dx, dy);
    if (flags & FILTER) != 0u {
        let v = vec4<f32>(texel.rgb, 1.0);
        let at = in.info.y;
        texel = vec4<f32>(clamp(vec3<f32>(dot(data(at - 3u), v), dot(data(at - 2u), v), dot(data(at - 1u), v)), vec3<f32>(0.0), vec3<f32>(1.0)), texel.a);
    }
    var c = shade(in, texel, px);
    var f: FragmentIn;
    f.uv = (in.local - in.rect.xy) / in.rect.zw;
    f.texture_uv = in.uv;
    f.position = in.local;
    f.world_position = g.view_x.xy * in.pos.x + g.view_x.zw * in.pos.y + g.view_t.xy;
    f.screen_uv = in.pos.xy * g.size.zw;
    f.size = in.rect.zw;
    f.time = g.view_t.w;
    f.slot = slot;
    f.region = in.region;
    c = fragment(f, c);
    if (flags & LIT) != 0u {
        c = vec4<f32>(c.rgb * (g.ambient.rgb + textureSampleLevel(light_tex, linear_smp, f.screen_uv, 0.0).rgb), c.a);
    }
    c.a *= clip_cover(in.info.z, in.pos.xy);
    return c;
}

//USER

@fragment
fn fs_main(in: Out) -> @location(0) vec4<f32> {
    if (in.info.x & 255u) == GROUP {
        // A finished picture, or its shadow in one color, moved by the first two of uv.
        let t = textureSampleLevel(t0, s0, (in.pos.xy - in.region.xy) * g.size.zw, 0.0) * in.color.a * clip_cover(in.info.z, in.pos.xy);
        return select(t, vec4<f32>(in.color.rgb * t.a, t.a), in.region.z > 0.5);
    }
    let c = color_of(in);
    let flags = in.info.x >> 16u;
    if (flags & MULTIPLY) != 0u {
        return vec4<f32>(mix(vec3<f32>(1.0), c.rgb, c.a), 1.0);
    }
    if (flags & ADD) != 0u {
        return vec4<f32>(c.rgb * c.a, 0.0);
    }
    if (flags & PREMULTIPLIED) != 0u {
        return c;
    }
    return vec4<f32>(c.rgb * c.a, c.a);
}

@fragment
fn fs_id(in: Out) -> @location(0) vec4<f32> {
    let c = color_of(in);
    if c.a < 0.1 || in.info.w == 0u {
        discard;
    }
    return unpack4x8unorm(in.info.w);
}

/// 64 steps between 0 and 1 as bits: those from `a` to `b`.
fn steps_between(a: f32, b: f32) -> vec2<u32> {
    let lo = vec2<u32>(clamp(vec2<f32>(round(a * 64.0)) - vec2<f32>(0.0, 32.0), vec2<f32>(0.0), vec2<f32>(32.0)));
    let hi = vec2<u32>(clamp(vec2<f32>(round(b * 64.0)) - vec2<f32>(0.0, 32.0), vec2<f32>(0.0), vec2<f32>(32.0)));
    let n = hi - lo;
    let ones = select((vec2<u32>(1u) << min(n, vec2<u32>(31u))) - 1u, vec2<u32>(0xffffffffu), n == vec2<u32>(32u));
    return select(ones << min(lo, vec2<u32>(31u)), vec2<u32>(0u), n == vec2<u32>(0u));
}
/// Number of set bits. WebGL2 has no function for it.
fn bit_count(v: vec2<u32>) -> f32 {
    var x = v - ((v >> vec2<u32>(1u)) & vec2<u32>(0x55555555u));
    x = (x & vec2<u32>(0x33333333u)) + ((x >> vec2<u32>(2u)) & vec2<u32>(0x33333333u));
    x = (x + (x >> vec2<u32>(4u))) & vec2<u32>(0x0f0f0f0fu);
    x = (x * 0x01010101u) >> vec2<u32>(24u);
    return f32(x.x + x.y);
}

/// Part of a light that a point sees past the occluders, computed from their edges, so shadows
/// move smoothly and are sharp at any zoom. `at` is the block that shadow2d.rs wrote.
fn light_seen(at: u32, p: vec2<f32>) -> f32 {
    let head = data(at);        // position or direction to the light, size, number of bins
    let line = data(at + 1u);   // 1 for a sun, first bin's start and bins per pixel
    let sun = line.x > 0.5;
    var out = -head.xy;         // away from the light
    var dist = 1e9;
    var bin = 0.0;
    if sun {
        bin = (dot(p, vec2<f32>(head.y, -head.x)) - line.y) * line.z;
    } else {
        dist = max(length(p - head.xy), 1e-3);
        out = (p - head.xy) / dist;
        bin = (atan2(out.y, out.x) / 6.2831853 + 0.5) * head.w;
    }
    let list = data(at + 2u + u32(clamp(bin, 0.0, head.w - 1.0)));
    let k = select(1.0 / dist, 0.0, sun);
    let side = vec2<f32>(-out.y, out.x);
    let size = head.z * select(1.0 / dist, 1.0, sun);
    var hidden = vec2<u32>(0u);
    // Lit sides of solids: what they cover, and how far in the point is.
    var entered = vec2<u32>(0u);
    var into = 1.0;
    for (var i = 0u; i < u32(list.y); i++) {
        let edge = data(u32(list.x) + i * 2u);
        let more = data(u32(list.x) + i * 2u + 1u); // lit part of the edge, light depth or -1, nearest distance to the light
        if more.w > dist { break; }
        // Seen from the point: x across the view to the light, y towards the light.
        var a = vec2<f32>(dot(edge.xy - p, side), -dot(edge.xy - p, out));
        var b = vec2<f32>(dot(edge.zw - p, side), -dot(edge.zw - p, out));
        let front = more.z > 0.0;
        if front {
            let d = edge.zw - edge.xy;
            let to = p - edge.xy;
            let far = length(d);
            if more.x <= more.y && dot(to, vec2<f32>(d.y, -d.x)) < 0.5 * far {
                into = min(into, length(to - d * clamp(dot(to, d) / (far * far), more.x, more.y)) / more.z);
            }
        }
        if a.y > b.y { let c = a; a = b; b = c; }
        if b.y <= 0.02 || a.y >= dist { continue; }
        // Keep what is between the point and the light.
        let slope = (b - a) / max(b.y - a.y, 1e-6);
        if a.y < 0.02 { a += slope * (0.02 - a.y); }
        if b.y > dist { b += slope * (dist - b.y); }
        // Where the ends lie on the light, -1 to 1. Less than a pixel wide is as good as sharp.
        let s = vec2<f32>(a.x, b.x) / max(size * vec2<f32>(a.y, b.y), 0.75 * (1.0 - k * vec2<f32>(a.y, b.y)) + 1e-4);
        let u = smoothstep(vec2<f32>(-1.0), vec2<f32>(1.0), s);
        let lo = min(u.x, u.y);
        let hi = max(u.x, u.y);
        if front {
            entered |= steps_between(lo, hi);
        } else {
            hidden |= steps_between(lo, hi);
            if all(hidden == vec2<u32>(0xffffffffu)) { return 0.0; }
        }
    }
    // Light fades on its way into something solid.
    let dim = 1.0 - (1.0 - into) * (1.0 - into);
    return 1.0 - (bit_count(hidden) + dim * bit_count(entered & ~hidden)) / 64.0;
}

/// 2D lights: color.rgb is color times energy, color.a the falloff; uv.rgb is what shadows keep.
@fragment
fn fs_light(in: Out) -> @location(0) vec4<f32> {
    let d = length((in.local - in.rect.xy) / in.rect.zw * 2.0 - 1.0);
    var strength = 1.0;
    if in.color.a > 0.0 {
        if d >= 1.0 { discard; }
        strength = pow(1.0 - d, in.color.a);
    }
    var c = in.color.rgb;
    if in.info.y != 0u {
        c = mix(in.region.rgb, c, light_seen(in.info.y, in.extra));
    }
    return vec4<f32>(c * strength, 0.0);
}
