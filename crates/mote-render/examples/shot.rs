//! Draw a scene file without a window and save the picture:
//! `cargo run --release -p mote-render --example shot -- scene.scene out.png [key=value ...]`
//! Keys: size=1280x720, ticks=30, frames=1 (for timing), debug=collision,names,rays,cameras,
//! navigation,wireframe, eye=x,y,z,yaw,pitch (degrees), visible=1.
//! Assets are read from the folder of the scene, settings from its `mote.toml`.

use mote_core::glam::{EulerRot, Mat4, Quat, Vec3};
use mote_core::{MemoryAssets, Settings, World};
use mote_render::*;
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

fn read_dir(root: &Path, dir: &Path, out: &MemoryAssets) {
    for f in std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()) {
        if f.is_dir() {
            read_dir(root, &f, out);
        } else if let Ok(b) = std::fs::read(&f) {
            out.0.borrow_mut().insert(f.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"), b.into());
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [scene, out, rest @ ..] = &args[..] else { panic!("usage: shot scene.scene out.png [key=value ...]") };
    let get = |k: &str| rest.iter().find_map(|a| a.split_once('=').filter(|(n, _)| *n == k).map(|(_, v)| v.to_string()));
    let scene = Path::new(scene);
    let dir = scene.parent().unwrap();
    let assets = MemoryAssets::new(&[]);
    read_dir(dir, dir, &assets);
    let mut settings = std::fs::read_to_string(dir.join("mote.toml")).map(|t| Settings::parse(&t).unwrap()).unwrap_or_default();
    settings.main_scene = scene.file_name().unwrap().to_string_lossy().into();
    let (w_px, h_px) = get("size").and_then(|s| s.split_once('x').map(|(w, h)| (w.parse().unwrap(), h.parse().unwrap()))).unwrap_or((settings.window.width, settings.window.height));

    let mut world = World::new(settings, Rc::new(assets));
    let text = Rc::new(RefCell::new(mote_text::TextEngine::new()));
    let physics = mote_physics::Physics::new(&world.settings);
    world.add_module(Box::new(physics));
    world.add_module(Box::new(mote_model::Models));
    world.add_module(Box::new(mote_ui::Ui::new(text.clone())));
    world.mesh_loader = Some(mote_model::mesh_loader);
    world.start().unwrap();
    let mut r = Renderer::new_headless(w_px, h_px).unwrap();
    println!("{}", r.adapter());
    for _ in 0..get("ticks").map_or(30, |t| t.parse().unwrap()) {
        world.step(vec![]);
        r.after_tick(&world);
    }
    let mut view = View::default();
    let debug = get("debug").unwrap_or_default();
    let on = |k| debug.split(',').any(|d| d == k);
    view.debug = Debug { collision: on("collision"), names: on("names"), rays: on("rays"), cameras: on("cameras"), navigation: on("navigation"), wireframe: on("wireframe") };
    if let Some(e) = get("eye") {
        let v: Vec<f32> = e.split(',').map(|x| x.parse().unwrap()).collect();
        let turn = Quat::from_euler(EulerRot::YXZ, v[3].to_radians(), v[4].to_radians(), 0.0);
        view.camera_3d = Some(FreeCamera3D { transform: Mat4::from_rotation_translation(turn, Vec3::from_slice(&v)), fov: 60.0, orthogonal: false });
    }
    let n = get("frames").map_or(1, |f| f.parse().unwrap());
    let mut cpu = 0.0;
    for i in 0..=n {
        if i == 1 {
            cpu = 0.0;
        }
        text.borrow_mut().begin_frame();
        let ui = world.with_module(|w, u: &mut mote_ui::Ui| {
            u.set_scale(Viewport::new(&w.settings.window, w_px, h_px, 1.0).scale);
            u.draw_lists(w)
        }).unwrap();
        let t = Instant::now();
        r.render(&world, &ui, &mut text.borrow_mut(), &view).unwrap();
        cpu += t.elapsed().as_secs_f64();
        if i == 0 || i == n {
            let t = Instant::now();
            let img = r.capture().unwrap();
            println!("frame {i}: {:.2} ms cpu, {:.1} ms until read back, {:?}", cpu * 1000.0 / i.max(1) as f64, t.elapsed().as_secs_f64() * 1000.0, r.stats());
            if i == n {
                std::fs::write(out, encode_png(&img).unwrap()).unwrap();
            }
        }
    }
    for l in &world.log {
        println!("{:?} {}", l.level, l.message);
    }
    for (id, p) in r.take_problems() {
        println!("problem at {}: {p}", world.path_of(id));
    }
    if get("visible").is_some() {
        for v in r.visible().unwrap() {
            println!("{} {} {:.4}", world.path_of(v.node), v.rect, v.share);
        }
    }
}
