//! A house: painted walls with real openings, windows, doors, a tiled roof, and what time has done to it.
//!
//! The front looks along +z, the ground is at y = 0 and the middle of the house at x = z = 0.

use crate::glb::{Look, MeshId, Scene};
use crate::maths::*;
use crate::mesh::*;
use crate::paint::{self, is_color, lin, rgb};
use crate::roof::{Slope, caps};
use crate::rubble;
use crate::surface::Surfaces;
use crate::{Bad, within};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct House {
    #[allow(dead_code)]
    kind: String,
    /// Changes what is not given; see [`Style::preset`].
    pub style: Option<Style>,
    seed: u32,
    width: f32,
    depth: f32,
    storeys: u32,
    storey_height: f32,
    roof: Roof,
    walls: Walls,
    /// Color of the wall, of plaster or of stone.
    plaster: String,
    stone: String,
    /// Doors, shop front and window frames.
    paint: String,
    frames: String,
    /// No shutters when absent.
    shutters: Option<String>,
    door: Option<Face>,
    /// Shop windows with awnings on the ground floor in front.
    shop: bool,
    awning: String,
    /// Sides that touch another house: no windows, no mouldings.
    blank: Vec<Face>,
    /// Windows in each storey of the front and back, and of the sides. Counted by the length of the wall when absent.
    windows: Option<[u32; 2]>,
    tower: Option<Tower>,
    chimneys: u32,
    /// A wooden one along the front of the upper storeys.
    balcony: bool,
    damage: f32,
    collapse: f32,
    collapse_at: Option<Corner>,
    moss: f32,
    ivy: f32,
    lit: f32,
    boarded: f32,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Roof {
    shape: Shape,
    pitch: f32,
    tiles: Tiles,
    sag: f32,
    /// How far it stands out over the walls.
    overhang: f32,
    /// Turns the ridge; it runs along the longer side when absent.
    ridge: Option<Ridge>,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Tower {
    corner: Corner,
    radius: f32,
    top: Top,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Shape {
    Gable,
    Hip,
    Flat,
    /// Burnt out: ragged walls and nothing above them.
    None,
}
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Walls { Plaster, Stone }

/// Houses of three landscapes of old Austria-Hungary.
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Style { Bohemian, Alpine, Coast }

impl Style {
    /// The settings that a style gives. Those of the description win.
    pub fn preset(self) -> &'static str {
        match self {
            // Steep clay roofs over colorful plaster, in a row along a square.
            Style::Bohemian => r##"{"storeys": 3, "plaster": "#b9995c", "stone": "#c2b79c", "paint": "#5b3a2a", "frames": "#d6cfbb", "chimneys": 2, "roof": {"shape": "gable", "pitch": 50, "tiles": "clay", "sag": 0.15}}"##,
            // White below, a low wide roof, a balcony of dark wood.
            Style::Alpine => r##"{"storeys": 2, "plaster": "#d5cfbf", "stone": "#a79f8e", "paint": "#5a3d26", "frames": "#6b4a30", "shutters": "#4d6146", "balcony": true, "roof": {"shape": "gable", "pitch": 24, "tiles": "slate", "overhang": 1.1, "sag": 0.05, "ridge": "across"}}"##,
            // Pale stone, green shutters, a flat clay roof that hardly stands out.
            Style::Coast => r##"{"storeys": 2, "walls": "stone", "plaster": "#c3b596", "stone": "#d3c8ae", "paint": "#48695c", "frames": "#d8d0bc", "shutters": "#48695c", "roof": {"shape": "hip", "pitch": 20, "tiles": "clay", "overhang": 0.22, "sag": 0.03}}"##,
        }
    }
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Tiles { Clay, Slate }
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Ridge { Along, Across }
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Top { Dome, Cone }
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Face { Front, Right, Back, Left }
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "kebab-case")]
enum Corner { FrontLeft, FrontRight, BackRight, BackLeft }

const FACES: [Face; 4] = [Face::Front, Face::Right, Face::Back, Face::Left];
const CORNERS: [Corner; 4] = [Corner::FrontLeft, Corner::FrontRight, Corner::BackRight, Corner::BackLeft];

impl Default for Roof {
    fn default() -> Roof { Roof { shape: Shape::Gable, pitch: 45.0, tiles: Tiles::Clay, sag: 0.1, overhang: 0.4, ridge: None } }
}
impl Default for Tower {
    fn default() -> Tower { Tower { corner: Corner::FrontRight, radius: 1.7, top: Top::Dome } }
}
impl Default for House {
    fn default() -> House {
        House {
            kind: String::new(), style: None, seed: 1, width: 10.0, depth: 8.0, storeys: 2, storey_height: 3.2, roof: Roof::default(),
            walls: Walls::Plaster, plaster: "#c4a066".into(), stone: "#b3a88f".into(), paint: "#4a5a50".into(), frames: "#cfc6b2".into(), shutters: None,
            door: Some(Face::Front), shop: false, awning: "#8c4a3c".into(), blank: vec![], windows: None, tower: None, chimneys: 1, balcony: false,
            damage: 0.3, collapse: 0.0, collapse_at: None, moss: 0.4, ivy: 0.0, lit: 0.0, boarded: 0.2,
        }
    }
}

const THICK: f32 = 0.35;
/// Floor of the ground storey over the ground.
const RAISED: f32 = 0.15;
const CLAY: [&str; 5] = ["#9a5638", "#8a4a33", "#a7623f", "#7b4030", "#b06a45"];
const SLATE: [&str; 5] = ["#43484e", "#4e5054", "#3b4047", "#565452", "#474a4f"];

/// A wall seen from outside: u runs to the right, depth goes in.
#[derive(Clone, Copy)]
enum Line {
    Flat { o: Vec3, d: Vec3, n: Vec3, len: f32 },
    Round { c: Vec3, r: f32, from: f32, len: f32 },
}

impl Line {
    fn len(&self) -> f32 { match *self { Line::Flat { len, .. } | Line::Round { len, .. } => len } }
    fn out(&self, u: f32) -> Vec3 {
        match *self {
            Line::Flat { n, .. } => n,
            // Seen from outside, to the right is counter-clockwise from above.
            Line::Round { r, from, .. } => { let a = from + u / r; vec3(cos(a), 0.0, -sin(a)) }
        }
    }
    fn at(&self, u: f32, y: f32, depth: f32) -> Vec3 {
        match *self {
            Line::Flat { o, d, n, .. } => o + d * u - n * depth + Vec3::Y * y,
            Line::Round { c, r, .. } => c + self.out(u) * (r - depth) + Vec3::Y * y,
        }
    }
    /// x to the right, y up, z out of the wall.
    fn frame(&self, u: f32, y: f32, depth: f32) -> Mat4 {
        let n = self.out(u);
        frame(self.at(u, y, depth), Vec3::Y.cross(n), Vec3::Y, n)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Open { Window, Door, Shop }
#[derive(Clone, Copy)]
struct Hole { kind: Open, u: f32, y: f32, w: f32, h: f32 }

struct Yard<'a> {
    k: &'a House,
    s: Scene,
    f: Surfaces,
    root: usize,
    rng: Rng,
    /// Where it has come down: the middle of the damage and its reach.
    fall: Option<(Vec3, f32)>,
    ragged: Noise,
    eave: f32,
}

pub fn build(k: &House) -> Result<Scene, Bad> {
    within("width", k.width, 3.0, 40.0)?;
    within("depth", k.depth, 3.0, 40.0)?;
    within("storeys", k.storeys as f32, 1.0, 8.0)?;
    within("storey_height", k.storey_height, 2.6, 6.0)?;
    within("pitch", k.roof.pitch, 15.0, 65.0)?;
    within("sag", k.roof.sag, 0.0, 0.5)?;
    within("overhang", k.roof.overhang, 0.0, 1.8)?;
    within("chimneys", k.chimneys as f32, 0.0, 6.0)?;
    for (name, v) in [("damage", k.damage), ("collapse", k.collapse), ("moss", k.moss), ("ivy", k.ivy), ("lit", k.lit), ("boarded", k.boarded)] {
        within(name, v, 0.0, 1.0)?;
    }
    for (name, c) in [("plaster", &k.plaster), ("stone", &k.stone), ("paint", &k.paint), ("frames", &k.frames), ("awning", &k.awning)] {
        is_color(name, c)?;
    }
    if let Some(c) = &k.shutters {
        is_color("shutters", c)?;
    }
    if let Some(t) = &k.tower {
        within("radius", t.radius, 1.2, (k.width.min(k.depth) * 0.45).max(1.2))?;
    }
    if let Some(n) = k.windows {
        for (n, len) in n.iter().zip([k.width, k.depth]) {
            if *n as f32 * 1.5 > len - 0.6 {
                return Err(("windows", format!("{n} windows do not fit into a wall of {len} m; at most {}", ((len - 0.6) / 1.5) as u32)));
            }
        }
    }
    let mut s = Scene::default();
    let root = s.node("house", None, Mat4::IDENTITY, None);
    let mut rng = Rng::new(k.seed, 1);
    let eave = RAISED + k.storeys as f32 * k.storey_height + 0.55;
    let fall = (k.collapse > 0.0).then(|| {
        let tower = k.tower.as_ref().map(|t| t.corner);
        let free: Vec<Corner> = CORNERS.into_iter().filter(|c| Some(*c) != tower).collect();
        let c = corner(k, k.collapse_at.unwrap_or(free[rng.below(free.len())]));
        (c, (k.width * k.width + k.depth * k.depth).sqrt() * (0.2 + 0.8 * k.collapse))
    });
    let mut y = Yard { k, s, f: Surfaces::default(), root, rng, fall, ragged: Noise::new(0.9, k.seed + 70, 3), eave };
    y.walls();
    match k.roof.shape {
        Shape::Flat => y.flat_roof(),
        Shape::None => {}
        _ => y.pitched_roof(),
    }
    if k.balcony {
        y.balcony();
    }
    if let Some(t) = &k.tower {
        y.tower(t);
    }
    if y.hollow() {
        y.floors();
    }
    if let Some((c, reach)) = y.fall {
        let heap = y.group("rubble");
        let r = rubble::small(k.seed + 5, 1.5 + reach * 0.35, 0.5 + 1.6 * k.collapse, &k.plaster);
        rubble::heap(&mut y.s, &mut y.f, heap, c * 0.92, &r, &|_| true);
    }
    if k.roof.shape == Shape::None {
        // What was the roof lies on the floor.
        let heap = y.group("rubble");
        let r = rubble::small(k.seed + 6, k.width.min(k.depth) * 0.3, 0.7, &k.plaster);
        rubble::heap(&mut y.s, &mut y.f, heap, Vec3::Y * RAISED, &r, &|_| true);
    }
    Ok(y.s)
}

fn corner(k: &House, c: Corner) -> Vec3 {
    let (w, d) = (k.width / 2.0, k.depth / 2.0);
    match c {
        Corner::FrontLeft => vec3(-w, 0.0, d),
        Corner::FrontRight => vec3(w, 0.0, d),
        Corner::BackRight => vec3(w, 0.0, -d),
        Corner::BackLeft => vec3(-w, 0.0, -d),
    }
}

/// How high it still stands at a place.
fn stands(fall: Option<(Vec3, f32)>, ragged: &Noise, eave: f32, p: Vec3) -> f32 {
    let Some((c, reach)) = fall else { return f32::MAX };
    let d = vec3(p.x - c.x, 0.0, p.z - c.z).length() + (ragged.at(p.x + p.z * 0.7 + 90.0, p.z - p.x * 0.7 + 90.0) - 0.5) * 1.6;
    if d >= reach { f32::MAX } else { 0.5 + eave * 1.3 * powf((d / reach).max(0.0), 1.6) }
}

impl Yard<'_> {
    fn group(&mut self, name: &str) -> usize { self.s.node(name, Some(self.root), Mat4::IDENTITY, None) }
    fn put(&mut self, parent: usize, name: &str, look: &'static str, at: Mat4, mesh: Mesh) {
        let l = self.f.get(&mut self.s, look);
        let m = self.s.mesh(name, vec![(mesh, l)]);
        self.s.node(name, Some(parent), at, Some(m));
    }
    fn share(&mut self, name: &str, look: &'static str, make: impl FnOnce() -> Mesh) -> MeshId {
        let l = self.f.get(&mut self.s, look);
        self.s.shared(name, l, make)
    }
    fn stands(&self, p: Vec3) -> f32 {
        let h = stands(self.fall, &self.ragged, self.eave, p);
        if self.k.roof.shape == Shape::None { h.min(self.eave - 2.2 * (self.ragged.at(p.x + p.z * 0.8 + 60.0, p.z - p.x * 0.8 + 60.0) - 0.35).max(0.0)) } else { h }
    }
    /// Whether one can look inside.
    fn hollow(&self) -> bool { self.fall.is_some() || self.k.roof.shape == Shape::None }

    fn line(&self, f: Face) -> Line {
        let (a, b) = match f {
            Face::Front => (Corner::FrontLeft, Corner::FrontRight),
            Face::Right => (Corner::FrontRight, Corner::BackRight),
            Face::Back => (Corner::BackRight, Corner::BackLeft),
            Face::Left => (Corner::BackLeft, Corner::FrontLeft),
        };
        let (a, b) = (corner(self.k, a), corner(self.k, b));
        let len = (b - a).length();
        let d = (b - a) / len;
        Line::Flat { o: a, d, n: vec3(-d.z, 0.0, d.x), len }
    }
    /// Whether the ridge runs from left to right.
    fn along(&self) -> bool { self.k.roof.ridge.map_or(self.k.width >= self.k.depth, |r| r == Ridge::Along) }
    fn rise(&self) -> f32 {
        let half = if self.along() { self.k.depth } else { self.k.width } / 2.0;
        half * libm::tanf(self.k.roof.pitch.to_radians())
    }
    fn by_tower(&self, p: Vec3, more: f32) -> bool {
        self.k.tower.as_ref().is_some_and(|t| { let c = corner(self.k, t.corner); vec3(p.x - c.x, 0.0, p.z - c.z).length() < t.radius + more })
    }

    fn walls(&mut self) {
        let k = self.k;
        for (i, face) in FACES.into_iter().enumerate() {
            let line = self.line(face);
            let len = line.len();
            let blank = k.blank.contains(&face);
            let g = self.group(["front", "right", "back", "left"][i]);
            let mut holes = vec![];
            if !blank {
                let n = k.windows.map_or(((len - 0.8) / 2.2) as u32, |w| w[i % 2]).max(if k.door == Some(face) { 1 } else { 0 });
                let gap = len / n.max(1) as f32;
                let mid = |c: u32| gap * (c as f32 + 0.5);
                let door = (k.door == Some(face)).then_some(n / 2);
                let shop = k.shop && face == Face::Front;
                if let Some(c) = door {
                    holes.push(Hole { kind: Open::Door, u: mid(c) - 0.6, y: RAISED, w: 1.2, h: 2.35 });
                }
                if shop {
                    // One window in what is left of the door and one in what is right of it.
                    let cut = door.map_or(vec![(0.0, len)], |c| vec![(0.0, mid(c) - 0.6), (mid(c) + 0.6, len)]);
                    for (a, b) in cut {
                        let w = (b - a - 1.0).min(3.0);
                        if w >= 1.4 {
                            holes.push(Hole { kind: Open::Shop, u: (a + b - w) / 2.0, y: 0.7, w, h: 2.0 });
                        }
                    }
                }
                for storey in 0..k.storeys {
                    let y = RAISED + storey as f32 * k.storey_height + 0.95;
                    for c in 0..n {
                        if storey == 0 && (shop || Some(c) == door) {
                            continue;
                        }
                        holes.push(Hole { kind: Open::Window, u: mid(c) - 0.5, y, w: 1.0, h: 1.6 });
                    }
                }
                // Nothing under the tower.
                holes.retain(|h| !self.by_tower(line.at(h.u + h.w / 2.0, 0.0, 0.0), h.w / 2.0 + 0.3));
            }
            let gable = k.roof.shape == Shape::Gable && (i % 2 == 1) == self.along();
            let rise = self.rise();
            let eave = self.eave;
            let height = move |u: f32| if gable { eave + rise * (1.0 - (u - len / 2.0).abs() / (len / 2.0)) } else { eave };
            if gable && !blank && rise > 3.2 {
                holes.push(Hole { kind: Open::Window, u: len / 2.0 - 0.4, y: eave + 0.45, w: 0.8, h: 1.1 });
            }
            self.wall(g, line, &holes, &height, if gable { eave + rise } else { eave }, k.seed * 7 + i as u32);
            for h in &holes {
                self.fill(g, line, h);
            }
            if !blank {
                self.trim(g, line, gable);
            }
            if k.ivy > 0.0 && !blank {
                self.ivy(g, line, &holes, &height, i as u32);
            }
        }
    }

    /// Cells between all edges, so that holes and broken tops need no special care.
    fn wall(&mut self, g: usize, line: Line, holes: &[Hole], height: &dyn Fn(f32) -> f32, tall: f32, seed: u32) {
        let len = line.len();
        let cut = |u: f32| self.stands(line.at(u, 0.0, 0.0));
        let broken = (0..=20).any(|i| cut(len * i as f32 / 20.0) < tall);
        let mut us = vec![0.0, len];
        let mut vs = vec![0.0, tall];
        for h in holes {
            us.extend([h.u, h.u + h.w]);
            vs.extend([h.y, h.y + h.h]);
        }
        let grid = |to: f32, by: f32| (1..(to / by) as usize).map(move |i| i as f32 * by);
        if let Line::Round { .. } = line {
            us.extend(grid(len, 0.35));
        }
        if height(0.0) < tall {
            us.push(len / 2.0);
            vs.push(self.eave);
            vs.extend(grid(tall, 0.6).filter(|v| *v > self.eave));
        }
        if broken {
            us.extend(grid(len, 0.27));
            vs.extend(grid(tall, 0.18));
        }
        for list in [&mut us, &mut vs] {
            list.retain(|x| *x >= 0.0);
            list.sort_by(f32::total_cmp);
            list.dedup_by(|a, b| *a - *b < 1e-3);
        }
        let (nu, nv) = (us.len() - 1, vs.len() - 1);
        let solid = |i: i32, j: i32| -> bool {
            if i < 0 || j < 0 || i >= nu as i32 || j >= nv as i32 {
                return false;
            }
            let (u, v) = ((us[i as usize] + us[i as usize + 1]) / 2.0, (vs[j as usize] + vs[j as usize + 1]) / 2.0);
            !holes.iter().any(|h| u > h.u && u < h.u + h.w && v > h.y && v < h.y + h.h) && v < cut(u)
        };
        let mut out: Vec<(Vec3, Vec2)> = vec![];
        let mut raw = Mesh::default();
        let mut inside = Mesh::default();
        for i in 0..nu {
            for j in 0..nv {
                if !solid(i as i32, j as i32) {
                    continue;
                }
                let (a, b) = (us[i], us[i + 1]);
                let y = |u: f32, v: f32| v.min(height(u));
                let quad = [(a, y(a, vs[j])), (b, y(b, vs[j])), (b, y(b, vs[j + 1])), (a, y(a, vs[j + 1]))];
                out.extend(quad.iter().map(|&(u, v)| (line.at(u, v, 0.0), vec2(u / len, 1.0 - v / tall))));
                if self.hollow() {
                    inside.add(Mesh::new(&[quad[1], quad[0], quad[3], quad[2]].map(|(u, v)| line.at(u, v, THICK)), &[vec![0, 1, 2, 3]], 5.0));
                }
                // The thickness of the wall, round holes and along broken edges. The roof covers the slope of a gable.
                let (ii, jj) = (i as i32, j as i32);
                let mut rim = |q: [(f32, f32, f32); 4]| raw.add(Mesh::new(&q.map(|(u, v, d)| line.at(u, v, d)), &[vec![0, 1, 2, 3]], 5.0));
                let (v0, v1) = (vs[j], vs[j + 1]);
                if v1 <= height(a).min(height(b)) + 0.01 {
                    if !solid(ii - 1, jj) { rim([(a, v0, THICK), (a, v0, 0.0), (a, v1, 0.0), (a, v1, THICK)]) }
                    if !solid(ii + 1, jj) { rim([(b, v0, 0.0), (b, v0, THICK), (b, v1, THICK), (b, v1, 0.0)]) }
                    if !solid(ii, jj + 1) { rim([(a, v1, 0.0), (b, v1, 0.0), (b, v1, THICK), (a, v1, THICK)]) }
                    if j > 0 && !solid(ii, jj - 1) { rim([(a, v0, THICK), (b, v0, THICK), (b, v0, 0.0), (a, v0, 0.0)]) }
                }
            }
        }
        let k = self.k;
        let list: Vec<[f32; 4]> = holes.iter().map(|h| [h.u, h.y, h.w, h.h]).collect();
        let look = paint::Wall { w: len, h: tall, seed, stone: k.walls == Walls::Stone, plaster: rgb(&k.plaster), loose: k.damage * 0.55, dirt: 0.2 + 0.8 * k.damage, cracks: k.damage, plinth: 0.55, holes: &list, top: &cut, broken };
        // At most 2048 pixels wide.
        let painted = paint::wall(&look, (2048.0 / len.max(tall)).min(80.0));
        let skin = self.s.look(Look { name: "wall", paint: Some(painted), ..Look::default() });
        let mut mesh = Mesh::new(&out.iter().map(|o| o.0).collect::<Vec<_>>(), &(0..out.len() / 4).map(|q| (q * 4..q * 4 + 4).collect()).collect::<Vec<_>>(), 45.0);
        // Places are joined by the crease, pictures by position: find the uv of each corner again.
        for v in &mut mesh.v {
            let (u, y) = match line {
                Line::Flat { o, d, .. } => ((v.p - o).dot(d), v.p.y),
                Line::Round { c, r, from, .. } => {
                    let a = (libm::atan2f(-(v.p.z - c.z), v.p.x - c.x) - from).rem_euclid(TAU);
                    // The seam belongs to both ends; nothing is seen of it inside the house.
                    (if a > TAU - 0.01 { 0.0 } else { a * r }, v.p.y)
                }
            };
            v.uv = vec2(u / len, 1.0 - y / tall);
        }
        let brick = self.f.get(&mut self.s, "brick");
        let plaster = self.f.get(&mut self.s, "plaster");
        let m = self.s.mesh("wall", vec![(mesh, skin), (raw, brick), (inside, plaster)]);
        self.s.node("wall", Some(g), Mat4::IDENTITY, Some(m));
    }

    fn fill(&mut self, g: usize, line: Line, h: &Hole) {
        let c = line.at(h.u + h.w / 2.0, 0.0, 0.0);
        // A window falls with its wall.
        if [h.u - 0.2, h.u + h.w / 2.0, h.u + h.w + 0.2].iter().any(|u| self.stands(line.at(u.clamp(0.0, line.len()), 0.0, 0.0)) < h.y + h.h + 0.15) {
            return;
        }
        let at = line.frame(h.u + h.w / 2.0, h.y + h.h / 2.0, 0.0);
        let near = self.k.roof.shape == Shape::None || self.fall.is_some_and(|(f, r)| vec3(c.x - f.x, 0.0, c.z - f.z).length() < r * 1.7);
        match h.kind {
            Open::Window => self.window(g, at, h.w, h.h, near, matches!(line, Line::Flat { .. })),
            Open::Door => self.door(g, at, h.w, h.h),
            Open::Shop => self.shopfront(g, at, h.w, h.h),
        }
    }

    fn surround(&mut self, g: usize, at: Mat4, w: f32, h: f32, sill: bool) {
        let c = lin(&self.k.stone);
        let m = self.share(&format!("surround-{w}x{h}"), "stone", || {
            let mut m = Mesh::default();
            for s in [-1.0, 1.0] {
                for i in 0..4 {
                    m.add(block(0.15, h / 4.0 - 0.006, 0.12, 0.004, i + 10).moved(shift(s * (w / 2.0 + 0.07), -h / 2.0 + h * (i as f32 + 0.5) / 4.0, 0.0)).color(c * (0.9 + 0.06 * i as f32)));
                }
            }
            m.add(block(w + 0.30, 0.16, 0.13, 0.004, 3).moved(shift(0.0, h / 2.0 + 0.08, 0.0)).color(c));
            if sill {
                m.add(block(w + 0.34, 0.08, 0.28, 0.004, 4).moved(shift(0.0, -h / 2.0 - 0.04, 0.03)).color(c * 0.95));
            }
            let edge = [vec3(-w / 2.0 - 0.22, 0.0, 0.0), vec3(w / 2.0 + 0.22, 0.0, 0.0)];
            m.add(moulding(&[(0.0, 0.0), (0.05, 0.0), (0.07, 0.05), (0.14, 0.07), (0.15, 0.12), (0.0, 0.15)], &edge, false).moved(shift(0.0, h / 2.0 + 0.16, 0.0)).color(c));
            m
        });
        self.s.node("surround", Some(g), at, Some(m));
    }

    fn window(&mut self, g: usize, at: Mat4, w: f32, h: f32, open: bool, shutters: bool) {
        let (kw, rows) = (format!("{w}x{h}"), if h > 1.3 { 3 } else { 2 });
        let k = self.k;
        let frames = lin(&k.frames);
        let bar = 0.07;
        let m = self.share(&format!("window-{kw}"), "wood", || {
            let mut m = Mesh::default();
            let mut b = |x: f32, y: f32, bw: f32, bh: f32, d: f32| m.add(block(bw, bh, d, 0.002, 1).moved(shift(x, y, 0.0)).grain());
            for s in [-1.0, 1.0] {
                b(s * (w - bar) / 2.0, 0.0, bar, h, 0.09);
                b(0.0, s * (h - bar) / 2.0, w, bar, 0.09);
            }
            b(0.0, 0.0, 0.06, h, 0.07);
            for r in 1..rows {
                b(0.0, -h / 2.0 + h * r as f32 / rows as f32, w, 0.035, 0.05);
            }
            m.color(frames)
        });
        let deep = at * shift(0.0, 0.0, -0.13);
        self.s.node("window", Some(g), deep, Some(m));
        let lit = self.rng.chance(k.lit);
        let boarded = !lit && self.rng.chance(k.boarded);
        let (pw, ph) = ((w - 2.0 * bar) / 2.0, (h - 2.0 * bar) / rows as f32);
        for i in 0..2 {
            for j in 0..rows {
                let roll = self.rng.unit();
                let lost = k.damage * if boarded { 1.4 } else { 0.9 };
                if roll < lost * 0.6 {
                    continue;
                }
                let shard = roll < lost;
                let name = if shard { format!("shard-{kw}") } else { format!("pane-{kw}") };
                let m = self.share(&name, "glass", || {
                    let (x, y) = (pw / 2.0, ph / 2.0);
                    let p = [vec3(-x, -y, 0.0), vec3(x, -y, 0.0), vec3(x, y, 0.0), vec3(-x, y, 0.0), vec3(x * 0.2, -y * 0.3, 0.0)];
                    let f = if shard { vec![vec![0, 1, 4], vec![0, 4, 3]] } else { vec![vec![0, 1, 2, 3]] };
                    Mesh::new(&p, &f, 5.0).color(lin("#2a3236"))
                });
                let p = shift(-pw / 2.0 + pw * i as f32, -h / 2.0 + bar + ph * (j as f32 + 0.5), -0.02);
                let tilt = Mat4::from_quat(spin(Vec3::X, self.rng.about(0.02)) * spin(Vec3::Y, self.rng.about(0.02)));
                // A lit window shows its light, so its glass is left out.
                if !lit {
                    self.s.node("pane", Some(g), deep * p * tilt, Some(m));
                }
            }
        }
        if !open || lit {
            // The dark of the room.
            let look = if lit { "lit" } else { "dark" };
            let m = self.share(&format!("{look}-{kw}"), look, || back(w * 0.75, h * 0.7));
            self.s.node(look, Some(g), at * shift(0.0, 0.0, if lit { -0.2 } else { -THICK - 0.05 }), Some(m));
        }
        self.surround(g, at, w, h, true);
        if let Some(c) = k.shutters.as_ref().filter(|_| shutters) {
            for side in [-1.0f32, 1.0] {
                if self.rng.chance(k.damage * 0.35) {
                    continue;
                }
                let m = self.share(&format!("shutter-{kw}"), "wood", || {
                    let sw = w / 2.0;
                    let mut m = Mesh::default();
                    for i in 0..4 {
                        m.add(block(sw / 4.0 - 0.006, h, 0.03, 0.002, i).moved(shift(sw * (i as f32 + 0.5) / 4.0, 0.0, 0.0)).grain());
                    }
                    for y in [-0.33, 0.33] {
                        m.add(block(sw - 0.04, 0.09, 0.025, 0.002, 9).moved(shift(sw / 2.0, y * h, 0.027)).grain());
                    }
                    m.color(lin(c))
                });
                let hang = if self.rng.chance(k.damage * 0.4) { self.rng.range(0.1, 0.24) } else { self.rng.about(0.02) };
                let swing = self.rng.range(0.0, 0.25);
                // The left one is the right one turned over.
                let turn = if side < 0.0 { Mat4::from_quat(spin(Vec3::Z, PI)) } else { Mat4::IDENTITY };
                let pivot = shift(side * (w / 2.0 + 0.16), h / 2.0, 0.08);
                let m4 = at * pivot * Mat4::from_quat(spin(Vec3::Z, -side * hang) * spin(Vec3::Y, -side * swing)) * shift(0.0, -h / 2.0, 0.0) * turn;
                self.s.node("shutter", Some(g), m4, Some(m));
            }
        }
        if boarded {
            self.boards(g, at, w, h, 3);
        }
    }

    fn boards(&mut self, g: usize, at: Mat4, w: f32, h: f32, least: usize) {
        let n = least + self.rng.below(3);
        for i in 0..n {
            let k = self.rng.below(3);
            let m = self.share(&format!("board-{w}-{k}"), "wood", || block(w * (1.15 + 0.1 * k as f32), 0.17, 0.03, 0.006, k as u32).grain().color(lin("#8a7458") * (0.75 + 0.2 * k as f32)));
            let y = -h / 2.0 + h * (i as f32 + 0.6) / (n as f32 + 0.2);
            let turn = Mat4::from_quat(spin(Vec3::Z, self.rng.about(0.12)));
            self.s.node("board", Some(g), at * shift(0.0, y, 0.10) * turn, Some(m));
        }
    }

    fn door(&mut self, g: usize, at: Mat4, w: f32, h: f32) {
        let c = lin(&self.k.paint);
        let m = self.share("door", "wood", || {
            let mut m = Mesh::default();
            for i in 0..6 {
                m.add(block(w / 6.0 - 0.004, h, 0.05, 0.001, i).moved(shift(-w / 2.0 + w * (i as f32 + 0.5) / 6.0, 0.0, 0.0)).grain().color(c));
            }
            for (y, ph) in [(-h * 0.27, h * 0.32), (h * 0.18, h * 0.42)] {
                for x in [-w * 0.23, w * 0.23] {
                    m.add(block(w * 0.36, ph, 0.03, 0.002, 7).moved(shift(x, y, 0.035)).grain().color(c * 0.85));
                }
            }
            m.add(block(0.04, 0.12, 0.06, 0.0, 1).moved(shift(w * 0.42, -0.1, 0.06)).color(lin("#3a342c")));
            m
        });
        self.s.node("door", Some(g), at * shift(0.0, 0.0, -0.14), Some(m));
        self.surround(g, at, w, h, false);
        let stone = lin(&self.k.stone);
        self.put(g, "step", "stone", at * shift(0.0, -h / 2.0 - RAISED / 2.0 - 0.01, 0.25), block(w + 0.6, RAISED, 0.7, 0.01, 5).color(stone * 0.9));
        if self.rng.chance(self.k.boarded * 0.5) {
            self.boards(g, at, w, h, 3);
        }
    }

    fn shopfront(&mut self, g: usize, at: Mat4, w: f32, h: f32) {
        let k = self.k;
        let c = lin(&k.paint);
        let mut m = Mesh::default();
        let mut b = |x: f32, y: f32, z: f32, bw: f32, bh: f32, d: f32| m.add(block(bw, bh, d, 0.002, 1).moved(shift(x, y, z)).grain().color(c));
        for s in [-1.0, 1.0] {
            b(s * (w / 2.0 - 0.06), 0.0, -0.06, 0.13, h, 0.16);
            b(0.0, s * (h / 2.0 - 0.06), -0.06, w, 0.12, 0.16);
            b(s * w / 6.0, 0.0, -0.06, 0.06, h, 0.10);
        }
        b(0.0, h * 0.24, -0.06, w, 0.06, 0.10);
        b(0.0, h / 2.0 + 0.08, 0.05, w + 0.3, 0.14, 0.26);
        b(0.0, -h / 2.0 - 0.03, 0.06, w + 0.2, 0.09, 0.3);
        self.put(g, "shopfront", "wood", at, m);
        for i in 0..3 {
            for (y, ph) in [(h * 0.36, h * 0.2), (-h * 0.11, h * 0.62)] {
                if self.rng.chance(k.damage) {
                    continue;
                }
                let pane = Mesh::new(&[vec3(-0.5, -0.5, 0.0), vec3(0.5, -0.5, 0.0), vec3(0.5, 0.5, 0.0), vec3(-0.5, 0.5, 0.0)], &[vec![0, 1, 2, 3]], 5.0).color(lin("#2a3236"));
                let m = self.share("shop-pane", "glass", || pane);
                let size = Mat4::from_scale(vec3(w / 3.0 - 0.07, ph, 1.0));
                self.s.node("pane", Some(g), at * shift(w * (i as f32 - 1.0) / 3.0, y, -0.08) * size, Some(m));
            }
        }
        let lit = self.rng.chance(k.lit);
        self.put(g, "room", if lit { "lit" } else { "dark" }, at * shift(0.0, 0.0, -THICK - 0.45), back(w * 0.6, h * 0.6));
        self.put(g, "counter", "wood", at * shift(0.0, -h / 2.0 + 0.1, -0.4), block(w - 0.1, 0.06, 0.6, 0.002, 3).grain().color(lin("#6d5842")));
        // The awning: stripes of cloth, torn where it was damaged.
        let (n, rows, deep, wide) = (24usize, 6usize, 1.15, w + 0.2);
        let mut p = vec![];
        for j in 0..=rows + 1 {
            for i in 0..=n {
                let t = j.min(rows) as f32 / rows as f32;
                let fold = (sin(i as f32 / n as f32 * PI * 3.0)).abs();
                let y = -0.55 * t - 0.10 * sin(PI * t) * (0.4 + 0.6 * fold) - if j > rows { 0.18 + 0.03 * (i % 2) as f32 } else { 0.0 };
                p.push(vec3(-wide / 2.0 + wide * i as f32 / n as f32, y, deep * t + 0.05));
            }
        }
        let tears: Vec<(f32, f32)> = (0..(k.damage * 4.0) as usize).map(|_| (self.rng.unit(), self.rng.range(0.5, 1.0))).collect();
        let (one, two) = (lin(&k.awning), lin("#b8a98a"));
        let mut cloth = Mesh::default();
        for (stripe, color) in [one, two].into_iter().enumerate() {
            let mut f = vec![];
            for j in 0..=rows {
                for i in (0..n).filter(|i| (i / 2) % 2 == stripe) {
                    let (x, t) = (i as f32 / n as f32, j as f32 / rows as f32);
                    if !tears.iter().any(|&(a, b)| (x - a).abs() < 0.09 * (t + 0.2) && t > b) {
                        let q = j * (n + 1) + i;
                        f.push(vec![q, q + n + 1, q + n + 2, q + 1]);
                    }
                }
            }
            cloth.add(Mesh::new(&p, &f, 70.0).color(color));
        }
        self.put(g, "awning", "cloth", at * shift(0.0, h / 2.0 + 0.28, 0.0), cloth);
        for s in [-1.0, 1.0] {
            let rod = pipe(&[vec3(s * wide * 0.48, -0.7, 0.05), vec3(s * wide * 0.48, -0.56, deep)], 0.014, 6).color(lin("#4a4640"));
            self.put(g, "rod", "metal", at * shift(0.0, h / 2.0 + 0.28, 0.0), rod);
        }
    }

    /// Runs of the wall that still stand to `y`.
    fn runs(&self, line: Line, y: f32) -> Vec<(f32, f32)> {
        let n = (line.len() / 0.3).ceil() as usize;
        let u = |i: usize| line.len() * i as f32 / n as f32;
        let mut out: Vec<(f32, f32)> = vec![];
        let mut start = None;
        for i in 0..=n {
            let ok = self.stands(line.at(u(i), 0.0, 0.0)) > y;
            match (ok, start) {
                (true, None) => start = Some(i),
                (false, Some(a)) => { out.push((u(a), u(i - 1))); start = None }
                _ => {}
            }
        }
        if let Some(a) = start {
            out.push((u(a), line.len()));
        }
        out.retain(|(a, b)| b - a > 0.4);
        out
    }

    /// Cornice, courses between storeys and stones at the corners.
    fn trim(&mut self, g: usize, line: Line, gable: bool) {
        let k = self.k;
        let c = lin(&k.stone);
        let course: &[(f32, f32)] = &[(0.0, 0.0), (0.05, 0.0), (0.08, 0.05), (0.08, 0.12), (0.03, 0.17), (0.0, 0.18)];
        let cornice: &[(f32, f32)] = &[(0.0, -0.42), (0.06, -0.42), (0.07, -0.34), (0.05, -0.30), (0.10, -0.22), (0.20, -0.14), (0.22, -0.08), (0.30, -0.06), (0.31, 0.0), (0.0, 0.02)];
        let mut bands: Vec<(&[(f32, f32)], f32)> = (1..k.storeys).map(|i| (course, RAISED + i as f32 * k.storey_height + 0.05)).collect();
        bands.push(if gable { (course, self.eave - 0.2) } else { (cornice, self.eave) });
        let mut m = Mesh::default();
        for (profile, y) in bands {
            for (a, b) in self.runs(line, y) {
                // A little over the corner, where the next side meets it.
                let o = profile.iter().map(|p| p.0).fold(0.0, f32::max);
                let (a, b) = (if a < 0.01 { -o } else { a }, if b > line.len() - 0.01 { b + o } else { b });
                m.add(moulding(profile, &[line.at(a, y, 0.0), line.at(b, y, 0.0)], false).color(c));
            }
        }
        self.put(g, "mouldings", "stone", Mat4::IDENTITY, m);
        for end in [0.0, line.len()] {
            let s = if end == 0.0 { 1.0 } else { -1.0 };
            if self.by_tower(line.at(end, 0.0, 0.0), 0.0) {
                continue;
            }
            let mut i = 0;
            let mut y = 0.6;
            while y < self.eave.min(self.stands(line.at(end, 0.0, 0.0))) - 0.75 {
                let long = i % 2;
                let m = self.share(&format!("corner-stone-{long}"), "stone", || block(if long == 0 { 0.34 } else { 0.55 }, 0.32, 0.10, 0.008, long).color(c * (0.92 + 0.08 * long as f32)));
                let w = if long == 0 { 0.34 } else { 0.55 };
                if !self.rng.chance(k.damage * 0.25) {
                    self.s.node("corner-stone", Some(g), line.frame(end + s * (w / 2.0 - 0.03), y + 0.165, 0.0), Some(m));
                }
                y += 0.335;
                i += 1;
            }
        }
    }

    fn ivy(&mut self, g: usize, line: Line, holes: &[Hole], height: &dyn Fn(f32) -> f32, side: u32) {
        let mut rng = Rng::new(self.k.seed, 500 + side);
        let len = line.len();
        let roots = (self.k.ivy * len * 0.5).ceil() as usize;
        let middle = rng.range(0.1, 0.9) * len;
        for _ in 0..roots {
            let u0 = (middle + rng.about(len * (0.1 + 0.35 * self.k.ivy))).clamp(0.2, len - 0.2);
            for _ in 0..3 {
                let (mut u, mut y) = (u0 + rng.about(0.4), 0.1);
                let top = height(u) * rng.range(0.3, 0.45 + 0.6 * self.k.ivy).min(1.0);
                let mut lean: f32 = rng.about(0.2);
                while y < top {
                    lean = (lean + rng.about(0.25)).clamp(-0.8, 0.8);
                    y += 0.17;
                    u += lean * 0.17;
                    let p = line.at(u, 0.0, 0.0);
                    let hole = holes.iter().any(|h| u > h.u + 0.05 && u < h.u + h.w - 0.05 && y > h.y && y < h.y + h.h);
                    if u < 0.05 || u > len - 0.05 || y > height(u) - 0.3 || y > self.stands(p) - 0.2 || hole && !rng.chance(0.12) {
                        continue;
                    }
                    let k = rng.below(4);
                    let m = self.share(&format!("ivy-{k}"), "ivy", || {
                        let (x, y) = ((k % 2) as f32 * 0.5, (k / 2) as f32 * 0.5);
                        let mut m = Mesh::new(&[vec3(-0.3, -0.3, 0.0), vec3(0.3, -0.3, 0.0), vec3(0.3, 0.3, 0.0), vec3(-0.3, 0.3, 0.0)], &[vec![0, 1, 2, 3]], 5.0);
                        for v in &mut m.v {
                            v.uv = vec2(x + (v.p.x / 0.6 + 0.5) * 0.5, y + (0.5 - v.p.y / 0.6) * 0.5);
                        }
                        m
                    });
                    // Leaves hang away from the wall at the bottom.
                    let turn = spin(Vec3::X, -rng.range(0.1, 0.5)) * spin(Vec3::Y, rng.about(0.35)) * spin(Vec3::Z, rng.about(0.8));
                    let size = rng.range(0.7, 1.15) * (1.0 - 0.3 * y / top);
                    self.s.node("ivy", Some(g), line.frame(u + rng.about(0.12), y, -0.12) * Mat4::from_scale_rotation_translation(Vec3::splat(size), turn, Vec3::ZERO), Some(m));
                }
            }
        }
    }

    /// Floors of a house that is open to the sky.
    fn floors(&mut self) {
        let k = self.k;
        let g = self.group("floors");
        let (w, d) = (k.width / 2.0 - THICK, k.depth / 2.0 - THICK);
        let top = if k.roof.shape == Shape::None { k.storeys / 2 } else { k.storeys };
        for storey in 0..=top {
            let y = RAISED + storey as f32 * k.storey_height;
            let (planks, step) = ((2.0 * d / 0.24) as usize, 0.5);
            let mut m = Mesh::default();
            for i in 0..planks {
                let z = -d + 2.0 * d * (i as f32 + 0.5) / planks as f32;
                // Each plank in runs over what still holds.
                let n = (2.0 * w / step) as usize;
                let mut start = None;
                for j in 0..=n {
                    let x = -w + 2.0 * w * j as f32 / n as f32;
                    let ok = storey == 0 || self.stands(vec3(x, 0.0, z)) > y + 0.3 + 0.5 * hash(i as i32, storey as i32, k.seed);
                    if ok && start.is_none() {
                        start = Some(x);
                    }
                    if let Some(a) = start.filter(|_| !ok || j == n) {
                        let b = if ok { x } else { x - step * hash(i as i32, j as i32, k.seed + 3) };
                        if b - a > 0.3 {
                            let c = lin("#5a4632") * (0.75 + 0.5 * hash(i as i32, 7, k.seed));
                            m.add(beam(vec3(a, y - 0.02, z), vec3(b, y - 0.02, z), 0.235, 0.04).color(c));
                        }
                        start = None;
                    }
                }
            }
            if storey > 0 {
                // Beams under it, longer than the planks where it broke.
                let mut x = -w + 0.4;
                while x < w {
                    let n = 20;
                    let hold: Vec<f32> = (0..=n).map(|j| -d + 2.0 * d * j as f32 / n as f32).filter(|&z| self.stands(vec3(x, 0.0, z)) > y - 0.5).collect();
                    if let (Some(&a), Some(&b)) = (hold.first(), hold.last()) {
                        if b - a > 0.8 {
                            m.add(beam(vec3(x, y - 0.13, a - 0.1), vec3(x, y - 0.13, b + 0.1), 0.12, 0.18).color(lin("#4d3b2a")));
                        }
                    }
                    x += 0.9;
                }
            }
            self.put(g, "floor", "wood", Mat4::IDENTITY, m);
        }
    }

    fn pitched_roof(&mut self) {
        let k = self.k;
        let g = self.group("roof");
        let along = self.along();
        let (a, b) = if along { (k.width / 2.0, k.depth / 2.0) } else { (k.depth / 2.0, k.width / 2.0) };
        let tan = libm::tanf(k.roof.pitch.to_radians());
        let hip = k.roof.shape == Shape::Hip;
        let over = k.roof.overhang;
        let side = if hip { over } else { over * 0.6 };
        let low = self.eave - over * tan + 0.05;
        let top = self.eave + b * tan + 0.05;
        // The ridge runs along x here and is turned afterwards.
        let put = |x: f32, y: f32, z: f32| if along { vec3(x, y, z) } else { vec3(z, y, -x) };
        let ridge = if hip { (a - b).max(0.05) } else { a + side };
        let (ea, eb) = (a + side, b + over);
        let tones = if k.roof.tiles == Tiles::Clay { &CLAY } else { &SLATE };
        let (clay, wood) = (self.f.get(&mut self.s, "clay"), self.f.get(&mut self.s, "wood"));
        let (fall, ragged, eave) = (self.fall, self.ragged, self.eave);
        let tower = k.tower.as_ref().map(|t| (corner(k, t.corner), t.radius));
        // Nothing holds the roof where the wall below is gone.
        let gone = move |p: Vec3| {
            stands(fall, &ragged, eave, p) < p.y.min(eave + 1.2) + 0.1 || tower.is_some_and(|(c, r)| vec3(p.x - c.x, 0.0, p.z - c.z).length() < r + 0.05)
        };
        let mut sides = vec![
            [put(-ea, low, eb), put(ea, low, eb), put(-ridge, top, 0.0), put(ridge, top, 0.0)],
            [put(ea, low, -eb), put(-ea, low, -eb), put(ridge, top, 0.0), put(-ridge, top, 0.0)],
        ];
        if hip {
            sides.push([put(ea, low, eb), put(ea, low, -eb), put(ridge, top, 0.0), put(ridge, top, 0.0)]);
            sides.push([put(-ea, low, -eb), put(-ea, low, eb), put(-ridge, top, 0.0), put(-ridge, top, 0.0)]);
        }
        for (i, [e0, e1, r0, r1]) in sides.iter().copied().enumerate() {
            let holes = (k.damage * (e1 - e0).length() * 0.25) as usize;
            Slope { e0, e1, r0, r1, seed: k.seed * 13 + i as u32, sag: k.roof.sag, moss: k.moss, loss: k.damage * 0.05, tones, holes, gone: &gone, clay, wood }.build(&mut self.s, g);
        }
        let loss = k.damage * 0.12;
        caps(&mut self.s, g, clay, tones, put(-ridge, top, 0.0), put(ridge, top, 0.0), k.roof.sag * 0.4, k.seed, loss, &gone);
        if hip {
            for (i, [e0, _, r0, _]) in sides.iter().copied().enumerate() {
                caps(&mut self.s, g, clay, tones, e0, r0, 0.0, k.seed + 1 + i as u32, loss, &gone);
            }
        }
        // Gutters and pipes under the eaves.
        for [e0, e1, ..] in sides {
            self.gutter(g, e0, e1);
        }
        for i in 0..k.chimneys {
            let u = if k.chimneys == 1 { 0.45 } else { -0.7 + 1.4 * i as f32 / (k.chimneys - 1) as f32 };
            let p = put(u * ridge.max(0.6 * a).min(a - 0.8), 0.0, if i % 2 == 0 { -0.7 } else { 0.7 });
            if !gone(vec3(p.x, eave, p.z)) {
                self.chimney(g, vec3(p.x, top - 1.6, p.z), 2.5, i);
            }
        }
    }

    fn gutter(&mut self, g: usize, e0: Vec3, e1: Vec3) {
        let k = self.k;
        let len = (e1 - e0).length();
        let d = (e1 - e0) / len;
        let n = vec3(-d.z, 0.0, d.x);
        let count = len.round().max(1.0) as usize;
        let c = lin("#6f746c");
        for i in 0..count {
            let p = e0 + d * (len * (i as f32 + 0.5) / count as f32);
            // Under the wall behind it.
            if self.stands(p - n * k.roof.overhang) < self.eave || self.by_tower(p, 0.1) || self.rng.chance(k.damage * 0.25) {
                continue;
            }
            let m = self.share("gutter", "metal", || {
                let mut p = vec![];
                for x in [-0.5, 0.5] {
                    for (r, back) in [(0.07, false), (0.062, true)] {
                        p.extend((0..7).map(|i| { let i = if back { 6 - i } else { i }; let a = PI + PI * i as f32 / 6.0; vec3(x, r * sin(a), r * cos(a)) }));
                    }
                }
                let mut f: Vec<Vec<usize>> = (0..14).map(|i| vec![i, (i + 1) % 14, 14 + (i + 1) % 14, 14 + i]).collect();
                f.push((0..14).rev().collect());
                f.push((14..28).collect());
                Mesh::closed(&p, f, 50.0).color(c)
            });
            let turn = Mat4::from_quat(spin(Vec3::Z, self.rng.about(0.01 + 0.03 * k.damage)));
            let m4 = frame(p + n * 0.05 - Vec3::Y * 0.02, d, Vec3::Y, n) * turn * Mat4::from_scale(vec3(len / count as f32, 1.0, 1.0));
            self.s.node("gutter", Some(g), m4, Some(m));
        }
        for u in [0.6, len - 0.6] {
            let p = e0 + d * u + n * 0.05;
            let q = p - n * (k.roof.overhang - 0.02);
            if self.stands(q) < self.eave || self.by_tower(p, 0.3) {
                continue;
            }
            let at = |v: Vec3, y: f32| vec3(v.x, y, v.z);
            let path = [at(p, p.y - 0.05), at(p, p.y - 0.18), at(q, p.y - 0.5), at(q, p.y - 1.5), at(q, 0.25), at(q + n * 0.12, 0.1)];
            self.put(g, "pipe", "metal", Mat4::IDENTITY, pipe(&path, 0.05, 8).color(c * 0.95));
        }
    }

    /// Posts, boards and a railing on brackets, in front of every upper storey.
    fn balcony(&mut self) {
        let k = self.k;
        let line = self.line(Face::Front);
        let deep = 0.95;
        let c = lin(&k.paint);
        for storey in 1..k.storeys {
            let y = RAISED + storey as f32 * k.storey_height;
            let g = self.group("balcony");
            for (a, b) in self.runs(line, y + 1.0) {
                let (a, b) = (a + 0.15, b - 0.15);
                if b - a < 1.0 {
                    continue;
                }
                let mut m = Mesh::default();
                for i in 0..5 {
                    let d = -deep * (i as f32 + 0.5) / 5.0;
                    m.add(beam(line.at(a, y, d), line.at(b, y, d), deep / 5.0 - 0.01, 0.045).color(c * (0.85 + 0.3 * hash(i, storey as i32, k.seed))));
                }
                for (h, w) in [(0.10, 0.07), (1.0, 0.11)] {
                    m.add(beam(line.at(a, y + h, -deep + 0.05), line.at(b, y + h, -deep + 0.05), w, 0.06).color(c));
                }
                self.put(g, "boards", "wood", Mat4::IDENTITY, m);
                let posts = ((b - a) / 1.9).ceil() as usize;
                let bracket = self.share("balcony-post", "wood", || {
                    let mut m = beam(vec3(0.0, -0.03, 0.0), vec3(0.0, 1.0, 0.0), 0.10, 0.10);
                    m.add(beam(vec3(0.0, -0.09, -deep + 0.05), vec3(0.0, -0.09, 0.08), 0.11, 0.13));
                    m.add(beam(vec3(0.0, -0.75, -deep + 0.05), vec3(0.0, -0.12, -0.18), 0.09, 0.09));
                    m.color(c * 0.9)
                });
                for i in 0..=posts {
                    self.s.node("post", Some(g), line.frame(a + 0.05 + (b - a - 0.1) * i as f32 / posts as f32, y, -deep + 0.05), Some(bracket));
                }
                // Sawn boards with a narrow waist.
                let board = self.share("balcony-board", "wood", || {
                    let half = [(0.0, 0.055), (0.25, 0.055), (0.36, 0.03), (0.47, 0.055), (0.62, 0.03), (0.84, 0.055)];
                    let mut p = vec![];
                    for z in [0.012, -0.012] {
                        p.extend(half.iter().map(|&(y, x)| vec3(x, y + 0.12, z)));
                        p.extend(half.iter().rev().map(|&(y, x)| vec3(-x, y + 0.12, z)));
                    }
                    let n = p.len() / 2;
                    let mut f: Vec<Vec<usize>> = (0..n).map(|i| vec![i, n + i, n + (i + 1) % n, (i + 1) % n]).collect();
                    for i in 0..n / 2 - 1 {
                        let q = [i, i + 1, n - 2 - i, n - 1 - i];
                        f.push(q.to_vec());
                        f.push(q.iter().rev().map(|v| v + n).collect());
                    }
                    Mesh::closed(&p, f, 40.0).color(c * 1.1)
                });
                let count = ((b - a) / 0.135) as usize;
                for i in 0..count {
                    if !self.rng.chance(k.damage * 0.25) {
                        self.s.node("board", Some(g), line.frame(a + (b - a) * (i as f32 + 0.5) / count as f32, y, -deep + 0.05), Some(board));
                    }
                }
            }
        }
    }

    fn chimney(&mut self, g: usize, at: Vec3, h: f32, i: u32) {
        let broken = self.rng.chance(self.k.damage * 0.4);
        let h = if broken { h * 0.7 } else { h };
        let (w, d) = (0.75, 0.6);
        let soot = lin("#b9aca0");
        self.put(g, "chimney", "brick", Mat4::from_translation(at + Vec3::Y * h / 2.0), block(w, h, d, if broken { 0.04 } else { 0.006 }, i).color(soot));
        if !broken {
            self.put(g, "chimney-top", "stone", Mat4::from_translation(at + Vec3::Y * (h + 0.04)), block(w + 0.22, 0.1, d + 0.22, 0.01, 3).color(lin("#9c9281")));
            for x in [-0.17, 0.17] {
                let m = self.share("chimney-pot", "clay", || lathe(&[(0.13, 0.0), (0.12, 0.05), (0.10, 0.1), (0.105, 0.4), (0.13, 0.42), (0.13, 0.48), (0.09, 0.48), (0.085, 0.1)], 14, 40.0).color(lin("#96573d")));
                self.s.node("chimney-pot", Some(g), Mat4::from_translation(at + vec3(x, h + 0.08, 0.0)), Some(m));
            }
        }
    }

    fn flat_roof(&mut self) {
        let k = self.k;
        let g = self.group("roof");
        let (w, d) = (k.width / 2.0 - 0.15, k.depth / 2.0 - 0.15);
        let y = self.eave - 0.35;
        let n = |l: f32| (l * 2.0 / 0.4).ceil() as usize;
        let (nx, nz) = (n(w), n(d));
        let bumps = Noise::new(1.5, k.seed + 31, 3);
        let mut p = vec![];
        for j in 0..=nz {
            for i in 0..=nx {
                let (x, z) = (-w + 2.0 * w * i as f32 / nx as f32, d - 2.0 * d * j as f32 / nz as f32);
                p.push(vec3(x, y + (bumps.at(x + 50.0, z + 50.0) - 0.5) * k.roof.sag, z));
            }
        }
        let mut f = vec![];
        for j in 0..nz {
            for i in 0..nx {
                let q = j * (nx + 1) + i;
                if self.stands((p[q] + p[q + nx + 2]) / 2.0) > self.eave {
                    f.push(vec![q, q + 1, q + nx + 2, q + nx + 1]);
                }
            }
        }
        let mut m = Mesh::new(&p, &f, 60.0).color(lin("#5f5b54"));
        f.iter_mut().for_each(|q| q.reverse());
        p.iter_mut().for_each(|p| p.y -= 0.18);
        m.add(Mesh::new(&p, &f, 60.0).color(lin("#8d8471")));
        self.put(g, "slab", "stone", Mat4::IDENTITY, m);
        // The top of the wall round it.
        let c = lin(&k.stone);
        for face in FACES {
            let line = self.line(face);
            for (a, b) in self.runs(line, self.eave) {
                let (p, q) = (line.at(a, self.eave + 0.04, THICK / 2.0), line.at(b, self.eave + 0.04, THICK / 2.0));
                self.put(g, "coping", "stone", Mat4::IDENTITY, beam(p, q, THICK + 0.1, 0.1).color(c));
            }
        }
        for i in 0..k.chimneys {
            let x = (i as f32 + 0.5) / k.chimneys as f32 * 2.0 - 1.0;
            let p = vec3(x * w * 0.7, y, if i % 2 == 0 { -0.4 } else { 0.4 } * d);
            if self.stands(p) > self.eave {
                self.chimney(g, p, 1.5, i);
            }
        }
    }

    fn tower(&mut self, t: &Tower) {
        let k = self.k;
        let g = self.group("tower");
        let c = corner(k, t.corner);
        let tall = self.eave + 1.3;
        // Starts where it is hidden inside the house. Angles run counter-clockwise from +x, seen from above.
        let from = libm::atan2f(c.z, -c.x);
        let line = Line::Round { c, r: t.radius, from, len: TAU * t.radius };
        let len = line.len();
        let mut holes = vec![];
        for storey in 0..k.storeys {
            let y = RAISED + storey as f32 * k.storey_height + 0.95;
            for i in [0.35, 0.5, 0.65] {
                holes.push(Hole { kind: Open::Window, u: len * i - 0.4, y, w: 0.8, h: 1.1 });
            }
        }
        let keep = self.fall.take();
        self.wall(g, line, &holes, &|_| tall, tall, k.seed * 7 + 5);
        for h in &holes {
            self.fill(g, line, h);
        }
        let stone = lin(&k.stone);
        let ring: Vec<Vec3> = (0..40).map(|i| line.at(len * i as f32 / 40.0, 0.0, 0.0)).collect();
        let mut m = Mesh::default();
        for y in (1..k.storeys).map(|i| RAISED + i as f32 * k.storey_height + 0.05).chain([tall - 0.15]) {
            let profile = [(0.0, 0.0), (0.06, 0.0), (0.09, 0.05), (0.16, 0.10), (0.17, 0.17), (0.0, 0.19)];
            m.add(moulding(&profile, &ring.iter().map(|p| *p + Vec3::Y * y).collect::<Vec<_>>(), true).color(stone));
        }
        self.put(g, "mouldings", "stone", Mat4::IDENTITY, m);
        let r = t.radius + 0.18;
        let outline: Vec<(f32, f32)> = match t.top {
            Top::Cone => vec![(r + 0.1, 0.0), (r * 0.55, r * 1.1), (0.06, r * 2.5), (0.0, r * 2.52)],
            Top::Dome => [(1.02, 0.0), (1.07, 0.18), (1.08, 0.4), (1.0, 0.72), (0.82, 1.02), (0.55, 1.26), (0.3, 1.42), (0.22, 1.55), (0.24, 1.62), (0.15, 1.8), (0.06, 2.2), (0.0, 2.6)].map(|(a, b)| (a * r, b * r)).to_vec(),
        };
        let copper = lin(if t.top == Top::Dome { "#5d8f7c" } else if k.roof.tiles == Tiles::Slate { "#5c5f63" } else { "#8a4a33" });
        let base = Mat4::from_translation(c + Vec3::Y * tall);
        let mut top = lathe(&outline, 32, 50.0).color(copper);
        // Seams between the sheets.
        for i in 0..12 {
            let a = TAU * i as f32 / 12.0;
            let path: Vec<Vec3> = outline.iter().filter(|p| p.0 > 0.2 * r).map(|&(r, y)| vec3((r + 0.01) * cos(a), y, -(r + 0.01) * sin(a))).collect();
            if path.len() > 1 {
                top.add(pipe(&path, 0.022, 5).color(copper * 0.8));
            }
        }
        self.put(g, "tower-top", "copper", base, top);
        self.fall = keep;
    }
}

fn back(w: f32, h: f32) -> Mesh {
    Mesh::new(&[vec3(-w, -h, 0.0), vec3(w, -h, 0.0), vec3(w, h, 0.0), vec3(-w, h, 0.0)], &[vec![0, 1, 2, 3]], 5.0).color(vec3(0.008, 0.007, 0.006))
}
