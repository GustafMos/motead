//! Seeing the game: pictures, and the screen in words.

use crate::commands::{p, Args, Command};
use crate::{screen, show, Reply, Session};
use mote_core::anim::{active_camera2, active_camera3};
use mote_core::glam::{EulerRot, Quat, Vec2, Vec3, Vec4};
use mote_core::nodes::{self, Camera3D};
use mote_core::{NodeId, World};
use mote_render::{encode_png, Debug, FreeCamera3D, Image, Renderer, View};
use mote_runtime::resolve;
use serde_json::Value as Json;
use std::collections::BTreeMap;

const WIDTH: u32 = 960;

impl Session {
    /// The renderer for pictures, never the one of a window.
    fn shots(&mut self) -> Result<&mut Option<Renderer>, String> {
        let live = self.live;
        let slot = if live { &mut self.work.shots } else { &mut self.renderer };
        if slot.is_none() {
            *slot = Some(Renderer::new_headless(WIDTH, WIDTH * 9 / 16).map_err(|e| format!("no picture can be drawn on this computer: {e}. `mote doctor` tells what is missing; `look` and `trace` work without"))?);
        }
        Ok(slot)
    }

    /// Draw the present moment. `width` in pixels; the height follows the game's window.
    pub fn picture(&mut self, width: u32, view: &View) -> Result<Image, String> {
        let s = screen::size(&self.game.world);
        let mut r = self.shots()?.take().unwrap();
        r.resize(width, (width as f32 * s.y / s.x).round() as u32);
        let done = self.game.draw(&mut r, view, |_| vec![]).and_then(|()| r.capture());
        *self.shots()? = Some(r);
        done
    }

    /// Milliseconds that `n` pictures in the size of the window take each: for the processor, and
    /// after that until the graphics device is done.
    pub fn time_pictures(&mut self, n: usize) -> Result<Vec<(f64, f64)>, String> {
        let s = screen::size(&self.game.world);
        let mut r = self.shots()?.take().unwrap();
        r.resize(s.x.round() as u32, s.y.round() as u32);
        let mut out = vec![];
        // The first two also upload pictures and compile shaders.
        for i in 0..n + 2 {
            r.wait();
            let t = std::time::Instant::now();
            if let Err(e) = self.game.draw(&mut r, &View::default(), |_| vec![]) {
                *self.shots()? = Some(r);
                return Err(e);
            }
            let cpu = t.elapsed().as_secs_f64() * 1000.0;
            r.wait();
            if i >= 2 {
                out.push((cpu, t.elapsed().as_secs_f64() * 1000.0 - cpu));
            }
        }
        *self.shots()? = Some(r);
        Ok(out)
    }

    fn with_shots<R>(&mut self, f: impl FnOnce(&mut Renderer) -> Result<R, String>) -> Result<R, String> {
        f(self.shots()?.as_mut().unwrap())
    }
}

/// How to get from places in a smaller picture to those that `click` takes.
fn scale(s: &Session, i: &Image) -> String {
    let w = screen::size(&s.game.world).x;
    if (w - i.width as f32).abs() < 1.0 { String::new() } else { format!("; 1 pixel is {} screen units", show::num((w / i.width as f32) as f64)) }
}

/// The whole screen as it is, for replies of other commands.
pub fn plain(s: &mut Session) -> Result<(String, Vec<u8>), String> {
    let w = WIDTH.min(s.game.world.screen_size().x.round() as u32);
    let i = s.picture(w, &View::default())?;
    Ok((format!("tick {}, {}x{}{}", s.game.world.tick, i.width, i.height, scale(s, &i)), encode_png(&i)?))
}

fn vec(a: &Args, k: &str, n: usize) -> Result<Option<Vec<f32>>, String> {
    let Some(v) = a.get(k) else { return Ok(None) };
    let bad = || format!("`{k}` must be {n} numbers, got {v}");
    let list: Vec<f32> = match v {
        Json::Array(l) => l.iter().filter_map(|x| x.as_f64()).map(|x| x as f32).collect(),
        Json::String(s) => s.trim_matches(['[', ']']).split(',').filter_map(|x| x.trim().parse().ok()).collect(),
        _ => vec![],
    };
    if list.len() == n { Ok(Some(list)) } else { Err(bad()) }
}

fn place(s: &Session, a: &Args, k: &str) -> Result<Option<Vec3>, String> {
    if let Some(n) = a.str(k).filter(|t| !t.contains(',')) {
        let w = &s.game.world;
        let id = resolve(w, n)?;
        let mid = screen::world_size3(w, id).map(|(a, b)| (a + b) / 2.0);
        return Ok(Some(mid.unwrap_or_else(|| screen::place(w, id).unwrap_or_default().as_vec3())));
    }
    Ok(vec(a, k, 3)?.map(|v| Vec3::from_slice(&v)))
}

fn view(s: &Session, a: &Args) -> Result<View, String> {
    let w = &s.game.world;
    let mut v = View { hide_ui: a.get("ui").is_some() && !a.on("ui"), ..View::default() };
    for d in a.list("debug") {
        let d = d.trim();
        match d {
            "collision" => v.debug.collision = true,
            "names" => v.debug.names = true,
            "rays" => v.debug.rays = true,
            "cameras" => v.debug.cameras = true,
            "navigation" => v.debug.navigation = true,
            "wireframe" => v.debug.wireframe = true,
            "all" => v.debug = Debug { wireframe: false, collision: true, names: true, rays: true, cameras: true, navigation: true },
            _ => return Err(format!("no debug view `{d}`; there are collision, names, rays, cameras, navigation, wireframe, all")),
        }
    }
    let (eye, look) = (place(s, a, "eye")?, place(s, a, "target")?);
    if eye.is_some() || look.is_some() {
        let look = look.unwrap_or(Vec3::ZERO);
        let eye = match eye {
            Some(e) => e,
            // Far enough to see the target whole.
            None => {
                let size = a.str("target").and_then(|t| resolve(w, t).ok()).and_then(|id| screen::world_size3(w, id)).map_or(4.0, |(a, b)| (b - a).length());
                look + Vec3::new(0.6, 0.5, 1.0).normalize() * size.max(0.2) * 1.6
            }
        };
        let dir = (look - eye).try_normalize().ok_or("`eye` and `target` are the same place")?;
        let yaw = (-dir.x).atan2(-dir.z);
        let turn = Quat::from_euler(EulerRot::YXZ, yaw, dir.y.clamp(-1.0, 1.0).asin(), 0.0);
        let fov = a.num("fov").map_or_else(|| active_camera3(w).map_or(60.0, |c| w.node(c).f32(Camera3D::fov)), |f| f as f32);
        v.camera_3d = Some(FreeCamera3D { transform: mote_core::glam::Mat4::from_rotation_translation(turn, eye), fov, orthogonal: false });
    }
    let zoom = a.num("zoom").map(|z| z as f32);
    if zoom.is_some_and(|z| !(0.001..=1000.0).contains(&z)) {
        return Err("`zoom` must be above 0".into());
    }
    if a.get("center").is_some() || zoom.is_some() {
        let center = match a.str("center").filter(|t| !t.contains(',')) {
            Some(n) => screen::place(w, resolve(w, n)?).unwrap_or_default().as_vec2(),
            None => match vec(a, "center", 2)? {
                Some(c) => Vec2::from_slice(&c),
                None => active_camera2(w).map_or(screen::size(w) / 2.0, |c| screen::view2(w, c).inverse().transform_point2(screen::size(w) / 2.0)),
            },
        };
        v.camera_2d = Some((center, zoom.unwrap_or(1.0)));
    }
    Ok(v)
}

fn screenshot(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let design = s.game.world.screen_size().x.round() as u32;
    let width = a.count("width", WIDTH.min(design as usize as u32) as usize).clamp(64, 3840) as u32;
    let v = view(s, a)?;
    let at: Vec<&str> = a.list("at").into_iter().flat_map(|t| t.split(',')).map(str::trim).filter(|t| !t.is_empty()).collect();
    let file = a.str("file").map(str::to_string);
    if !at.is_empty() {
        let i = sheet(s, &at, a, width, &v)?;
        return finish(s, i, format!("{} moments, left to right, top to bottom; the tick is in the corner", at.len()), String::new(), file);
    }
    let node = a.str("node").map(|n| resolve(&s.game.world, n)).transpose()?;
    let (img, rect) = match node {
        None => (s.picture(width, &v)?, None),
        Some(id) => {
            let (i, r) = crop(s, id, a.get("width").map(|_| width), &v)?;
            (i, Some(r))
        }
    };
    let mut text = String::new();
    let mut img = img;
    if a.on("annotate") {
        text = annotate(s, &mut img, rect, v.camera_3d.map(|c| c.transform.w_axis.truncate()))?;
    }
    let mut caption = format!("tick {}, {}x{}", s.game.world.tick, img.width, img.height);
    if rect.is_none() {
        caption += &scale(s, &img);
    }
    if let Some(r) = rect {
        caption += &format!(", cut out at x {} y {} width {} height {} of the screen", show::num(r.x as f64), show::num(r.y as f64), show::num(r.z as f64), show::num(r.w as f64));
    }
    if let Some(t) = a.str("compare") {
        if rect.is_some() || a.on("annotate") {
            return Err("`compare` works on the whole, plain picture".into());
        }
        let tick = s.when(t)?;
        let old = s.visit(tick, |s| s.picture(width, &v))?;
        let d = compare(&old, &img, 8);
        text = format!("compared with tick {tick}: {}", d.text(design as f32 / img.width as f32));
        img = d.image;
        caption += "; what differs is in color, the rest is faded";
    }
    finish(s, img, caption, text, file)
}

fn finish(s: &Session, img: Image, caption: String, mut text: String, file: Option<String>) -> Result<Reply, String> {
    let png = encode_png(&img)?;
    if let Some(f) = file {
        let root = s.game.root().ok_or("a packed game has no folder")?;
        if !mote_runtime::assets::is_inside(&f) || !f.ends_with(".png") {
            return Err(format!("`file` must be a .png path inside the project, such as `.mote/look.png`, got `{f}`"));
        }
        let path = root.join(&f);
        std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(&path, &png).map_err(|e| format!("{f}: {e}"))?;
        text += &format!("{}written to {f}", if text.is_empty() { "" } else { "\n" });
    }
    let mut r = Reply::text(text);
    r.images.push((caption, png));
    Ok(r)
}

/// The surroundings of a node, drawn large enough to see it well.
fn crop(s: &mut Session, id: NodeId, width: Option<u32>, v: &View) -> Result<(Image, Vec4), String> {
    let design = screen::size(&s.game.world);
    let name = show::name(&s.game.world, id);
    if v.camera_3d.is_some() || v.camera_2d.is_some() {
        return Err("use either `node` or a free camera".into());
    }
    // Nodes know their size only in part, so what was drawn counts too.
    s.picture(design.x as u32, v)?;
    let inside = s.game.world.subtree(id);
    let seen = s.with_shots(|r| r.visible())?;
    let mut all: Vec<Vec4> = seen.iter().filter(|x| inside.contains(&x.node)).map(|x| x.rect).collect();
    all.extend(screen::bounds(&s.game.world, id));
    if all.is_empty() {
        all.extend(screen::position(&s.game.world, id).map(|p| Vec4::new(p.x - 20.0, p.y - 20.0, 40.0, 40.0)));
    }
    let b = all.into_iter().reduce(union).ok_or_else(|| format!("{name} has no place on the screen"))?;
    let pad = (b.z.max(b.w) * 0.2).max(12.0);
    let lo = Vec2::new(b.x - pad, b.y - pad).max(Vec2::ZERO).min(design - 1.0);
    let hi = Vec2::new(b.x + b.z + pad, b.y + b.w + pad).min(design);
    if hi.x - lo.x < 2.0 || hi.y - lo.y < 2.0 {
        return Err(format!("{name} is off the screen: x {}, y {}. Use `center` or `eye` to look there", show::num(b.x as f64), show::num(b.y as f64)));
    }
    let size = hi - lo;
    let k = width.map_or_else(|| (640.0 / size.x.max(size.y)).clamp(1.0, 4.0), |w| (w as f32 / size.x).clamp(0.1, 6.0));
    let k = k.min(7680.0 / design.x);
    let big = s.picture((design.x * k) as u32, v)?;
    let k = big.width as f32 / design.x;
    Ok((cut(&big, (lo * k).round(), (size * k).round()), Vec4::new(lo.x, lo.y, size.x, size.y)))
}

fn union(a: Vec4, b: Vec4) -> Vec4 {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Vec4::new(x, y, (a.x + a.z).max(b.x + b.z) - x, (a.y + a.w).max(b.y + b.w) - y)
}

fn cut(i: &Image, at: Vec2, size: Vec2) -> Image {
    let (x, y) = (at.x as u32, at.y as u32);
    let (w, h) = ((size.x as u32).clamp(1, i.width - x), (size.y as u32).clamp(1, i.height - y));
    let rgba = (y..y + h).flat_map(|r| i.rgba[((r * i.width + x) * 4) as usize..((r * i.width + x + w) * 4) as usize].iter().copied()).collect();
    Image { width: w, height: h, rgba }
}

/// Several recorded moments in one picture.
fn sheet(s: &mut Session, at: &[&str], a: &Args, width: u32, v: &View) -> Result<Image, String> {
    if at.len() > 24 {
        return Err("at most 24 moments in one picture".into());
    }
    let ticks = at.iter().map(|t| s.when(t)).collect::<Result<Vec<_>, _>>()?;
    let cols = (at.len() as f32).sqrt().ceil() as u32;
    let each = (width.max(1200) / cols).clamp(160, 640);
    let node = a.str("node").map(|n| resolve(&s.game.world, n).map(|n| s.game.world.path_of(n))).transpose()?;
    let mut tiles = vec![];
    for t in &ticks {
        tiles.push(s.visit(*t, |s| match &node {
            Some(n) => crop(s, resolve(&s.game.world, n)?, None, v).map(|c| fit(&c.0, each)),
            None => s.picture(each, v),
        })?);
    }
    let high = tiles.iter().map(|t| t.height).max().unwrap();
    let rows = (at.len() as u32).div_ceil(cols);
    let gap = 4;
    let mut out = Image { width: cols * (each + gap), height: rows * (high + gap), rgba: vec![] };
    out.rgba = [20, 20, 20, 255].repeat((out.width * out.height) as usize);
    for (i, (t, tick)) in tiles.iter().zip(&ticks).enumerate() {
        let (x, y) = (i as u32 % cols * (each + gap), i as u32 / cols * (high + gap));
        for r in 0..t.height {
            let (from, to) = ((r * t.width * 4) as usize, (((y + r) * out.width + x) * 4) as usize);
            let n = (t.width * 4) as usize;
            out.rgba[to..to + n].copy_from_slice(&t.rgba[from..from + n]);
        }
        label(&mut out, x as i32 + 2, y as i32 + 2, &tick.to_string(), [255, 220, 60]);
    }
    Ok(out)
}

/// Shrink to at most `w` pixels each way by averaging.
fn fit(i: &Image, w: u32) -> Image {
    let k = i.width.max(i.height).div_ceil(w).max(1);
    let (nw, nh) = ((i.width / k).max(1), (i.height / k).max(1));
    let mut rgba = Vec::with_capacity((nw * nh * 4) as usize);
    for y in 0..nh {
        for x in 0..nw {
            for c in 0..4 {
                let sum: u32 = (0..k * k).map(|n| i.rgba[(((y * k + n / k) * i.width + x * k + n % k) * 4 + c) as usize] as u32).sum();
                rgba.push((sum / (k * k)) as u8);
            }
        }
    }
    Image { width: nw, height: nh, rgba }
}

pub struct Difference {
    /// Part of the pixels that differ, 0..1.
    pub share: f32,
    /// Around all differences, in pixels: x, y, width, height.
    pub rect: [u32; 4],
    pub largest: u8,
    pub image: Image,
}

impl Difference {
    fn text(&self, k: f32) -> String {
        if self.share == 0.0 {
            return "no pixel differs".into();
        }
        let r = self.rect.map(|v| show::num((v as f32 * k) as f64));
        format!("{}% of the pixels differ, within x {} y {} width {} height {}; the largest difference is {} of 255", show::num(self.share as f64 * 100.0), r[0], r[1], r[2], r[3], self.largest)
    }
}

/// Pixels that differ by more than `tolerance` in any channel.
pub fn compare(a: &Image, b: &Image, tolerance: u8) -> Difference {
    let mut image = b.clone();
    if (a.width, a.height) != (b.width, b.height) {
        return Difference { share: 1.0, rect: [0, 0, b.width, b.height], largest: 255, image };
    }
    let (mut n, mut largest) = (0u32, 0);
    let (mut lo, mut hi) = ([u32::MAX; 2], [0; 2]);
    for (i, (p, q)) in a.rgba.chunks_exact(4).zip(b.rgba.chunks_exact(4)).enumerate() {
        let d = (0..3).map(|c| p[c].abs_diff(q[c])).max().unwrap();
        largest = largest.max(d);
        if d > tolerance {
            let (x, y) = (i as u32 % a.width, i as u32 / a.width);
            n += 1;
            lo = [lo[0].min(x), lo[1].min(y)];
            hi = [hi[0].max(x), hi[1].max(y)];
        } else {
            let grey = (q[0] as u32 + q[1] as u32 + q[2] as u32) / 3;
            let g = (190 + grey / 5) as u8;
            image.rgba[i * 4..i * 4 + 3].copy_from_slice(&[g; 3]);
        }
    }
    let rect = if n == 0 { [0; 4] } else { [lo[0], lo[1], hi[0] - lo[0] + 1, hi[1] - lo[1] + 1] };
    Difference { share: n as f32 / (a.width * a.height).max(1) as f32, rect, largest, image }
}

// ---------------------------------------------------------------- drawing on pictures

const GLYPHS: [[u8; 5]; 10] = [[7, 5, 5, 5, 7], [2, 6, 2, 2, 7], [7, 1, 7, 4, 7], [7, 1, 7, 1, 7], [5, 5, 7, 1, 1], [7, 4, 7, 1, 7], [7, 4, 7, 5, 7], [7, 1, 2, 2, 2], [7, 5, 7, 5, 7], [7, 5, 7, 1, 7]];

fn dot(i: &mut Image, x: i32, y: i32, c: [u8; 3]) {
    if x >= 0 && y >= 0 && (x as u32) < i.width && (y as u32) < i.height {
        let at = ((y as u32 * i.width + x as u32) * 4) as usize;
        i.rgba[at..at + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
    }
}

/// A number on a dark plate, twice the size of its dots.
fn label(i: &mut Image, x: i32, y: i32, digits: &str, c: [u8; 3]) {
    let w = digits.len() as i32 * 8 + 2;
    for (dy, dx) in (0..14).flat_map(|dy| (0..w).map(move |dx| (dy, dx))) {
        dot(i, x + dx, y + dy, [0, 0, 0]);
    }
    for (n, d) in digits.bytes().filter(u8::is_ascii_digit).enumerate() {
        for (row, bits) in GLYPHS[(d - b'0') as usize].iter().enumerate() {
            for col in (0..3).filter(|c| bits >> (2 - c) & 1 == 1) {
                for (a, b) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    dot(i, x + 2 + n as i32 * 8 + col * 2 + a, y + 2 + row as i32 * 2 + b, c);
                }
            }
        }
    }
}

const COLORS: [[u8; 3]; 6] = [[255, 80, 80], [80, 220, 120], [90, 160, 255], [255, 210, 60], [230, 110, 255], [80, 230, 230]];

/// Numbered boxes around what can be seen, and the list of what they are.
fn annotate(s: &mut Session, i: &mut Image, rect: Option<Vec4>, eye: Option<Vec3>) -> Result<String, String> {
    let size = screen::size(&s.game.world);
    let (from, k) = rect.map_or((Vec2::ZERO, i.width as f32 / size.x), |r| (Vec2::new(r.x, r.y), i.width as f32 / r.z));
    let mut things: Vec<(String, Vec4)> = seen(s)?.into_iter().filter(|t| t.share < 0.8).map(|t| (t.text(&s.game.world, eye), t.rect)).collect();
    things.extend(crate::ui::lines(s, true).into_iter().map(|(t, r)| (format!("ui {t}"), r)));
    let mut out = vec![];
    for (text, r) in things {
        let a = (Vec2::new(r.x, r.y) - from) * k;
        let b = (Vec2::new(r.x + r.z, r.y + r.w) - from) * k;
        if b.x < 0.0 || b.y < 0.0 || a.x >= i.width as f32 || a.y >= i.height as f32 || out.len() == 40 {
            continue;
        }
        let n = out.len() + 1;
        let c = COLORS[n % COLORS.len()];
        let (x0, y0, x1, y1) = (a.x as i32, a.y as i32, b.x as i32, b.y as i32);
        (x0..=x1).for_each(|x| [y0, y1].into_iter().for_each(|y| dot(i, x, y, c)));
        (y0..=y1).for_each(|y| [x0, x1].into_iter().for_each(|x| dot(i, x, y, c)));
        label(i, x0.max(0), if y0 >= 14 { y0 - 14 } else { y0.max(0) }, &n.to_string(), c);
        out.push(format!("{n}. {text}"));
    }
    Ok(if out.is_empty() { "nothing to annotate".into() } else { out.join("\n") })
}

// ---------------------------------------------------------------- the screen in words

/// A thing on the screen: a node with a script or a scene of its own, with all its parts.
struct Thing {
    node: NodeId,
    rect: Vec4,
    share: f32,
    parts: Vec<String>,
}

impl Thing {
    fn text(&self, w: &World, eye: Option<Vec3>) -> String {
        let n = w.node(self.node);
        let r = self.rect;
        let mut t = format!("{} ({}) x {} y {} {}x{} px", show::name(w, self.node), n.node_type().name(), px(r.x), px(r.y), px(r.z), px(r.w));
        if n.is(nodes::Node3D::ID) {
            if let Some(d) = distance3(w, self.node, eye) {
                t += &format!(", {} m away", show::num(d as f64));
            }
        }
        if !self.parts.is_empty() {
            let more = self.parts.len().saturating_sub(5);
            t += &format!("; parts {}{}", self.parts[..self.parts.len().min(5)].join(", "), if more > 0 { format!(" +{more}") } else { String::new() });
        }
        t
    }
}

fn px(x: f32) -> String {
    format!("{:.0}", if x == 0.0 { 0.0 } else { x })
}

fn distance3(w: &World, id: NodeId, eye: Option<Vec3>) -> Option<f32> {
    let c = match eye {
        Some(e) => e,
        None => w.xform3(active_camera3(w)?).w_axis.truncate(),
    };
    let p = screen::world_size3(w, id).map_or(w.xform3(id).w_axis.truncate(), |(a, b)| c.clamp(a, b));
    Some(c.distance(p))
}

/// The node that an agent would name when it sees this one.
fn owner(w: &World, id: NodeId) -> NodeId {
    let scene = w.scene_root();
    let mut at = id;
    while let Some(n) = w.get_node(at) {
        if at == scene || at == w.root {
            break;
        }
        if n.script_attached || n.origins.len() > 1 || n.origins.first().is_some_and(|o| &*o.path == ".") {
            return at;
        }
        at = n.parent;
    }
    id
}

/// What the last picture shows, largest first, without the UI.
fn seen(s: &mut Session) -> Result<Vec<Thing>, String> {
    let list = s.with_shots(|r| r.visible())?;
    let w = &s.game.world;
    let mut out: Vec<Thing> = vec![];
    for v in list.iter().filter(|v| w.alive(v.node) && !w.node(v.node).is(nodes::UILayer::ID)) {
        let o = owner(w, v.node);
        let part = (o != v.node).then(|| w.path_of(v.node)[w.path_of(o).len() + 1..].to_string());
        match out.iter_mut().find(|t| t.node == o) {
            Some(t) => {
                t.rect = union(t.rect, v.rect);
                t.share += v.share;
                t.parts.extend(part);
            }
            None => out.push(Thing { node: o, rect: v.rect, share: v.share, parts: part.into_iter().collect() }),
        }
    }
    out.sort_by(|a, b| b.share.total_cmp(&a.share));
    Ok(out)
}

/// Names that only differ in their number, counted.
fn stem(name: &str) -> String {
    name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '_').into()
}

fn look(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let max = a.count("max", 25);
    s.picture((s.game.world.screen_size().x.round() as u32).min(1280), &View { hide_ui: true, ..View::default() })?;
    let things = seen(s)?;
    let ui = crate::ui::lines(s, false);
    let w = &s.game.world;
    let size = screen::size(w);
    let mut out = format!("tick {}, screen {}x{}", w.tick, size.x, size.y);
    if let Some(c) = active_camera2(w) {
        let n = w.node(c);
        let mid = screen::view2(w, c).inverse().transform_point2(size / 2.0);
        out += &format!("; {} looks at {} with zoom {}", show::name(w, c), show::nums(&mid.to_array()), show::num(n.vec2(nodes::Camera2D::zoom).x as f64));
    }
    if let Some(c) = active_camera3(w) {
        let x = w.xform3(c);
        let dir = -x.z_axis.truncate().normalize_or_zero();
        out += &format!("; {} at {} looks along {}", show::name(w, c), show::nums(&x.w_axis.truncate().to_array()), show::nums(&dir.to_array()));
    }

    let mut lines = vec![];
    let mut groups: BTreeMap<String, usize> = BTreeMap::new();
    for t in &things {
        *groups.entry(stem(&show::name(w, t.node))).or_default() += 1;
    }
    let mut told: BTreeMap<String, usize> = BTreeMap::new();
    for t in &things {
        let g = stem(&show::name(w, t.node));
        let n = told.entry(g.clone()).or_default();
        *n += 1;
        if groups[&g] > 6 && *n > 3 {
            if *n == 4 {
                lines.push(format!("... {} more {g}*", groups[&g] - 3));
            }
            continue;
        }
        let share = t.share * 100.0;
        lines.push(format!("{}, {}% of the picture", t.text(w, None), if share < 0.1 { "<0.1".into() } else { show::num((share * 10.0).round() as f64 / 10.0) }));
    }
    out += &crate::run::section("visible", &if lines.is_empty() { "nothing but the background".into() } else { show::lines(lines, max, "`max` shows more") });

    // Things whose place is on the screen but of which no pixel was drawn, and those outside.
    let (mut covered, mut outside) = (vec![], vec![]);
    let shown: Vec<NodeId> = things.iter().map(|t| t.node).collect();
    for id in w.subtree(w.root) {
        if owner(w, id) != id || shown.contains(&id) || !(w.node(id).script_attached || !w.node(id).origins.is_empty()) {
            continue;
        }
        let draws = w.subtree(id).into_iter().any(|n| {
            if owner(w, n) != id {
                return false;
            }
            let n = w.node(n);
            [nodes::Sprite2D::ID, nodes::DrawShape2D::ID, nodes::Polygon2D::ID, nodes::MeshInstance3D::ID, nodes::Model3D::ID, nodes::AnimatedSprite2D::ID, nodes::Label2D::ID].iter().any(|t| n.is(*t))
        });
        if !draws || w.node(id).parent != w.root && shown.contains(&owner(w, w.node(id).parent)) {
            continue;
        }
        if !w.visible_in_tree(id) {
            covered.push((id, "`visible` is off".to_string(), None));
            continue;
        }
        let at = screen::bounds(w, id).map(|b| Vec2::new(b.x + b.z / 2.0, b.y + b.w / 2.0)).or_else(|| screen::position(w, id));
        match at {
            Some(p) if p.x >= 0.0 && p.y >= 0.0 && p.x < size.x && p.y < size.y => covered.push((id, String::new(), Some(p))),
            Some(p) => {
                let d = p - p.clamp(Vec2::ZERO, size);
                let mut way = vec![];
                if d.x != 0.0 {
                    way.push(format!("{} px {}", px(d.x.abs()), if d.x < 0.0 { "left" } else { "right" }));
                }
                if d.y != 0.0 {
                    way.push(format!("{} px {}", px(d.y.abs()), if d.y < 0.0 { "above" } else { "below" }));
                }
                outside.push((d.length(), format!("{}: {}", show::name(w, id), way.join(", "))));
            }
            None if w.node(id).is(nodes::Node3D::ID) => outside.push((1e5, format!("{}: behind the camera{}", show::name(w, id), distance3(w, id, None).map_or(String::new(), |d| format!(", {} m", show::num(d as f64)))))),
            None => {}
        }
    }
    let mut lines = vec![];
    for (id, why, p) in covered.into_iter().take(max) {
        let why = match p {
            Some(p) => match s.with_shots(|r| r.pick(p.x, p.y))? {
                Some(n) => format!("hidden by {}", show::name(&s.game.world, n)),
                None => "not drawn (transparent, empty, tiny or cut off)".into(),
            },
            None => why,
        };
        lines.push(format!("{}: {why}", show::name(&s.game.world, id)));
    }
    if !lines.is_empty() {
        out += &crate::run::section("not visible", &lines.join("\n"));
    }
    if !outside.is_empty() {
        outside.sort_by(|a, b| a.0.total_cmp(&b.0));
        out += &crate::run::section("off screen, nearest first", &show::lines(outside.into_iter().map(|o| o.1).collect(), 10, "`query` op=find lists nodes"));
    }
    if !ui.is_empty() {
        out += &crate::run::section("ui", &show::lines(ui.into_iter().map(|u| u.0).collect(), 40, "`ui` op=tree has all"));
    }
    Ok(out.into())
}

/// The hands that lie on somebody or something, measured on the skin as it is drawn.
fn hands(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let v = View { hide_ui: true, ..view(s, a)? };
    let width = (s.game.world.screen_size().x.round() as u32).min(1280);
    s.with_shots(|r| Ok(r.hands()))?;
    s.picture(width, &v)?;
    let mut found = s.with_shots(|r| Ok(r.hands()))?;
    if let Some(u) = a.num("unit") {
        found.retain(|c| c.unit == u as i64);
    }
    if found.iter().all(|c| c.on.is_empty()) {
        let n = s.game.world.touches(1.0).len();
        return Err(format!("no hand lies on anything in this picture. {n} wait for it by crowd.touch or crowd.reach: they are out of the picture, less than 60 pixels high or too far from their place. `eye` and `target` look at them from close by. A held thing needs `hands`, see docs/HANDS.md"));
    }
    let mm = |m: f32| format!("{:.0}", m * 1000.0);
    // The hand is where its nearest part is; what went in too deep comes first.
    let gap = |c: &mote_render::Contact| c.parts.iter().map(|p| p.1).reduce(f32::min).unwrap_or(0.0);
    let depth = |c: &mote_render::Contact| c.parts.iter().map(|p| p.2).fold(0.0, f32::max);
    let fault = |c: &mote_render::Contact| depth(c).max(gap(c)).max(c.short).max(c.arm_inside).max(c.joints.beyond().iter().map(|(_, a, most)| (a - most).abs() * 0.002).fold(0.0, f32::max));
    found.sort_by(|a, b| fault(b).total_cmp(&fault(a)));
    let lines = found.iter().map(|c| {
        let mut t = format!("unit {} {} ", c.unit, c.hand);
        t += &if c.on.is_empty() { "as its move has it".into() } else { format!("on {}: ", c.on) };
        t += &if c.on.is_empty() { String::new() } else if gap(c) > 0.004 { format!("{} mm off", mm(gap(c))) } else { "touches".into() };
        if !c.on.is_empty() {
            t += &format!(", deepest {} mm", mm(depth(c)));
        }
        if c.weight < 0.99 && !c.on.is_empty() {
            t += &format!(", {} % of the way", (c.weight * 100.0).round());
        }
        if c.short > 0.005 {
            t += &format!(", arm {} mm too short", mm(c.short));
        }
        if c.arm_inside > 0.04 {
            t += &format!(", arm up to {} mm inside a body, roughly", mm(c.arm_inside));
        }
        let beyond: Vec<String> = c.joints.beyond().iter().map(|(n, a, most)| format!("{n} {a:.0}, a real one goes to {most:.0}")).collect();
        if !beyond.is_empty() {
            t += &format!("\n    JOINT BEYOND ITS END, in degrees: {}", beyond.join("; "));
        }
        let j = &c.joints;
        t += &format!("\n    degrees: elbow {:.0}, upper arm {:.0}, forearm {:.0}, wrist {:.0} and {:.0} to the side", j.elbow.to_degrees(), j.shoulder.to_degrees(), j.forearm.to_degrees(), j.wrist.to_degrees(), j.aside.to_degrees());
        let parts: Vec<String> = c.parts.iter().map(|(n, g, d)| format!("{n} {}", if *d > 0.001 { format!("-{}", mm(*d)) } else { mm(*g) })).collect();
        if parts.is_empty() { t } else { t + "\n    mm from the surface: " + &parts.join(", ") }
    });
    Ok(show::lines(lines.collect(), a.count("max", 20), "`unit` picks one").into())
}

fn pick(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let (x, y) = (a.num("x").unwrap() as f32, a.num("y").unwrap() as f32);
    s.picture(s.game.world.screen_size().x.round() as u32, &View { hide_ui: true, ..View::default() })?;
    let hit = s.with_shots(|r| r.pick(x, y))?;
    let e = s.game.ui(|w, u| u.element_at(w, x, y));
    let w = &s.game.world;
    let mut out = vec![];
    if let Some(t) = e.as_object() {
        out.push(format!("ui: {}", serde_json::to_string(t).unwrap()));
    }
    match hit.filter(|n| !w.node(*n).is(nodes::UILayer::ID)) {
        Some(n) => {
            let o = owner(w, n);
            let mut t = format!("node: {} ({})", show::name(w, n), w.node(n).node_type().name());
            if o != n {
                t += &format!(", part of {}", show::name(w, o));
            }
            out.push(t);
        }
        None => out.push("node: none; the background".into()),
    }
    if let Some(c) = active_camera2(w).or_else(|| w.of_type(nodes::Node2D::ID).first().copied()) {
        out.push(format!("2D world position: {}", show::nums(&screen::view2(w, c).inverse().transform_point2(Vec2::new(x, y)).to_array())));
    }
    Ok(out.join("\n").into())
}

pub static COMMANDS: &[Command] = &[
    Command {
        name: "screenshot",
        tool: "screenshot",
        params: &[
            p("node", "string", "Show only this node and a margin, enlarged."),
            p("annotate", "bool", "Draw numbered boxes and list what they are."),
            p("ui", "bool", "false leaves the interface out."),
            p("debug", "strings", "Overlays: collision, names, rays, cameras, navigation, wireframe, all."),
            p("at", "strings", "Several recorded moments in one picture, as ticks, `-30` or marks: shows motion."),
            p("compare", "string", "Mark the pixels that differ from this tick or mark."),
            p("eye", "json", "Free 3D camera: position [x, y, z] or a node."),
            p("target", "json", "What the free 3D camera looks at: position or node. Alone, it finds a good place by itself."),
            p("fov", "number", "Field of view of the free camera in degrees."),
            p("center", "json", "Free 2D camera: world position [x, y] or a node."),
            p("zoom", "number", "Zoom of the free 2D camera; 0.25 shows four times as much."),
            p("width", "int", "Width of the picture in pixels; default 960 or the size of the window."),
            p("file", "string", "Also write it to this .png in the project."),
        ],
        doc: "Draw the present moment. Positions in a full picture times (window width / picture width) are the ones that `click` takes.",
        example: r#"{"node": "Player", "debug": ["collision"]}"#,
        run: screenshot,
    },
    Command {
        name: "look",
        tool: "look",
        params: &[p("max", "int", "Most things to list; default 25.")],
        doc: "What is on the screen, with position, size and share of the picture; what is hidden and by what; what is just outside; the texts of the UI.",
        example: "{}",
        run: look,
    },
    Command {
        name: "hands",
        tool: "look",
        params: &[
            p("unit", "int", "Only this unit."),
            p("eye", "json", "Free 3D camera, as for `screenshot`: hands of those who are small in the picture are not laid anywhere."),
            p("target", "json", "What the free 3D camera looks at."),
            p("fov", "number", "Field of view of the free camera in degrees."),
            p("max", "int", "Most hands to list; default 20."),
        ],
        doc: "Every hand that lies on somebody or something (`crowd.touch`, `crowd.reach`, `hands` of a held thing), the worst first: how far palm and fingers are from the surface and how deep they went in, in millimetres. Tells what a picture hides.",
        example: "{}",
        run: hands,
    },
    Command {
        name: "pick",
        tool: "look",
        params: &[p("x", "number!", "Pixels from the left, in window size."), p("y", "number!", "Pixels from the top.")],
        doc: "What is at a point of the screen: UI element, node, world position.",
        example: r#"{"x": 640, "y": 360}"#,
        run: pick,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(w: u32, h: u32, c: u8) -> Image {
        Image { width: w, height: h, rgba: vec![c; (w * h * 4) as usize] }
    }

    #[test]
    fn differences_are_found_and_measured() {
        let a = plain(10, 10, 100);
        let mut b = a.clone();
        assert_eq!(compare(&a, &b, 0).share, 0.0);
        for (x, y) in [(2, 3), (5, 7)] {
            b.rgba[(y * 10 + x) * 4] = 180;
        }
        let d = compare(&a, &b, 8);
        assert_eq!((d.share, d.rect, d.largest), (0.02, [2, 3, 4, 5], 80));
        assert_eq!(compare(&a, &b, 80).share, 0.0);
        assert_eq!(compare(&a, &plain(9, 10, 100), 8).share, 1.0);
    }

    #[test]
    fn cutting_and_shrinking_keep_the_right_pixels() {
        let mut a = plain(8, 4, 0);
        for y in 0..4 {
            for x in 4..8 {
                a.rgba[(y * 8 + x) * 4] = 200;
            }
        }
        assert_eq!(cut(&a, Vec2::new(4.0, 1.0), Vec2::new(2.0, 2.0)).rgba.iter().step_by(4).copied().collect::<Vec<_>>(), [200; 4]);
        let f = fit(&a, 4);
        assert_eq!((f.width, f.height), (4, 2));
        assert_eq!(f.rgba.iter().step_by(4).copied().collect::<Vec<_>>(), [0, 0, 200, 200, 0, 0, 200, 200]);
    }
}
