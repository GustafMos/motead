//! Painting with tiles that fit: whoever edits says where something shall be, `mote-collapse` finds what stands there.
//!
//! One node holds the area. Its `meta` lists the cells, as `{"tiles": "town.tiles", "cells": {"3 0 -2": ["street", 1]}}`
//! with a third entry `true` for tiles that stay; below it is one node for every tile that shows something.

use super::*;
use mote_collapse::{Ask, At, Placed, Set, STEPS};
use std::collections::BTreeMap;

pub type Cells = BTreeMap<At, Tile>;

#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub name: String,
    pub turn: u8,
    /// Chosen by hand, so drawing over it does not change it.
    pub fixed: bool,
}

pub struct Town {
    pub file: String,
    pub name: String,
    /// Path of the node that holds the area, once there is one.
    node: Option<String>,
    /// Middle of cell 0 before there is a node.
    from: Vec3,
    /// Cells on each side of the one under the mouse.
    pub wide: i32,
    pub erase: bool,
    under: Option<At>,
    stroke: BTreeSet<At>,
    /// What was filled last, to be thrown again.
    area: BTreeSet<At>,
    pub cell: Option<At>,
}

const MOST: usize = 2500;

fn around(at: At, wide: i32) -> impl Iterator<Item = At> {
    (-wide..=wide).flat_map(move |x| (-wide..=wide).map(move |z| [at[0] + x, at[1], at[2] + z]))
}
fn next(at: At, side: usize) -> At {
    std::array::from_fn(|i| at[i] + STEPS[side][i])
}

/// `Street_3_m2`: a node's name says where it stands.
fn node_name(at: At, tile: &str) -> String {
    let n = |i: i32| if i < 0 { format!("m{}", -i) } else { i.to_string() };
    let mut name: String = tile.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
    if let Some(c) = name.get(..1) {
        name = c.to_uppercase() + &name[1..];
    }
    let level = if at[1] == 0 { String::new() } else { format!("_{}", n(at[1])) };
    format!("{name}_{}_{}{level}", n(at[0]), n(at[2]))
}

fn read_cells(meta: &Json) -> Cells {
    let one = |(k, v): (&String, &Json)| {
        let at: Vec<i32> = k.split(' ').filter_map(|p| p.parse().ok()).collect();
        Some((at.try_into().ok()?, Tile { name: v[0].as_str()?.into(), turn: v[1].as_i64().unwrap_or(0).rem_euclid(4) as u8, fixed: v[2] == true }))
    };
    meta["cells"].as_object().into_iter().flatten().filter_map(one).collect()
}
fn write_cells(file: &str, cells: &Cells) -> Json {
    let list: serde_json::Map<String, Json> = cells.iter().map(|(at, t)| (format!("{} {} {}", at[0], at[1], at[2]), if t.fixed { json!([t.name, t.turn, true]) } else { json!([t.name, t.turn]) })).collect();
    json!({"tiles": file, "cells": list})
}

/// Fill `area` anew beside what stands. Only cells that are not fixed change; where nothing fits, more around it.
fn solve(set: &Set, now: &Cells, area: &BTreeSet<At>, seed: u64) -> Result<Cells, String> {
    let mut open: BTreeSet<At> = area.iter().filter(|a| !now.get(*a).is_some_and(|t| t.fixed)).copied().collect();
    let mut tries = 0;
    loop {
        let edge = |at: &At| open.contains(at) || (0..6).any(|s| open.contains(&next(*at, s)));
        let given = now.iter().filter(|(at, _)| !open.contains(*at) && edge(at)).map(|(at, t)| Placed { at: *at, tile: t.name.clone(), turn: t.turn }).collect();
        match set.solve(&Ask { cells: open.iter().copied().collect(), given, seed: seed.wrapping_add(tries), ..Ask::default() }) {
            Ok(found) => {
                let mut out = now.clone();
                out.extend(found.into_iter().filter(|p| open.contains(&p.at)).map(|p| (p.at, Tile { name: p.tile, turn: p.turn, fixed: false })));
                return Ok(out);
            }
            Err(e) if tries == 3 => return Err(format!("Nothing fits there: {}", e.why)),
            Err(e) => {
                tries += 1;
                open.extend(around(e.at, tries as i32).filter(|a| now.get(a).is_some_and(|t| !t.fixed)));
            }
        }
    }
}

impl Editor {
    pub(super) fn paint_with(&mut self, s: &Session, file: &str, name: &str) {
        self.town = Some(Town { file: file.into(), name: name.into(), node: None, from: Vec3::ZERO, wide: 1, erase: false, under: None, stroke: BTreeSet::new(), area: BTreeSet::new(), cell: None });
        match self.tiles(s) {
            Ok(_) => self.find_town(s),
            Err(e) => {
                self.town = None;
                self.bad(e);
            }
        }
    }

    fn tiles(&self, s: &Session) -> Result<Set, String> {
        let file = &self.town.as_ref().ok_or("nothing to paint with")?.file;
        let data = s.game.world.assets.read(file).ok_or_else(|| format!("{file} is gone."))?;
        Set::parse(&String::from_utf8_lossy(&data)).map_err(|e| format!("{file}: {e}"))
    }

    /// The node of an area that was painted before with the same tiles.
    fn find_town(&mut self, s: &Session) {
        let w = &s.game.world;
        let Some(t) = &mut self.town else { return };
        if t.node.as_ref().is_some_and(|n| resolve(w, n).is_ok()) {
            return;
        }
        t.node = w.subtree(w.scene_root()).into_iter().find(|n| w.node(*n).v(nodes::Node::meta).field("tiles").as_str() == t.file && !w.node(*n).origins.is_empty()).map(|n| w.path_of(n));
    }
    fn town_node(&self, w: &World) -> Option<NodeId> {
        resolve(w, self.town.as_ref()?.node.as_ref()?).ok()
    }
    fn cells(&self, w: &World) -> Cells {
        self.town_node(w).map(|n| read_cells(&w.node(n).v(nodes::Node::meta).to_json())).unwrap_or_default()
    }
    fn town_place(&self, w: &World) -> Mat4 {
        self.town_node(w).map_or_else(|| Mat4::from_translation(self.town.as_ref().map_or(Vec3::ZERO, |t| t.from)), |n| w.xform3(n))
    }

    /// The cell under the mouse.
    fn cell_at(&mut self, s: &mut Session, size: Vec3) -> Option<At> {
        if self.panel.covers(self.mouse.x, self.mouse.y) {
            return None;
        }
        let x = self.town_place(&s.game.world);
        let p = space::sight(s, self.mouse.x, self.mouse.y).and_then(|r| space::surface(s, r, NodeId::NONE, x.w_axis.y))?;
        let t = self.town.as_mut()?;
        if t.node.is_none() && t.stroke.is_empty() {
            // The grid begins where the first stroke does, on round numbers.
            t.from = ((p / size).round() * size).with_y((p.y * 100.0).round() / 100.0);
        }
        let x = if t.node.is_none() { Mat4::from_translation(t.from) } else { x };
        let c = (x.inverse().transform_point3(p) / size + 0.5).floor();
        Some([c.x as i32, 0, c.z as i32])
    }

    pub(super) fn town_press(&mut self, s: &mut Session) -> Option<Drag> {
        self.find_town(s);
        let size = match self.tiles(s) {
            Ok(t) => Vec3::from(t.cell),
            Err(e) => {
                self.bad(e);
                return None;
            }
        };
        let at = self.cell_at(s, size)?;
        let t = self.town.as_mut()?;
        t.under = Some(at);
        t.stroke = around(at, t.wide).collect();
        Some(Drag::Paint { first: at, size })
    }

    pub(super) fn town_moved(&mut self, s: &mut Session, stroke: Option<Vec3>) {
        let Some(size) = stroke.or_else(|| self.tiles(s).ok().map(|t| t.cell.into())) else { return };
        let at = self.cell_at(s, size);
        let Some(t) = &mut self.town else { return };
        if let (Some(_), Some(a), Some(b)) = (stroke, t.under, at) {
            // The mouse jumps over cells when it is fast.
            let n = (b[0] - a[0]).abs().max((b[2] - a[2]).abs()).clamp(1, 500);
            for i in 0..=n {
                let on = |k: usize| a[k] + ((b[k] - a[k]) as f32 * i as f32 / n as f32).round() as i32;
                if t.stroke.len() < MOST {
                    t.stroke.extend(around([on(0), 0, on(2)], t.wide));
                }
            }
        }
        if at.is_some() || stroke.is_none() {
            t.under = at;
        }
    }

    pub(super) fn town_release(&mut self, s: &mut Session, first: At) {
        let now = self.cells(&s.game.world);
        let Some(t) = &mut self.town else { return };
        let stroke = std::mem::take(&mut t.stroke);
        let click = t.under == Some(first) && stroke.len() <= ((t.wide * 2 + 1) * (t.wide * 2 + 1)) as usize;
        t.cell = None;
        let r = if t.erase {
            self.town_erase(s, &stroke)
        } else if click && now.contains_key(&first) {
            t.cell = Some(first);
            Ok(())
        } else {
            t.area = stroke.clone();
            self.town_fill(s, now, stroke, true)
        };
        self.check(r);
    }

    /// `grow`: what stands beside new cells may change too, so that streets go on.
    fn town_fill(&mut self, s: &mut Session, now: Cells, mut area: BTreeSet<At>, grow: bool) -> Result<(), String> {
        let set = self.tiles(s)?;
        if grow {
            let beside: Vec<At> = area.iter().filter(|a| !now.contains_key(*a)).flat_map(|a| (0..4).map(|s| next(*a, s))).filter(|a| now.contains_key(a)).collect();
            area.extend(beside);
        }
        self.chance();
        let new = solve(&set, &now, &area, self.dice >> 20)?;
        self.town_write(s, &set, "Paint", now, new)
    }

    fn town_erase(&mut self, s: &mut Session, area: &BTreeSet<At>) -> Result<(), String> {
        let now = self.cells(&s.game.world);
        let mut new = now.clone();
        new.retain(|at, _| !area.contains(at));
        self.town_write(s, &self.tiles(s)?, "Erase in", now, new)
    }

    /// Throw the last area again.
    fn town_again(&mut self, s: &mut Session) -> Result<(), String> {
        let now = self.cells(&s.game.world);
        let mut area = self.town.as_ref().map(|t| t.area.clone()).unwrap_or_default();
        area.retain(|a| now.contains_key(a));
        if area.is_empty() {
            area = now.keys().copied().collect();
        }
        if area.is_empty() { Ok(()) } else { self.town_fill(s, now, area, false) }
    }

    fn town_write(&mut self, s: &mut Session, set: &Set, what: &str, now: Cells, new: Cells) -> Result<(), String> {
        if now == new {
            return Ok(());
        }
        let Some(t) = &self.town else { return Ok(()) };
        let (file, name, from) = (t.file.clone(), t.name.clone(), t.from);
        let label = format!("{what} {name}");
        self.history.open = false;
        if self.town_node(&s.game.world).is_none() {
            let props = json!({"position": from.to_array(), "meta": {"tiles": file}});
            let into = self.shelf.into.clone();
            let path = self.add(s, &label, &into, "Node3D", &name, props.as_object().cloned().unwrap_or_default())?;
            if let Some(t) = &mut self.town {
                t.node = Some(path);
            }
            self.history.open = true;
        }
        let id = self.town_node(&s.game.world).ok_or("The painted area is gone.")?;
        let at = s.game.world.node(id).origins.first().cloned().ok_or("The painted area is in no scene file.")?;
        let x = s.game.world.xform3(id);
        let size = Vec3::from(set.cell);
        let gone: BTreeSet<String> = now.iter().filter(|(at, t)| new.get(*at).is_none_or(|n| (&n.name, n.turn) != (&t.name, t.turn))).map(|(at, t)| node_name(*at, &t.name)).collect();
        let mut fresh = vec![];
        for (at, t) in new.iter().filter(|(at, t)| now.get(*at).is_none_or(|n| (&n.name, n.turn) != (&t.name, t.turn))) {
            let Some((_, tile)) = set.tiles.iter().find(|x| x.0 == t.name) else { continue };
            let (kind, model) = if !tile.scene.is_empty() { (tile.scene.as_str(), None) } else if !tile.model.is_empty() { ("Model3D", Some(&tile.model)) } else { continue };
            let mut p = Vec3::new(at[0] as f32, at[1] as f32, at[2] as f32) * size;
            // On land every tile stands at the height of its middle.
            let on = x.transform_point3(p);
            if let Some(h) = space::height(s, on) {
                p.y += h - x.w_axis.y;
            }
            let mut props = vec![("position", tidy(json!(p.to_array())))];
            props.extend(model.map(|m| ("model", json!(m))));
            if t.turn != 0 {
                props.push(("rotation_degrees", json!([0, t.turn as i32 * 90, 0])));
            }
            fresh.push((kind.to_string(), node_name(*at, &t.name), props));
        }
        self.history.change(s, &label, &at.scene, |d| {
            let i = d.find(&at.path).ok_or("The painted area is no longer in its file.")?;
            let (depth, end) = (d.nodes[i].depth, d.nodes[i].end);
            let below = if &*at.path == "." { String::new() } else { format!("{}/", at.path) };
            let mut lines = d.lines.clone();
            let mut add = vec![];
            for (kind, name, props) in &fresh {
                add.push(format!("{}[{kind}] {name}", "  ".repeat(depth + 1)));
                add.extend(props.iter().map(|(k, v)| format!("{}{k} = {}", "  ".repeat(depth + 2), mote_core::scene::compact(v))));
            }
            lines.splice(end..end, add);
            // From the end, so that the numbers of the lines before stay true.
            let mut cut: Vec<(usize, usize)> = gone.iter().filter_map(|n| d.find(&format!("{below}{n}"))).map(|i| (d.nodes[i].line, d.nodes[i].end)).collect();
            cut.sort_unstable();
            for (a, b) in cut.into_iter().rev() {
                lines.drain(a..b);
            }
            *d = mote_core::scene::SceneDoc::parse(&lines.join("\n")).map_err(|e| e.to_string())?;
            d.set_prop(&at.path, "meta", Some(&write_cells(&file, &new)))
        })?;
        self.history.open = false;
        self.tell(format!("{label}: {} cells, saved in {}", new.len(), at.scene));
        Ok(())
    }

    /// Put a certain tile where one is selected; around it others give way if they must.
    fn town_choose(&mut self, s: &mut Session, name: &str) -> Result<(), String> {
        let Some(at) = self.town.as_ref().and_then(|t| t.cell) else { return Ok(()) };
        let set = self.tiles(s)?;
        let now = self.cells(&s.game.world);
        let i = set.tiles.iter().position(|t| t.0 == name).ok_or("That tile is gone.")?;
        let mut turns: Vec<u8> = set.turns(i).collect();
        if let Some(t) = now.get(&at).filter(|t| t.name == name) {
            // The same again: turned further.
            let from = turns.iter().position(|x| *x == t.turn).map_or(0, |i| i + 1);
            let n = turns.len();
            turns.rotate_left(from % n.max(1));
        }
        let fits: Vec<u8> = self.fitting(&set, &now, at).into_iter().filter(|c| c.0 == name).map(|c| c.1).collect();
        // Those that fit as it is come first.
        turns.sort_by_key(|t| !fits.contains(t));
        let mut last = String::new();
        for turn in turns {
            let mut new = now.clone();
            new.insert(at, Tile { name: name.into(), turn, fixed: true });
            if !fits.contains(&turn) {
                let ring = around(at, 1).filter(|a| *a != at && now.contains_key(a)).collect();
                match solve(&set, &new, &ring, self.dice >> 20) {
                    Ok(n) => new = n,
                    Err(e) => {
                        last = e;
                        continue;
                    }
                }
            }
            return self.town_write(s, &set, "Choose in", now, new);
        }
        Err(last)
    }

    /// Tiles that fit a cell while everything around it stays.
    fn fitting(&self, set: &Set, now: &Cells, at: At) -> Vec<(String, u8)> {
        let given = (0..6).map(|s| next(at, s)).filter_map(|a| now.get(&a).map(|t| Placed { at: a, tile: t.name.clone(), turn: t.turn })).collect();
        set.options(at, &Ask { given, ..Ask::default() }).unwrap_or_default().into_iter().map(|c| (c.tile, c.turn)).collect()
    }

    fn town_release_cell(&mut self, s: &mut Session) -> Result<(), String> {
        let now = self.cells(&s.game.world);
        let mut new = now.clone();
        if let Some(t) = self.town.as_ref().and_then(|t| t.cell).and_then(|c| new.get_mut(&c)) {
            t.fixed = !t.fixed;
        }
        self.town_write(s, &self.tiles(s)?, "Keep in", now, new)
    }

    /// True: the key was meant for painting.
    pub(super) fn town_key(&mut self, s: &mut Session, key: &str) -> bool {
        let Some(t) = &mut self.town else { return false };
        let r = match key {
            "Escape" if t.cell.is_some() => {
                t.cell = None;
                Ok(())
            }
            "Escape" => {
                self.town = None;
                Ok(())
            }
            "R" => match t.cell.and_then(|c| self.cells(&s.game.world).get(&c).map(|t| t.name.clone())) {
                Some(name) => self.town_choose(s, &name),
                None => self.town_again(s),
            },
            "X" => {
                t.erase = !t.erase;
                t.cell = None;
                Ok(())
            }
            "BracketLeft" | "Minus" => {
                t.wide = (t.wide - 1).max(0);
                Ok(())
            }
            "BracketRight" | "Equal" => {
                t.wide = (t.wide + 1).min(8);
                Ok(())
            }
            "Delete" | "Backspace" => {
                let one = t.cell.take().map(|c| BTreeSet::from([c]));
                one.map_or(Ok(()), |a| self.town_erase(s, &a))
            }
            _ => return false,
        };
        self.check(r);
        true
    }

    /// Buttons of the page. True: it was one of these.
    pub(super) fn town_button(&mut self, s: &mut Session, id: &str) -> bool {
        let key = match id {
            "town-again" => {
                if let Some(t) = &mut self.town {
                    t.cell = None;
                }
                "R"
            }
            "town-erase" => "X",
            "town-less" => "BracketLeft",
            "town-more" => "BracketRight",
            "town-done" => {
                self.town = None;
                return true;
            }
            "town-keep" => {
                let r = self.town_release_cell(s);
                self.check(r);
                return true;
            }
            _ => {
                let Some(i) = id.strip_prefix("tile-").and_then(|i| i.parse::<usize>().ok()) else { return false };
                let r = self.tiles(s).and_then(|set| set.tiles.get(i).map_or(Ok(()), |t| self.town_choose(s, &t.0)));
                self.check(r);
                return true;
            }
        };
        self.town_key(s, key)
    }

    pub(super) fn town_page(&self, s: &Session) -> Json {
        let Some(t) = &self.town else { return Json::Null };
        let cell = t.cell.and_then(|at| {
            let (set, now) = (self.tiles(s).ok()?, self.cells(&s.game.world));
            let tile = now.get(&at)?;
            let fits = self.fitting(&set, &now, at);
            let all: Vec<Json> = set.tiles.iter().enumerate().map(|(i, (n, _))| json!({"i": i, "name": n.replace('_', " "), "on": *n == tile.name, "fits": fits.iter().any(|f| f.0 == *n)})).collect();
            Some(json!({"name": tile.name.replace('_', " "), "fixed": tile.fixed, "tiles": all}))
        });
        json!({"name": t.name, "wide": t.wide * 2 + 1, "erase": t.erase, "cell": cell})
    }

    /// Outline of the cells that a stroke covers, on the ground, as ends of lines in the world.
    pub(super) fn town_lines(&self, s: &Session) -> Vec<(Vec3, Vec3, &'static str)> {
        let Some(t) = &self.town else { return vec![] };
        let Ok(set) = self.tiles(s) else { return vec![] };
        let (x, size) = (self.town_place(&s.game.world), Vec3::from(set.cell));
        let mut out = vec![];
        let mut outline = |cells: &BTreeSet<At>, kind: &'static str| {
            for c in cells {
                let mid = Vec3::new(c[0] as f32, c[1] as f32, c[2] as f32);
                for side in (0..4).filter(|side| !cells.contains(&next(*c, *side))) {
                    let ahead = Vec3::new(STEPS[side][0] as f32, 0.0, STEPS[side][2] as f32) / 2.0;
                    let aside = Vec3::new(-ahead.z, 0.0, ahead.x);
                    let p = |v: Vec3| x.transform_point3((mid + v) * size) + Vec3::Y * 0.05;
                    out.push((p(ahead - aside), p(ahead + aside), kind));
                }
            }
        };
        let kind = if t.erase { "x thin" } else { "box" };
        if !t.stroke.is_empty() {
            outline(&t.stroke, kind);
        } else if let Some(c) = t.under {
            outline(&around(c, t.wide).collect(), kind);
        }
        if let Some(c) = t.cell {
            outline(&BTreeSet::from([c]), "turn");
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_are_text_and_come_back() {
        let cells = Cells::from([([3, 0, -2], Tile { name: "street".into(), turn: 1, fixed: false }), ([0, 1, 0], Tile { name: "well".into(), turn: 0, fixed: true })]);
        assert_eq!(read_cells(&write_cells("a.tiles", &cells)), cells);
        assert_eq!(node_name([3, 0, -2], "old street"), "Old_street_3_m2");
    }

    #[test]
    fn a_street_goes_on_and_what_is_fixed_stays() {
        let set = Set::parse(r#"{"border": "g", "tiles": {"g": {"sides": ["g","g","g","g"], "weight": 0.01}, "s": {"sides": ["r","g","r","g"]}, "e": {"sides": ["r","g","g","g"], "weight": 0.01}, "c": {"sides": ["r","r","g","g"]}}}"#).unwrap();
        let mut now = solve(&set, &Cells::new(), &around([0, 0, 0], 3).collect(), 1).unwrap();
        assert_eq!(now.len(), 49);
        now.insert([1, 0, 1], Tile { name: "g".into(), turn: 0, fixed: true });
        let new = solve(&set, &now, &around([0, 0, 0], 2).collect(), 5).unwrap();
        assert_eq!(new[&[1, 0, 1]], now[&[1, 0, 1]]);
        assert_eq!(new[&[3, 0, 3]], now[&[3, 0, 3]]);
        assert_ne!(new, now);
    }
}
