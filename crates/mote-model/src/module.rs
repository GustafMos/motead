//! Runs `Model3D` animations: time, looping, cross-fades and the end signal. All state is in
//! node properties, so there is nothing to save here.

use crate::human::GRIPS;
use crate::{load, AnimState, Model};
use mote_core::glam::Mat4;
use mote_core::nodes::{BoneAttachment3D, CrowdInstance3D, Model3D as M, Node3D};
use mote_core::world::{Args, CallResult, GlobalDef, Module, Phase};
use mote_core::{NodeId, Value, World};
use serde_json::json;
use std::sync::Arc;

/// The module to add to a world. Also set `World::mesh_loader` to [`crate::mesh_loader`].
#[derive(Default)]
pub struct Models;

/// What a `Model3D` node plays now.
pub fn anim_state(w: &World, id: NodeId) -> AnimState {
    let n = w.node(id);
    AnimState {
        animation: n.str(M::active_animation).into(),
        time: n.f32(M::animation_time),
        previous: n.str(M::previous_animation).into(),
        previous_time: n.f32(M::previous_time),
        blend: n.f32(M::blend),
    }
}

/// Begin `name`, fading from what plays now.
fn start(w: &mut World, id: NodeId, model: &Model, name: &str) {
    let n = w.node(id);
    // Fading in from the rest pose would show every spawned character in a T-pose.
    let fade = !n.str(M::active_animation).is_empty() && n.f32(M::blend_time) > 0.0;
    let (prev, time) = (n.v(M::active_animation).clone(), n.v(M::animation_time).clone());
    let backwards = n.f32(M::speed_scale) < 0.0;
    w.put(id, M::previous_animation, prev);
    w.put(id, M::previous_time, time);
    w.put(id, M::active_animation, name);
    w.put(id, M::animation, name);
    w.put(id, M::animation_time, if backwards { model.animation(name).map_or(0.0, |a| a.length as f64) } else { 0.0 });
    w.put(id, M::blend, if fade { 0.0 } else { 1.0 });
}

/// Node of the model that an attachment follows, and the way from there to the attachment.
pub fn bone_of(w: &World, model: &Model, id: NodeId) -> Result<(usize, Mat4), String> {
    let name = w.node(id).str(BoneAttachment3D::bone_name);
    let human = model.human.as_ref();
    let bone = model.nodes.iter().position(|n| n.name == name).or_else(|| human.ok()?.bone(name));
    bone.map(|b| (b, Mat4::IDENTITY)).or_else(|| human.ok()?.grip(name)).ok_or_else(|| {
        if GRIPS.contains(&name) {
            return format!("{} has no `{name}`, which needs a human skeleton with hands", model.path);
        }
        let hint = mote_core::registry::suggest(name, model.nodes.iter().map(|n| &*n.name)).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
        format!("{} has no bone `{name}`.{hint}", model.path)
    })
}

/// Put every `BoneAttachment3D` where its bone is now.
fn attach(w: &mut World) {
    let mut last: Option<(NodeId, Arc<Model>, Vec<Mat4>)> = None;
    for id in w.of_type(BoneAttachment3D::ID) {
        let of = w.node(id).parent;
        if w.get_node(of).is_some_and(|n| n.is(CrowdInstance3D::ID)) {
            // Every unit has its own hand, so only what is drawn per unit can be in it.
            for c in w.node(id).children.clone() {
                if !w.node(c).is(CrowdInstance3D::ID) {
                    w.error("model", c, "only a CrowdInstance3D can hang on a bone of a crowd; its `look` says which units have it");
                }
            }
            continue;
        }
        let Some(parent) = w.get_node(of).filter(|n| w.in_tree(id) && n.is(M::ID)) else {
            if w.in_tree(id) {
                w.error("model", id, "a BoneAttachment3D must be a direct child of a Model3D or of a CrowdInstance3D with a model");
            }
            continue;
        };
        if parent.str(M::model).is_empty() {
            continue;
        }
        if last.as_ref().is_none_or(|l| l.0 != of) {
            // A file that cannot be read is reported for the model itself.
            let Ok(model) = load(&w.assets, parent.str(M::model)) else { continue };
            let globals = model.globals(&model.pose(&anim_state(w, of)));
            last = Some((of, model, globals));
        }
        let (_, model, globals) = last.as_ref().expect("set above");
        match bone_of(w, model, id) {
            Ok((bone, on)) => {
                let (s, r, t) = (globals[bone] * on).to_scale_rotation_translation();
                w.put(id, Node3D::position, t);
                w.put(id, Node3D::quaternion, r);
                w.put(id, Node3D::scale, s);
            }
            Err(e) => w.error("model", id, e),
        }
    }
}

fn advance(t: f64, step: f64, length: f64, looping: bool) -> f64 {
    match looping {
        _ if length <= 0.0 => 0.0,
        true => (t + step).rem_euclid(length),
        false => (t + step).clamp(0.0, length),
    }
}

impl Module for Models {
    fn name(&self) -> &'static str {
        "models"
    }

    fn tick(&mut self, w: &mut World, phase: Phase, dt: f64) {
        if phase != Phase::Late {
            return;
        }
        for id in w.of_type(M::ID) {
            let n = w.node(id);
            if n.str(M::model).is_empty() || !w.can_process(id) {
                continue;
            }
            let changed = n.str(M::animation) != n.str(M::active_animation);
            if !changed && n.str(M::active_animation).is_empty() && n.f32(M::blend) >= 1.0 {
                continue;
            }
            let model: Arc<Model> = match load(&w.assets, n.str(M::model)) {
                Ok(m) => m,
                Err(e) => {
                    w.error("model", id, e);
                    continue;
                }
            };
            if changed {
                let name = n.str(M::animation).to_string();
                if !name.is_empty() && model.animation(&name).is_none() {
                    w.error("model", id, model.no_animation(&name));
                }
                start(w, id, &model, &name);
                continue;
            }
            let (speed, looping) = (n.f64(M::speed_scale), n.bool(M::looping));
            let length = |name: &str| model.animation(name).map_or(0.0, |a| a.length as f64);
            let name = n.str(M::active_animation).to_string();
            let (len, old) = (length(&name), n.f64(M::animation_time));
            let time = advance(old, dt * speed, len, looping);
            let end = if speed < 0.0 { 0.0 } else { len };
            let ended = !looping && !name.is_empty() && old != end && time == end;
            let (blend, fade) = (n.f64(M::blend), n.f64(M::blend_time));
            if blend < 1.0 {
                let prev = advance(n.f64(M::previous_time), dt * speed, length(n.str(M::previous_animation)), looping);
                w.put(id, M::previous_time, prev);
                w.put(id, M::blend, if fade > 0.0 { (blend + dt / fade).min(1.0) } else { 1.0 });
            }
            w.put(id, M::animation_time, time);
            if ended {
                w.defer_emit(id, "animation_finished", vec![name.into()]);
            }
        }
        attach(w);
    }

    fn method(&mut self, w: &mut World, id: NodeId, method: &str, args: Args) -> Option<CallResult> {
        if !w.node(id).is(M::ID) || !matches!(method, "play" | "get_animation_list") {
            return None;
        }
        Some((|| {
            let model = load(&w.assets, w.node(id).str(M::model))?;
            if method == "get_animation_list" {
                return Ok(model.animations.iter().map(|a| Value::from(&a.name)).collect::<Vec<_>>().into());
            }
            let [name] = args else { return Err("play needs one argument: (name: Str)".into()) };
            if model.animation(name.as_str()).is_none() {
                return Err(format!("play: {}", model.no_animation(name.as_str())));
            }
            start(w, id, &model, name.as_str());
            Ok(Value::Nil)
        })())
    }

    fn globals(&self) -> &'static [GlobalDef] {
        &[
            GlobalDef { name: "models.make", sig: "(description: Str) -> Str", doc: "A model made while the game runs, from a description of mote-kit (KIT.md), such as a person. Gives the path to assign to a `model` at once and builds it beside the game, in a few seconds; assigning it earlier waits. The same text gives the same model on every computer." },
            GlobalDef { name: "models.ready", sig: "(path: Str) -> Bool", doc: "Whether a model from `models.make` is built." },
            GlobalDef { name: "models.forget", sig: "(path: Str)", doc: "Free a model from `models.make` that no node shows any more; a portrait takes some 70 MB. `models.make` builds it again." },
            GlobalDef { name: "models.describe", sig: "(file: Asset) -> Map", doc: "Meshes, animations, materials, sizes and bounds of a model file." },
            GlobalDef { name: "models.moves", sig: "(pack: Str = \"\") -> List", doc: "Names of the moves that animation packs add to every person." },
            GlobalDef { name: "models.move_info", sig: "(file: Asset, name: Str) -> Map", doc: "An animation of a model or a move from a pack: `seconds`, `loops`, and for this model `speed` in metres per second that fits the feet, and `travel`, how far the move would go; moves from packs stay in place." },
        ]
    }

    fn global(&mut self, w: &mut World, func: &str, args: Args) -> CallResult {
        let text = |i: usize| args.get(i).map_or("", Value::as_str);
        Ok(match func {
            "models.make" => crate::made::make(text(0)).as_str().into(),
            "models.ready" => crate::made::ready(text(0)).into(),
            "models.forget" => {
                crate::forget(text(0));
                Value::Nil
            }
            "models.moves" => {
                let l = crate::library(&w.assets);
                let of = |p: &str| text(0).is_empty() || text(0) == p;
                l.packs.iter().filter(|(p, _)| of(p)).flat_map(|(_, (m, _))| m.iter().map(|m| Value::from(&m.name))).collect::<Vec<_>>().into()
            }
            "models.move_info" => {
                let m = load(&w.assets, text(0))?;
                let a = m.animation(text(1)).ok_or_else(|| m.no_animation(text(1)))?;
                let own = m.animations.iter().any(|x| x.name == text(1));
                let info = match (m.library.find(text(1)), &m.human) {
                    (Some(i), Ok(h)) if !own => json!({"seconds": a.length, "loops": i.loops, "speed": i.pace * h.leg, "travel": (i.travel * h.leg).to_array()}),
                    _ => json!({"seconds": a.length}),
                };
                Value::from_json(&info)
            }
            _ => Value::from_json(&load(&w.assets, text(0))?.describe()),
        })
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}
