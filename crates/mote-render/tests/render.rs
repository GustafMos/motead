//! Draws small scenes on whatever graphics driver there is and looks at the pixels.

use mote_core::draw::{Blend, DrawCmd, DrawList, Gradient, GradientKind, Group, Quad, Shape, Tex};
use mote_core::glam::{Affine2, Mat3, Vec2, Vec3, Vec4};
use std::sync::Arc;
use mote_core::*;
use mote_render::*;
use mote_text::TextEngine;
use std::path::PathBuf;
use std::rc::Rc;

const ROBOT: &[u8] = include_bytes!("../../mote-model/assets/robot.glb");

struct Game {
    w: World,
    r: Renderer,
    text: TextEngine,
    files: Rc<MemoryAssets>,
    ui: Vec<DrawList>,
}

fn png(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    encode_png(&Image { width: w, height: h, rgba: (0..w * h).flat_map(|i| f(i % w, i / w)).collect() }).unwrap()
}

/// 320 x 180 unless `toml` says otherwise.
fn game(toml: &str, scene: &str) -> Game {
    let files = Rc::new(MemoryAssets::new(&[("main.scene", scene)]));
    let put = |n: &str, b: Vec<u8>| { files.0.borrow_mut().insert(n.into(), b.into()); };
    put("robot.glb", ROBOT.to_vec());
    // Left half red, right half green; a sheet of two frames.
    put("two.png", png(16, 8, |x, _| if x < 8 { [255, 0, 0, 255] } else { [0, 255, 0, 255] }));
    let mut settings = Settings::parse(toml).unwrap();
    if !toml.contains("[window]") {
        (settings.window.width, settings.window.height) = (320, 180);
    }
    let size = (settings.window.width, settings.window.height);
    let mut w = World::new(settings, files.clone());
    w.add_module(Box::new(mote_crowd::Crowd::new()));
    w.add_module(Box::new(mote_shroud::Shroud::new()));
    w.add_module(Box::new(mote_model::Models));
    w.mesh_loader = Some(mote_model::mesh_loader);
    w.start().unwrap();
    assert!(w.log.is_empty(), "{:?}", w.log);
    Game { w, r: Renderer::new_headless(size.0, size.1).unwrap(), text: TextEngine::new(), files, ui: vec![] }
}

impl Game {
    fn steps(&mut self, n: usize) {
        for _ in 0..n {
            self.w.step(vec![]);
            self.r.after_tick(&self.w);
        }
    }
    fn draw_with(&mut self, view: &View) -> Image {
        self.text.begin_frame();
        self.r.render(&self.w, &self.ui, &mut self.text, view).unwrap();
        self.r.capture().unwrap()
    }
    fn draw(&mut self) -> Image {
        self.draw_with(&View::default())
    }
    fn at(&self, path: &str) -> NodeId {
        self.w.find(self.w.scene_root(), path).unwrap_or_else(|| panic!("{path}"))
    }
    fn problems(&mut self) -> Vec<String> {
        self.r.take_problems().into_iter().map(|p| p.1).collect()
    }
}

fn px(i: &Image, x: u32, y: u32) -> [i32; 3] {
    let o = ((y * i.width + x) * 4) as usize;
    [i.rgba[o] as i32, i.rgba[o + 1] as i32, i.rgba[o + 2] as i32]
}
#[track_caller]
fn near(i: &Image, x: u32, y: u32, want: [i32; 3], tolerance: i32) {
    let got = px(i, x, y);
    assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() <= tolerance), "pixel {x}, {y} is {got:?}, expected {want:?}");
}
fn brightness(i: &Image, x: u32, y: u32) -> i32 {
    px(i, x, y).iter().sum()
}

/// Compare means of 8 x 8 blocks, which drivers agree on. `MOTE_UPDATE_GOLDEN=1` writes new ones.
fn golden(name: &str, i: &Image) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/golden/{name}.png"));
    if std::env::var_os("MOTE_UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, encode_png(i).unwrap()).unwrap();
    }
    let want = Image::decode(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!((i.width, i.height), (want.width, want.height));
    let mean = |i: &Image, bx: u32, by: u32, c: usize| {
        let (mut sum, mut n) = (0u32, 0);
        for y in by..(by + 8).min(i.height) {
            for x in bx..(bx + 8).min(i.width) {
                sum += i.rgba[((y * i.width + x) * 4) as usize + c] as u32;
                n += 1;
            }
        }
        sum as f32 / n as f32
    };
    let mut worst = (0.0, 0, 0);
    for by in (0..i.height).step_by(8) {
        for bx in (0..i.width).step_by(8) {
            for c in 0..3 {
                let d = (mean(i, bx, by, c) - mean(&want, bx, by, c)).abs();
                if d > worst.0 {
                    worst = (d, bx, by);
                }
            }
        }
    }
    if worst.0 > 10.0 {
        let out = std::env::temp_dir().join(format!("mote-{name}.png"));
        std::fs::write(&out, encode_png(i).unwrap()).unwrap();
        panic!("{name} differs from {} by {:.0} of 255 around {}, {}; now: {}", path.display(), worst.0, worst.1, worst.2, out.display());
    }
}

const FLAT: &str = r##"
[Node2D] Root
  [Sprite2D] Sheet
    texture = "two.png"
    hframes = 2
    frame = 1
    position = [40, 40]
    scale = [5, 5]
  [Sprite2D] Whole
    texture = "two.png"
    position = [110, 40]
    scale = [3, 3]
    rotation_degrees = 30
    flip_h = true
  [DrawShape2D] Star
    shape = "star"
    size = [60, 60]
    position = [180, 40]
    color = "#fc3"
    outline_width = 3
  [DrawShape2D] Card
    size = [70, 50]
    position = [260, 40]
    corner_radius = 12
    color = "#38f"
    color2 = "#83f"
  [Line2D] Line
    points = [[20, 90], [60, 130], [100, 90], [140, 130]]
    width = 8
    default_color = "#2de"
    end_color = "#a5f"
  [Polygon2D] Poly
    polygon = [[160, 90], [220, 85], [235, 120], [190, 105], [165, 130]]
    color = "#8c2"
  [Label2D] Text
    text = "Mote 123"
    font_size = 22
    outline_size = 2
    position = [270, 110]
  [Particles2D] Dust
    position = [160, 170]
    amount = 40
"##;

const SOLID: &str = r##"
[Node3D] Root
  [WorldEnvironment] Env
    environment = {"ssao_intensity": 0.6, "bloom_intensity": 0.3}
  [Camera3D] Cam
    position = [0, 1.8, 4.2]
    rotation_degrees = [-14, 0, 0]
    fov = 50
  [DirectionalLight3D] Sun
    rotation_degrees = [-45, -40, 0]
    shadow_enabled = true
  [MeshInstance3D] Floor
    mesh = "plane"
    size = [40, 1, 40]
    material = {"albedo": "#8a9a7a"}
  [MeshInstance3D] Box
    position = [-1.3, 0.5, 0]
    material = {"albedo": "#d2553a", "roughness": 0.5}
  [Model3D] Bot
    model = "robot.glb"
    rotation_degrees = [0, 180, 0]
    animation = "wave"
  [MeshInstance3D] Ball
    mesh = "sphere"
    position = [1.3, 0.5, 0]
    material = {"albedo": "#fc6", "metallic": 1, "roughness": 0.25}
"##;

#[test]
fn golden_images() {
    let mut g = game("", FLAT);
    g.steps(40);
    golden("flat", &g.draw());
    let mut g = game("", SOLID);
    g.steps(40);
    golden("solid", &g.draw());
    assert_eq!(g.problems(), Vec::<String>::new());

    let mut g = game("", "[Node2D] Root\n  [DrawShape2D] Bars\n    position = [160, 90]\n    size = [40, 180]\n    color = \"#fff\"\n");
    let rect = Vec4::new(80.0, 40.0, 160.0, 100.0);
    let radius = Vec4::splat(16.0);
    let quad = |q: Quad| DrawCmd::Quad(Box::new(q));
    let id = mote_core::glam::Affine2::IDENTITY;
    g.ui = vec![DrawList { layer: 10, cmds: vec![
        quad(Quad { rect: rect + Vec4::new(0.0, 8.0, 0.0, 0.0), radius, blur: 20.0, color: Vec4::new(0.0, 0.0, 0.0, 0.6), cut_out: Some(rect), ..Default::default() }),
        DrawCmd::BackdropBlur { transform: id, rect, radius, blur: 8.0 },
        quad(Quad { rect, radius, border: Vec4::splat(2.0), border_color: Vec4::ONE, color: Vec4::new(1.0, 1.0, 1.0, 0.15), ..Default::default() }),
        DrawCmd::PushClip { transform: id, rect: Vec4::new(100.0, 60.0, 60.0, 30.0), radius: Vec4::splat(15.0) },
        quad(Quad { rect: Vec4::new(90.0, 60.0, 120.0, 30.0), gradient: Some(Gradient { angle: 90.0, stops: vec![(0.0, Vec4::new(1.0, 0.0, 0.0, 1.0)), (1.0, Vec4::new(0.0, 0.0, 1.0, 1.0))], ..Default::default() }), ..Default::default() }),
        DrawCmd::PopClip,
    ] }];
    let i = g.draw();
    golden("ui", &i);
    // The bar is blurred behind the panel only.
    near(&i, 141, 20, [255; 3], 1);
    assert!((60..230).contains(&px(&i, 141, 120)[0]), "{:?}", px(&i, 141, 120));
}

/// Paths, clips of any shape, tilted planes, more gradients, inner shadows, groups with filters.
#[test]
fn drawn_shapes_and_groups() {
    let mut g = game("[render]\nclear_color = \"#808080\"", "[Node2D] Root\n");
    let quad = |q: Quad| DrawCmd::Quad(Box::new(q));
    let (white, red, blue) = (Vec4::ONE, Vec4::new(1.0, 0.0, 0.0, 1.0), Vec4::new(0.0, 0.0, 1.0, 1.0));
    let ring = |p: &[(f32, f32)]| (0..p.len()).map(|i| { let (a, b) = (p[i], p[(i + 1) % p.len()]); Vec4::new(a.0, a.1, b.0, b.1) }).collect::<Vec<_>>();
    let path = |s: Shape, color: Vec4| quad(Quad { rect: s.bounds(), color, shape: Some(Arc::new(s)), ..Default::default() });
    // A ring of two squares: a hole when even-odd.
    let mut two = ring(&[(10.0, 10.0), (70.0, 10.0), (70.0, 70.0), (10.0, 70.0)]);
    two.extend(ring(&[(30.0, 30.0), (50.0, 30.0), (50.0, 50.0), (30.0, 50.0)]));
    let circle: Vec<(f32, f32)> = (0..90).map(|i| { let a = i as f32 / 90.0 * std::f32::consts::TAU; (120.0 + 32.0 * a.cos(), 40.0 + 32.0 * a.sin()) }).collect();
    let line = |x: f32, flat: bool| Shape { lines: vec![Vec4::new(x, 20.0, x, 60.0)], stroke: 12.0, flat: vec![[flat; 2]], ..Default::default() };
    let stops = vec![(0.0, red), (0.5, red), (0.5, blue), (1.0, blue)];
    let grad = |x: f32, g: Gradient| quad(Quad { rect: Vec4::new(x, 100.0, 40.0, 40.0), color: Vec4::ZERO, gradient: Some(g), ..Default::default() });
    let group = |g: Group| DrawCmd::PushGroup(Box::new(g));
    let none = Group { opacity: 1.0, blur: 0.0, shadows: vec![], blend: Blend::Normal };
    g.ui = vec![DrawList { layer: 10, cmds: vec![
        path(Shape { lines: two, even_odd: true, ..Default::default() }, white),
        path(Shape { lines: ring(&circle), ..Default::default() }, white),
        path(line(170.0, true), white),
        path(line(190.0, false), white),
        // Only the triangle of this square, and only what is right of 230.
        DrawCmd::PushClip { transform: Affine2::IDENTITY, rect: Vec4::new(230.0, 0.0, 90.0, 90.0), radius: Vec4::ZERO },
        DrawCmd::PushShape { transform: Affine2::IDENTITY, shape: Arc::new(Shape { lines: ring(&[(210.0, 10.0), (270.0, 10.0), (210.0, 70.0)]), ..Default::default() }) },
        quad(Quad { rect: Vec4::new(210.0, 10.0, 60.0, 60.0), color: white, ..Default::default() }),
        DrawCmd::PopClip,
        DrawCmd::PopClip,
        // The right side leans away to half its height.
        DrawCmd::Project(Some(Box::new(Mat3::from_translation(Vec2::new(280.0, 40.0)) * Mat3::from_cols([1.0, 0.0, 0.025].into(), [0.0, 1.0, 0.0].into(), [0.0, 0.0, 1.0].into())))),
        quad(Quad { rect: Vec4::new(0.0, -30.0, 40.0, 60.0), color: white, ..Default::default() }),
        DrawCmd::Project(None),
        grad(10.0, Gradient { kind: GradientKind::Conic, angle: 0.0, stops: stops.clone(), ..Default::default() }),
        grad(60.0, Gradient { kind: GradientKind::Radial, stops: stops.clone(), center: Vec2::new(-20.0, 0.0), radius: Vec2::splat(20.0), ..Default::default() }),
        grad(110.0, Gradient { angle: 90.0, stops: stops.iter().map(|s| (s.0 / 4.0, s.1)).collect(), repeat: true, ..Default::default() }),
        quad(Quad { rect: Vec4::new(160.0, 100.0, 40.0, 40.0), color: red, blur: 8.0, cut_out: Some(Vec4::new(160.0, 100.0, 40.0, 40.0)), inset: Some(Vec4::ZERO), ..Default::default() }),
        quad(Quad { rect: Vec4::new(210.0, 100.0, 32.0, 16.0), tex: Tex::File("two.png".into()), filter: Some(Box::new([Vec4::Y, Vec4::X, Vec4::W * 0.5])), nearest: true, ..Default::default() }),
        // Two overlapping quads fade as one; the shadow is red and goes with them.
        group(Group { opacity: 0.5, shadows: vec![(Vec2::new(0.0, 30.0), 0.0, red)], ..none.clone() }),
        quad(Quad { rect: Vec4::new(250.0, 90.0, 20.0, 20.0), color: white, ..Default::default() }),
        quad(Quad { rect: Vec4::new(260.0, 90.0, 20.0, 20.0), color: white, ..Default::default() }),
        DrawCmd::PopGroup,
        group(Group { blend: Blend::Multiply, ..none.clone() }),
        quad(Quad { rect: Vec4::new(250.0, 150.0, 20.0, 20.0), color: Vec4::new(1.0, 0.5, 0.0, 1.0), ..Default::default() }),
        DrawCmd::PopGroup,
        group(Group { blend: Blend::Screen, ..none.clone() }),
        quad(Quad { rect: Vec4::new(280.0, 150.0, 20.0, 20.0), color: Vec4::new(1.0, 0.5, 0.0, 1.0), ..Default::default() }),
        DrawCmd::PopGroup,
        group(Group { blur: 4.0, ..none.clone() }),
        quad(Quad { rect: Vec4::new(290.0, 95.0, 20.0, 30.0), color: white, ..Default::default() }),
        DrawCmd::PopGroup,
    ] }];
    let i = g.draw();
    assert_eq!(g.problems(), Vec::<String>::new());
    golden("shapes", &i);
    const GREY: [i32; 3] = [128; 3];
    for (x, y, want) in [
        (20, 40, [255; 3]), (40, 40, GREY), (40, 20, [255; 3]), (5, 5, GREY),
        (120, 40, [255; 3]), (150, 40, [255; 3]), (145, 14, GREY), (97, 63, GREY), (120, 70, [255; 3]),
        // The flat end stops at the point, the round one goes on.
        (170, 40, [255; 3]), (170, 17, GREY), (190, 17, [255; 3]), (184, 14, GREY),
        (235, 20, [255; 3]), (222, 20, GREY), (262, 60, GREY),
        (282, 15, [255; 3]), (298, 40, [255; 3]), (298, 15, GREY),
        (40, 120, [255, 0, 0]), (20, 120, [0, 0, 255]), (65, 120, [255, 0, 0]), (75, 120, [0, 0, 255]), (95, 120, [0, 0, 255]),
        (112, 120, [255, 0, 0]), (117, 120, [0, 0, 255]), (122, 120, [255, 0, 0]), (127, 120, [0, 0, 255]),
        (215, 108, [0, 255, 128]), (235, 108, [255, 0, 128]),
        (255, 100, [192; 3]), (265, 100, [192; 3]), (265, 130, [192, 64, 64]),
        (260, 160, [128, 64, 0]), (290, 160, [255, 192, 128]),
    ] {
        near(&i, x, y, want, 2);
    }
    // The inner shadow is strong at the edge and gone in the middle; the blur is soft.
    assert!(px(&i, 161, 120)[0] > 170 && (px(&i, 180, 120)[0] - 128).abs() < 8, "{:?} {:?}", px(&i, 161, 120), px(&i, 180, 120));
    assert!((150..245).contains(&px(&i, 292, 110)[0]) && px(&i, 286, 110)[0] > 135, "{:?} {:?}", px(&i, 292, 110), px(&i, 286, 110));
}

/// Flat colors arrive exactly, half transparent white over black is mid grey as in a browser,
/// and unshaded 3D colors survive the way through linear light.
#[test]
fn colors_are_exact() {
    let mut g = game("[render]\nclear_color = \"#000000\"", "[Node2D] Root\n  [DrawShape2D] A\n    position = [80, 90]\n    size = [100, 100]\n    color = \"#3b82f6\"\n  [DrawShape2D] B\n    position = [240, 90]\n    size = [100, 100]\n    color = \"#ffffff80\"\n");
    let i = g.draw();
    near(&i, 80, 90, [0x3b, 0x82, 0xf6], 0);
    near(&i, 240, 90, [128; 3], 1);
    near(&i, 5, 5, [0; 3], 0);

    let mut g = game("", "[Node3D] Root\n  [WorldEnvironment] E\n    environment = {\"tonemap\": \"none\", \"background\": \"color\", \"background_color\": \"#336699\"}\n  [Camera3D] C\n    position = [0, 0, 3]\n  [MeshInstance3D] M\n    mesh = \"quad\"\n    material = {\"albedo\": \"#3b82f6\", \"unshaded\": true}\n");
    let i = g.draw();
    near(&i, 160, 90, [0x3b, 0x82, 0xf6], 1);
    near(&i, 5, 5, [0x33, 0x66, 0x99], 1);
    // The background keeps its look under every curve.
    for t in ["aces", "agx", "reinhard"] {
        let id = g.at("E");
        g.w.set(id, "environment", Value::from_json(&serde_json::json!({"tonemap": t, "background": "color", "background_color": "#336699"}))).unwrap();
        near(&g.draw(), 5, 5, [0x33, 0x66, 0x99], 2);
    }
}

#[test]
fn shadows_fall_where_they_should() {
    for (light, name) in [("DirectionalLight3D", "sun"), ("SpotLight3D", "spot"), ("OmniLight3D", "omni")] {
        let scene = format!("[Node3D] Root\n  [WorldEnvironment] E\n    environment = {{\"ambient_color\": \"#111\"}}\n  [Camera3D] C\n    position = [0, 6, 0]\n    rotation_degrees = [-90, 0, 0]\n  [{light}] L\n    position = [-3, 3, 0]\n    rotation_degrees = [-45, -90, 0]\n    light_energy = 3\n    shadow_enabled = true\n{}  [MeshInstance3D] F\n    mesh = \"plane\"\n    size = [30, 1, 30]\n  [MeshInstance3D] B\n    position = [0, 0.5, 0]\n", match light { "SpotLight3D" => "    spot_range = 20\n", "OmniLight3D" => "    omni_range = 20\n", _ => "" });
        let mut g = game("", &scene);
        let i = g.draw();
        // 15.6 pixels per metre on the ground: the shadow of the box covers x = 0.5 to 1.5.
        let (lit, shade) = (brightness(&i, 160, 140), brightness(&i, 175, 90));
        assert!(shade * 2 < lit, "{name}: {shade} in the shadow, {lit} outside");
        // No spots on lit ground, and none on the lit side of the box.
        let ground = if name == "spot" { 200..260 } else { 60..260 };
        for x in ground {
            let (a, b) = (brightness(&i, x, 40), brightness(&i, x + 1, 40));
            assert!((a - b).abs() < 24, "{name}: ground flickers at {x}: {a} and {b}");
        }
    }
}

/// Every light has a shadow of its own; when there are more lights than shadow maps, the nearest
/// ones keep theirs.
#[test]
fn many_lights_cast_shadows_at_once() {
    let lamp = |name: &str, x: f32, color: &str| format!("  [OmniLight3D] {name}\n    position = [{x}, 2, 0]\n    light_color = \"{color}\"\n    light_energy = 3\n    omni_range = 12\n    shadow_enabled = true\n");
    let mut scene = String::from("[Node3D] Root\n  [WorldEnvironment] E\n    environment = {\"ambient_color\": \"#111\", \"tonemap\": \"none\"}\n  [Camera3D] C\n    position = [0, 6, 0]\n    rotation_degrees = [-90, 0, 0]\n  [MeshInstance3D] F\n    mesh = \"plane\"\n    size = [60, 1, 60]\n  [MeshInstance3D] B\n    position = [0, 0.5, 0]\n");
    scene += &(lamp("Red", -3.0, "#ff0000") + &lamp("Blue", 3.0, "#0000ff"));
    // Farther from the camera than the two above, and in view with their reach.
    for i in 0..12 {
        scene += &lamp(&format!("Far{i}"), 14.0 + i as f32 * 0.01, "#003300");
    }
    let mut g = game("", &scene);
    let i = g.draw();
    let maps = g.r.stats().shadow_maps;
    assert!(maps > 48 && maps <= 64, "{maps}");
    let (left, right, open) = (px(&i, 145, 90), px(&i, 175, 90), px(&i, 160, 140));
    assert!(open[0] > 100 && open[2] > 100, "{open:?}");
    assert!(right[0] * 2 < open[0] && right[2] > 100, "red is blocked on the right: {right:?}");
    assert!(left[2] * 2 < open[2] && left[0] > 100, "blue is blocked on the left: {left:?}");
}

/// Lamps left and right of a wall that is not drawn; the picture is taken from above.
fn kept_lamps(more: &str) -> Game {
    let lamp = |name: &str, x: f32, color: &str| format!("  [OmniLight3D] {name}\n    position = [{x}, 1, 0]\n    light_color = \"{color}\"\n    light_energy = 3\n    omni_range = 8\n    shadow_enabled = true\n    shadow_kept = true\n");
    game("", &format!("[Node3D] Root\n  [WorldEnvironment] E\n    environment = {{\"background\": \"color\", \"background_color\": \"#000\", \"ambient_color\": \"#000\", \"tonemap\": \"none\"}}\n  [Camera3D] C\n    position = [0, 9, 0]\n    rotation_degrees = [-90, 0, 0]\n{}{}  [MeshInstance3D] F\n    mesh = \"plane\"\n    size = [30, 1, 30]\n{more}", lamp("Red", -2.0, "#f00"), lamp("Blue", 2.0, "#00f")))
}
const UNSEEN_WALL: &str = "  [MeshInstance3D] Wall\n    size = [0.2, 3, 20]\n    position = [0, 1.5, 0]\n    lamp_shadow_only = true\n";

#[test]
fn kept_shadows_stop_lamps_and_are_drawn_once() {
    let open = kept_lamps("").draw();
    assert!(px(&open, 120, 90)[2] > 20, "without a wall blue reaches the red side: {:?}", px(&open, 120, 90));

    let mut g = kept_lamps(UNSEEN_WALL);
    let i = g.draw();
    assert_eq!(g.r.stats().shadow_maps, 12);
    let (left, right) = (px(&i, 120, 90), px(&i, 200, 90));
    assert!(left[0] > 60 && left[2] < 4, "{left:?}");
    assert!(right[2] > 60 && right[0] < 4, "{right:?}");
    // The wall itself is not in the picture: next to its foot the ground is lit, not hidden.
    assert!(px(&i, 156, 90)[0] > 30, "{:?}", px(&i, 156, 90));
    g.draw();
    assert_eq!(g.r.stats().shadow_maps, 0, "nothing has changed");

    // It is gone: the light comes over again.
    let wall = g.at("Wall");
    g.w.set(wall, "position", Vec3::new(0.0, 1.5, 100.0).into()).unwrap();
    g.steps(30);
    let i = g.draw();
    assert_eq!(g.r.stats().shadow_maps, 12);
    assert!(px(&i, 120, 90)[2] > 20, "{:?}", px(&i, 120, 90));

    // A lamp that is carried takes its maps along.
    let red = g.at("Red");
    g.w.set(red, "position", Vec3::new(-2.3, 1.0, 0.0).into()).unwrap();
    g.steps(1);
    g.draw();
    assert_eq!(g.r.stats().shadow_maps, 6);
}

#[test]
fn the_sun_shines_through_what_only_stops_lamps() {
    let scene = |only: bool| format!("[Node3D] Root\n  [WorldEnvironment] E\n    environment = {{\"background\": \"color\", \"background_color\": \"#000\", \"ambient_color\": \"#000\", \"tonemap\": \"none\"}}\n  [Camera3D] C\n    position = [0, 9, 0]\n    rotation_degrees = [-90, 0, 0]\n  [DirectionalLight3D] S\n    rotation_degrees = [-90, 0, 0]\n    shadow_enabled = true\n  [MeshInstance3D] F\n    mesh = \"plane\"\n    size = [30, 1, 30]\n  [MeshInstance3D] Roof\n    size = [4, 0.1, 4]\n    position = [0, 20, 0]\n    lamp_shadow_only = {only}\n");
    assert!(brightness(&game("", &scene(true)).draw(), 160, 90) > 100);
    assert!(brightness(&game("", &scene(false)).draw(), 160, 90) < 20);
}

/// `light_size` calms what is close to a lamp and leaves the rest as it is.
#[test]
fn lamps_have_a_size() {
    let picture = |size: f32| {
        game("", &format!("[Node3D] Root\n  [WorldEnvironment] E\n    environment = {{\"ambient_color\": \"#000\", \"tonemap\": \"none\"}}\n  [Camera3D] C\n    position = [0, 6, 0]\n    rotation_degrees = [-90, 0, 0]\n  [MeshInstance3D] F\n    mesh = \"plane\"\n    size = [60, 1, 60]\n  [OmniLight3D] L\n    position = [0, 0.5, 0]\n    light_energy = 0.3\n    light_size = {size}\n")).draw()
    };
    let (point, lamp) = (picture(0.1), picture(1.5));
    assert!(px(&point, 160, 90)[0] > px(&lamp, 160, 90)[0] + 30, "calmer under the lamp: {:?} {:?}", px(&point, 160, 90), px(&lamp, 160, 90));
    assert_eq!(px(&point, 235, 90), px(&lamp, 235, 90), "the same farther away");
    assert!(px(&lamp, 235, 90)[0] > 5, "lit there: {:?}", px(&lamp, 235, 90));
}

/// `lamp_limit` levels off strong lamplight on one material, not weak light, nor what has no limit.
#[test]
fn lamplight_can_be_limited() {
    let picture = |energy: f32, limit: f32| {
        let i = game("", &format!("[Node3D] Root\n  [WorldEnvironment] E\n    environment = {{\"ambient_color\": \"#000\", \"tonemap\": \"none\"}}\n  [Camera3D] C\n    position = [0, 6, 0]\n    rotation_degrees = [-90, 0, 0]\n  [MeshInstance3D] F\n    mesh = \"plane\"\n    size = [60, 1, 60]\n    material = {{\"albedo\": \"#444\", \"lamp_limit\": {limit}}}\n  [OmniLight3D] L\n    position = [0, 2, 0]\n    omni_range = 20\n    light_energy = {energy}\n")).draw();
        px(&i, 160, 90)[0]
    };
    assert_eq!(picture(1.0, 2.0), picture(1.0, 0.0), "weak light stays");
    assert!(picture(8.0, 2.0) + 30 < picture(8.0, 0.0), "strong light is calmer: {} {}", picture(8.0, 2.0), picture(8.0, 0.0));
    assert!(picture(8.0, 2.0) >= picture(3.0, 2.0) && picture(3.0, 2.0) > picture(1.0, 2.0), "more light is never darker");
}

/// A dark room 320 x 180 with a white floor and one light.
fn dark(light: &str, rest: &str) -> Game {
    game("", &format!("[Node2D] Root\n  [CanvasModulate] Night\n    color = \"#000\"\n  [DrawShape2D] Floor\n    position = [160, 90]\n    size = [320, 180]\n  [{light}] Lamp\n    shadow_enabled = true\n{rest}"))
}

#[test]
fn walls_stop_2d_light() {
    let lamp = "    position = [60, 90]\n    radius = 400\n";
    let tiles = "    tile_set = {\"tile_size\": [20, 20], \"tiles\": {\"wall\": {\"color\": \"#fff\", \"solid\": true}, \"glass\": {\"color\": \"#fff\", \"solid\": true, \"occluder\": false}, \"up\": {\"color\": \"#fff\", \"slope\": \"up_right\"}}, \"legend\": {\"#\": \"wall\", \"g\": \"glass\", \"/\": \"up\"}}\n";
    for (what, wall) in [
        ("tiles", format!("  [TileMapLayer] Map\n{tiles}    origin = [7, 0]\n    rows = [\"#\", \"#\", \"#\", \"#\", \"#\", \"#\", \"#\", \"#\", \"#\"]\n")),
        ("polygon", "  [LightOccluder2D] O\n    position = [140, 0]\n    polygon = [[0, 0], [0, 180], [20, 180], [20, 0]]\n".into()),
        ("line", "  [LightOccluder2D] O\n    position = [150, 0]\n    closed = false\n    polygon = [[0, 0], [0, 180]]\n".into()),
    ] {
        let mut g = dark("PointLight2D", &format!("{lamp}{wall}"));
        let i = g.draw();
        assert!(brightness(&i, 100, 90) > 400, "{what}: in front {}", brightness(&i, 100, 90));
        for (x, y) in [(170, 90), (200, 20), (300, 170)] {
            assert_eq!(brightness(&i, x, y), 0, "{what}: behind at {x}, {y}");
        }
        if what != "line" {
            let face = [141, 146, 152].map(|x| brightness(&i, x, 90));
            assert!(face[0] > 300 && face[0] > face[1] && face[1] > face[2] && face[2] > 20, "{what}: the lit side shows and fades: {face:?}");
        }
        let id = g.at("Lamp");
        g.w.set(id, "shadow_color", "#ff0000".into()).unwrap();
        let p = px(&g.draw(), 200, 90);
        assert!(p[0] > 50 && p[1] == 0, "{what}: {p:?}");
        g.w.set(id, "shadow_item_cull_mask", 2.into()).unwrap();
        assert!(px(&g.draw(), 200, 90)[1] > 50, "{what}: other light layer");
        // Held into the wall, the lamp shines from its near side.
        if what == "tiles" {
            g.w.set(id, "shadow_item_cull_mask", 1.into()).unwrap();
            g.w.set(id, "position", Vec2::new(145.0, 90.0).into()).unwrap();
            let i = g.draw();
            assert!(px(&i, 120, 90)[1] > 200 && px(&i, 190, 90)[1] == 0);
        }
    }
    // Glass lets light through, a slope does not, and light passes above it.
    let mut g = dark("PointLight2D", &format!("{lamp}  [TileMapLayer] Map\n{tiles}    origin = [7, 0]\n    rows = [\"\", \"g\", \"g\", \"\", \"\", \"/\", \"#\", \"#\", \"#\"]\n"));
    let i = g.draw();
    assert!(brightness(&i, 220, 30) > 200 && brightness(&i, 220, 80) > 200);
    assert_eq!(brightness(&i, 220, 160), 0);
    assert_eq!(g.problems(), Vec::<String>::new());
}

#[test]
fn sun_shadows_2d() {
    let mut g = dark("DirectionalLight2D", "    rotation_degrees = 45\n  [LightOccluder2D] O\n    position = [160, 60]\n    polygon = [[-20, -10], [20, -10], [20, 10], [-20, 10]]\n  [LightOccluder2D] Above\n    position = [250, -100]\n    polygon = [[-10, -10], [10, -10], [10, 10], [-10, 10]]\n");
    let i = g.draw();
    // Light goes down and left.
    near(&i, 200, 20, [255; 3], 1);
    near(&i, 160, 120, [255; 3], 1);
    near(&i, 100, 120, [0; 3], 0);
    near(&i, 90, 60, [0; 3], 0);
}

/// The edge of a shadow moves evenly with the light, by less than a pixel, and is soft.
#[test]
fn shadow_edges_2d_are_smooth() {
    let mut g = dark("PointLight2D", "    radius = 1000\n    falloff = 0.1\n  [LightOccluder2D] O\n    position = [100, 0]\n    closed = false\n    polygon = [[0, 90], [0, 180]]\n");
    let id = g.at("Lamp");
    let mut last = None;
    for step in 0..40 {
        g.w.set(id, "position", Vec2::new(20.0, 60.0 + step as f32 * 0.25).into()).unwrap();
        let i = g.draw();
        let column: Vec<i32> = (0..180).map(|y| brightness(&i, 260, y)).collect();
        assert!(column.windows(2).filter(|w| (w[0] - w[1]).abs() > 150).count() == 0, "a hard edge");
        let lit = column.iter().sum::<i32>() as f32 / column[0] as f32;
        if let Some(l) = last {
            // 0.25 up here is 0.5 down there.
            let moved: f32 = l - lit;
            assert!((moved - 0.5).abs() < 0.2, "step {step}: {moved}");
        }
        last = Some(lit);
    }
}

#[test]
fn picking_and_visible_nodes() {
    let mut g = game("[render]\nmsaa = 1", SOLID);
    g.draw();
    let list = g.r.visible().unwrap();
    let floor = g.at("Floor");
    let ball = g.at("Ball");
    assert_eq!(list[0].node, floor);
    let b = list.iter().find(|v| v.node == ball).unwrap();
    let center = Vec2::new(b.rect.x + b.rect.z / 2.0, b.rect.y + b.rect.w / 2.0);
    assert_eq!(g.r.pick(center.x, center.y).unwrap(), Some(ball));
    assert_eq!(g.r.pick(2.0, 2.0).unwrap(), None, "sky");
    assert_eq!(g.r.pick(-5.0, 900.0).unwrap(), None);
    let share: f32 = list.iter().map(|v| v.share).sum();
    assert!(share > 0.4 && share <= 1.0, "{share}");
    // A sprite covers the ball; a hidden one does not. Interfaces belong to their layer node.
    let root = g.w.scene_root();
    for (name, hide) in [("Cover", false), ("Ghost", true)] {
        let id = g.w.create("DrawShape2D", name, root).unwrap();
        g.w.set(id, "position", center.into()).unwrap();
        g.w.set(id, "visible", (!hide).into()).unwrap();
    }
    let ui = g.w.create("UILayer", "Menu", root).unwrap();
    g.ui = vec![DrawList { layer: 10, cmds: vec![DrawCmd::Quad(Box::new(Quad { rect: Vec4::new(0.0, 0.0, 20.0, 20.0), ..Default::default() }))] }];
    g.draw();
    let cover = g.at("Cover");
    assert_eq!(g.r.pick(center.x, center.y).unwrap(), Some(cover));
    assert_eq!(g.r.pick(2.0, 2.0).unwrap(), Some(ui));
    let v = g.r.visible().unwrap().into_iter().find(|v| v.node == ui).unwrap();
    assert_eq!((v.rect, v.pixels), (Vec4::new(0.0, 0.0, 20.0, 20.0), 400));
}

#[test]
fn project_shaders_report_errors_and_reload() {
    const GOOD: &str = "fn fragment(in: FragmentIn, color: vec4<f32>) -> vec4<f32> {\n    return vec4<f32>(params.a_tint.rgb * params.b_power, 1.0);\n}\n";
    let mut g = game("", "[Node2D] Root\n  [DrawShape2D] A\n    position = [160, 90]\n    size = [100, 100]\n");
    let put = |g: &mut Game, text: &str| {
        g.files.0.borrow_mut().insert("s.wgsl".into(), text.as_bytes().into());
        g.r.invalidate("s.wgsl");
    };
    let id = g.at("A");
    put(&mut g, GOOD);
    g.w.set(id, "shader", Value::from_json(&serde_json::json!({"shader": "s.wgsl", "params": {"b_power": 0.5, "a_tint": "#ff0000"}}))).unwrap();
    near(&g.draw(), 160, 90, [128, 0, 0], 1);
    // The broken version is reported once, with its line, and the working one stays.
    put(&mut g, "fn fragment(in: FragmentIn, color: vec4<f32>) -> vec4<f32> {\n    let x = 1.0;\n    return vec4<f32>(x, y, 0.0, 1.0);\n}\n");
    near(&g.draw(), 160, 90, [128, 0, 0], 1);
    g.draw();
    let p = g.problems();
    assert!(p.len() == 1 && p[0].starts_with("s.wgsl:3:") && p[0].contains('y'), "{p:?}");
    put(&mut g, "fn fragment(in: FragmentIn, color: vec4<f32>) -> vec4<f32> {\n    return vec4<f32>(1.0);\n}\nfn other() -> f32 { return vec2<f32>(1.0); }");
    g.draw();
    let p = g.problems();
    assert!(p.len() == 1 && p[0].starts_with("s.wgsl:4:"), "{p:?}");
    put(&mut g, "fn frag() {}");
    g.draw();
    assert!(g.problems()[0].contains("missing `fn fragment(in: FragmentIn"));
    put(&mut g, &GOOD.replace("params.b_power", "2.0 * params.b_power"));
    near(&g.draw(), 160, 90, [255, 0, 0], 1);
    assert_eq!(g.problems(), Vec::<String>::new());
}

#[test]
fn surface_shaders_and_displacement() {
    let mut g = game("", "[Node3D] Root\n  [WorldEnvironment] E\n    environment = {\"tonemap\": \"none\"}\n  [Camera3D] C\n    position = [0, 0, 3]\n  [MeshInstance3D] M\n    mesh = \"quad\"\n    material = {\"unshaded\": true, \"shader\": \"m.wgsl\", \"params\": {\"color\": \"#00ff00\"}}\n");
    g.files.0.borrow_mut().insert("m.wgsl".into(), b"fn surface(in: SurfaceIn, base: Surface) -> Surface {\n    var s = base;\n    s.albedo = params.color.rgb;\n    return s;\n}\nfn displace(position: vec3<f32>, normal: vec3<f32>, uv: vec2<f32>, time: f32) -> vec3<f32> {\n    return position + vec3<f32>(1.0, 0.0, 0.0);\n}\n"[..].into());
    let i = g.draw();
    assert_eq!(g.problems(), Vec::<String>::new());
    assert!(px(&i, 150, 90)[1] < 230, "moved away from the middle");
    near(&i, 199, 90, [0, 255, 0], 1);
}

/// The shaders of a project may ask for the shadow of the sun, also while the ids for picking are drawn.
#[test]
fn a_shader_that_reads_the_sun_can_be_picked() {
    let mut g = game("", "[Node3D] Root\n  [DirectionalLight3D] Sun\n    shadow_enabled = true\n  [Camera3D] C\n    position = [0, 0, 3]\n  [MeshInstance3D] M\n    mesh = \"quad\"\n    material = {\"transparency\": \"blend\", \"shader\": \"m.wgsl\"}\n");
    g.files.0.borrow_mut().insert("m.wgsl".into(), b"fn surface(in: SurfaceIn, base: Surface) -> Surface {\n    var s = base;\n    s.albedo = vec3<f32>(sun_shadow(in.world_position, vec3<f32>(0.0, 1.0, 0.0), in.depth));\n    return s;\n}\n"[..].into());
    g.draw();
    assert_eq!(g.problems(), Vec::<String>::new());
    let quad = g.at("M");
    assert_eq!(g.r.pick(160.0, 90.0).unwrap(), Some(quad));
}

/// In a window somebody plays in, a shader that nobody prepared must not hold up the picture.
#[test]
fn pipelines_can_be_made_beside_the_game() {
    let mut g = game("", "[Node3D] Root\n  [WorldEnvironment] E\n    environment = {\"tonemap\": \"none\"}\n  [Camera3D] C\n    position = [0, 0, 3]\n  [MeshInstance3D] M\n    mesh = \"quad\"\n    material = {\"unshaded\": true, \"shader\": \"m.wgsl\"}\n");
    g.files.0.borrow_mut().insert("m.wgsl".into(), b"fn surface(in: SurfaceIn, base: Surface) -> Surface {\n    var s = base;\n    s.albedo = vec3<f32>(0.0, 1.0, 0.0);\n    return s;\n}\n"[..].into());
    g.r.set_background(true);
    // Plain until it is there.
    near(&g.draw(), 160, 90, [255, 255, 255], 1);
    let mut i = g.draw();
    for _ in 0..1000 {
        if g.r.pipelines_waiting() == 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        i = g.draw();
    }
    assert_eq!(g.r.pipelines_waiting(), 0);
    near(&i, 160, 90, [0, 255, 0], 1);
    assert_eq!(g.problems(), Vec::<String>::new());
}

/// A blended surface knows how far away the solid thing behind it is, also at an angle, without
/// ambient occlusion and with it, and far from the middle of the world.
#[test]
fn shaders_see_the_depth_behind_them() {
    let scene = |ssao: f32, x: f32, turn: f32| {
        format!(
            r##"[Node3D] Root
  [WorldEnvironment] E
    environment = {{ "tonemap": "none", "ssao_intensity": {ssao} }}
  [Node3D] Far
    position = [{x}, 0, 0]
    [Node3D] Turn
      rotation_degrees = [{turn}, 0, 0]
      [Camera3D] C
        position = [0, 0, 5]
    [MeshInstance3D] Deep
      mesh = "quad"
      size = [40, 40, 1]
      position = [0, 0, -2]
    [MeshInstance3D] Shallow
      mesh = "quad"
      size = [1, 40, 1]
      position = [-1.5, 0, -0.5]
    [MeshInstance3D] Water
      mesh = "quad"
      size = [6, 6, 1]
      material = {{ "unshaded": true, "transparency": "blend", "albedo": "#ffffff80", "shader": "depth.wgsl" }}
"##
        )
    };
    let linear = |v: i32| { let c = v as f32 / 255.0; if c < 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) } };
    for (ssao, x, turn) in [(0.0, 0.0, 0.0), (0.8, 0.0, 0.0), (0.0, 20480.0, 0.0), (0.0, 0.0, -40.0)] {
        let mut g = game("", &scene(ssao, x, turn));
        g.files.0.borrow_mut().insert("depth.wgsl".into(), b"fn surface(in: SurfaceIn, base: Surface) -> Surface {\n    var s = base;\n    s.alpha = 1.0;\n    s.albedo = vec3<f32>(distance_behind(in) / 4.0, scene_depth(in.screen_uv) / 10.0, 0.0);\n    return s;\n}\n"[..].into());
        let i = g.draw();
        assert_eq!(g.problems(), Vec::<String>::new());
        let c = px(&i, 160, 90);
        let straight = (turn.to_radians()).cos();
        near_f(linear(c[0]) * 4.0, 2.0 / straight, 0.04);
        near_f(linear(c[1]) * 10.0, 5.0 + 2.0 / straight, 0.1);
        if turn == 0.0 {
            near_f(linear(px(&i, 160 - 32, 90)[0]) * 4.0, 0.5, 0.1);
        }
    }
}
/// Still water shows the wall behind it upside down, with smooth edges and without.
#[test]
fn still_water_mirrors_what_stands_behind_it() {
    let scene = |wall: bool| {
        format!(
            r##"[Node3D] Root
  [WorldEnvironment] E
    environment = {{ "tonemap": "none", "background": "color", "background_color": "#000000", "ambient_energy": 0 }}
  [Camera3D] C
    position = [0, 2, 5]
    rotation_degrees = [-15, 0, 0]
  [MeshInstance3D] Wall
    visible = {wall}
    mesh = "quad"
    size = [4, 2, 1]
    position = [0, 1, -3]
    material = {{ "unshaded": true, "albedo": "#ff0000" }}
  [MeshInstance3D] Bed
    mesh = "plane"
    size = [20, 20, 20]
    position = [0, -1, 0]
    material = {{ "unshaded": true, "albedo": "#000000" }}
  [MeshInstance3D] Water
    mesh = "plane"
    size = [20, 20, 20]
    material = {{ "albedo": "#000000", "roughness": 0.05, "transparency": "blend", "shader": "water.wgsl" }}
"##
        )
    };
    for toml in ["[render]\nmsaa = 1\n", "[render]\nmsaa = 4\n"] {
        let red = |wall: bool| {
            let mut g = game(toml, &scene(wall));
            g.files.0.borrow_mut().insert("water.wgsl".into(), b"fn surface(in: SurfaceIn, base: Surface) -> Surface {\n    var s = base;\n    s.mirror = 0.5;\n    return s;\n}\n"[..].into());
            let i = g.draw();
            assert_eq!(g.problems(), Vec::<String>::new());
            // At (0, 0, -2) one sees 0.4 m up the wall; at (4, 0, -2) nothing stands behind.
            let at = |x: f32| {
                let (y, z) = (-2.0f32, -7.0f32);
                let (s, c) = 15f32.to_radians().sin_cos();
                let (up, away) = (y * c - z * s, -(y * s + z * c));
                let f = 90.0 / 37.5f32.to_radians().tan();
                px(&i, (160.0 + x / away * f) as u32, (90.0 - up / away * f) as u32)
            };
            (at(0.0), at(4.0))
        };
        let (mirrored, beside) = red(true);
        assert!(mirrored[0] > 150 && mirrored[1] < 20, "{toml}: {mirrored:?}");
        assert!(beside[0] < 20, "{toml}: {beside:?}");
        assert!(red(false).0[0] < 20, "{toml}");
    }
}
fn near_f(got: f32, want: f32, tolerance: f32) {
    assert!((got - want).abs() <= tolerance, "{got}, expected {want}");
}

#[test]
fn things_sit_in_a_hand() {
    let mut g = game("", "[Node3D] Root\n  [WorldEnvironment] E\n    environment = {\"tonemap\": \"none\"}\n  [Camera3D] C\n    position = [0, 1, 3]\n  [Model3D] Bot\n    model = \"robot.glb\"\n    animation = \"wave\"\n    [BoneAttachment3D] Hand\n      bone_name = \"ForearmR\"\n      [MeshInstance3D] Ball\n        mesh = \"sphere\"\n        size = [0.2, 0.2, 0.2]\n        position = [0, -0.35, 0]\n        material = {\"albedo\": \"#ff00ff\", \"unshaded\": true}\n");
    let ball = |i: &Image| {
        let at: Vec<(u32, u32)> = (0..i.width * i.height).map(|p| (p % i.width, p / i.width)).filter(|(x, y)| px(i, *x, *y) == [255, 0, 255]).collect();
        assert!(at.len() > 20, "{}", at.len());
        let n = at.len() as f32;
        Vec2::new(at.iter().map(|p| p.0 as f32).sum::<f32>() / n, at.iter().map(|p| p.1 as f32).sum::<f32>() / n)
    };
    let mut seen = vec![];
    for _ in 0..4 {
        g.steps(9);
        // Where the simulation says it is.
        let id = g.at("Bot/Hand/Ball");
        let p = g.w.xform3(id).w_axis;
        let k = 90.0 / 37.5f32.to_radians().tan() / (3.0 - p.z);
        let want = Vec2::new(160.0 + p.x * k, 90.0 - (p.y - 1.0) * k);
        let got = ball(&g.draw());
        assert!(got.distance(want) < 2.0, "{got} but {want}");
        // Between ticks it moves with the arm.
        let early = ball(&g.draw_with(&View { alpha: 0.0, ..Default::default() }));
        assert!(early.distance(got) < 6.0);
        seen.push(got);
    }
    assert!(seen.windows(2).any(|p| p[0].distance(p[1]) > 3.0), "{seen:?}");
}

/// A crowd of robots looks like robots placed one by one, each with its own thing in its hand.
/// Behind the menu of a paused game nothing is drawn anew, and yet all is there.
#[test]
fn a_paused_picture_is_kept_behind_a_menu() {
    let ball = |x: f32, color: &str| format!("  [MeshInstance3D] B{color}\n    mesh = \"box\"\n    position = [{x}, 0, 0]\n    material = {{\"albedo\": \"#{color}\", \"unshaded\": true}}\n");
    let mut g = game("", &format!("[Node3D] Root\n  [Camera3D] C\n    position = [0, 0, 5]\n{}", ball(0.0, "ff0000")));
    let first = g.draw();
    let b = g.at("Bff0000");
    let away = |x: f32| mote_core::Value::from(mote_core::glam::Vec3::new(x, 0.0, 0.0));
    g.w.set(b, "position", away(90.0)).unwrap();
    g.w.paused = true;
    assert!(g.draw().rgba != first.rgba, "paused alone it is drawn");
    g.w.set(b, "position", away(0.0)).unwrap();
    g.w.display.still = true;
    let gone = g.draw();
    assert!(gone.rgba != first.rgba && g.r.kept_still(), "kept as it was");
    // Now and then it is drawn all the same, and at once for another view.
    (0..30).for_each(|_| drop(g.draw()));
    assert!(g.draw().rgba == first.rgba);
    let c = g.at("C");
    g.w.set(c, "position", mote_core::glam::Vec3::new(0.0, 1.0, 5.0).into()).unwrap();
    let above = g.draw();
    assert!(above.rgba != first.rgba && !g.r.kept_still());
    // It goes on.
    g.w.paused = false;
    g.draw();
    assert!(!g.r.kept_still());
}

#[test]
fn a_crowd_of_models_looks_like_single_ones() {
    let head = "[Node3D] Root\n  [WorldEnvironment] E\n    environment = {\"tonemap\": \"none\"}\n  [DirectionalLight3D] S\n    rotation_degrees = [-40, 20, 0]\n  [Camera3D] C\n    position = [0, 1, 5]\n";
    let ball = "        mesh = \"sphere\"\n        size = [0.2, 0.2, 0.2]\n        position = [0, -0.35, 0]\n        material = {\"albedo\": \"#ff00ff\", \"unshaded\": true}\n";
    let one = |name: &str, x: f32, held: &str| format!("  [Model3D] {name}\n    model = \"robot.glb\"\n    animation = \"wave\"\n    position = [{x}, 0, 0]\n    [BoneAttachment3D] Hand\n      bone_name = \"ForearmR\"\n{held}");
    let mut single = game("", &format!("{head}{}{}", one("A", -1.0, &format!("      [MeshInstance3D] Ball\n{ball}")), one("B", 1.0, "")));
    let mut crowd = game("", &format!("{head}  [CrowdInstance3D] Robots\n    model = \"robot.glb\"\n    moves = {{\"2\": \"wave\", \"0\": \"idle\"}}\n    blend_time = 0\n    model_turn = 180\n    [BoneAttachment3D] Hand\n      bone_name = \"ForearmR\"\n      [CrowdInstance3D] Balls\n        look = 2\n{ball}"));
    let vec = |x: f32| mote_core::Value::from(mote_core::glam::Vec3::new(x, 0.0, 0.0));
    let ids: Vec<_> = [-1.0, 1.0].map(|x| crowd.w.call_global("crowd.add", &[vec(x)]).unwrap()).into();
    crowd.steps(1);
    for (id, look) in ids.iter().zip([3, 1]) {
        crowd.w.call_global("crowd.set_look", &[id.clone(), look.into(), "#ffffff".into(), 2.into()]).unwrap();
    }
    // The wave begins with the next tick for both.
    crowd.steps(25);
    single.steps(26);
    let (a, b) = (single.draw(), crowd.draw());
    assert!(crowd.problems().is_empty());
    let differ = a.rgba.chunks(4).zip(b.rgba.chunks(4)).filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 40)).count();
    let pink = |i: &Image| i.rgba.chunks(4).filter(|p| p[0] > 200 && p[1] < 60 && p[2] > 200).count();
    assert!(pink(&a) > 5 && pink(&a).abs_diff(pink(&b)) < 4, "{} {}", pink(&a), pink(&b));
    assert!(differ < 150, "{differ} pixels differ");
    // The version for far away moves with the same joints.
    let robots = crowd.at("Robots");
    crowd.w.set(robots, "far_pixels", 4096.into()).unwrap();
    crowd.w.set(robots, "far_model", "robot.glb".into()).unwrap();
    assert!(crowd.draw().rgba == b.rgba);
    // So does the one for close by.
    crowd.w.set(robots, "close_model", "robot.glb".into()).unwrap();
    crowd.w.set(robots, "close_pixels", 1.into()).unwrap();
    assert!(crowd.draw().rgba == b.rgba);
    assert!(crowd.problems().is_empty());
    // And the one for a face near the lens, also for one that has no shapes to move.
    crowd.w.set(robots, "portrait_model", "robot.glb".into()).unwrap();
    crowd.w.set(robots, "portrait_pixels", 1.into()).unwrap();
    crowd.w.call_global("crowd.feel", &[ids[0].clone(), "glad".into()]).unwrap();
    assert!(crowd.draw().rgba == b.rgba);
    assert!(crowd.problems().is_empty());
    crowd.w.set(robots, "portrait_model", "".into()).unwrap();
    // A file that is not there is told, and the usual model stays.
    crowd.w.set(robots, "close_model", "other.glb".into()).unwrap();
    crowd.draw();
    assert!(!crowd.problems().is_empty());
}

/// A roof opens over what the camera should see, only there, and keeps its shadow.
#[test]
fn a_roof_opens_over_what_should_stay_in_sight() {
    let scene = |view: &str| format!("[Node3D] Root\n  [WorldEnvironment] E\n    environment = {{\"tonemap\": \"none\", \"ambient_energy\": 0.2}}\n  [DirectionalLight3D] S\n    rotation_degrees = [-90, 0, 0]\n    shadow_enabled = true\n  [Camera3D] C\n    position = [0, 10, 0]\n    rotation_degrees = [-90, 0, 0]\n{view}  [MeshInstance3D] Roof\n    mesh = \"box\"\n    size = [30, 0.1, 30]\n    position = [0, 4, 0]\n    material = {{\"albedo\": \"#ff0000\", \"unshaded\": true, \"shader\": \"roof.wgsl\", \"transparency\": \"mask\", \"alpha_cutoff\": 0.5}}\n  [MeshInstance3D] Floor\n    mesh = \"box\"\n    size = [60, 0.1, 60]\n    material = {{\"albedo\": \"#00ff00\"}}\n");
    for view in ["    fov = 60\n", "    projection = \"orthogonal\"\n    size = 11.5\n"] {
        let mut g = game("", &scene(view));
        g.files.0.borrow_mut().insert("roof.wgsl".into(), b"fn surface(in: SurfaceIn, base: Surface) -> Surface { var s = base; s.alpha = 1.0 - revealed(in.world_position); return s; }"[..].into());
        g.steps(1);
        let red = |i: &Image, x: u32| { let p = px(i, x, 90); p[0] > 200 && p[1] < 60 };
        let i = g.draw();
        assert!([60, 160, 220].iter().all(|x| red(&i, *x)), "closed");
        let c = g.at("C");
        g.w.set(c, "reveal", Value::from(vec![Value::from(vec![3.0f32.into(), 0.5f32.into(), 0.0f32.into(), 1.5f32.into()])])).unwrap();
        let i = g.draw();
        // 3 m to the right are 3 / 11 of the height of the picture.
        assert!(red(&i, 60) && red(&i, 160) && !red(&i, 160 + 48), "{:?}", px(&i, 208, 90));
        assert!(px(&i, 208, 90)[1] < 150, "the floor stays in the shadow: {:?}", px(&i, 208, 90));
        assert!(g.problems().is_empty());
    }
}

/// Clouds and stars only show when asked for, and a far thing gets the color of the sky behind it.
#[test]
fn the_sky_shows_weather_and_haze_has_its_color() {
    let scene = |air: &str| format!("[Node3D] Root\n  [WorldEnvironment] E\n    environment = {{\"tonemap\": \"none\", \"sky_top\": \"#2050a0\", \"sky_horizon\": \"#90b0d0\", {air}}}\n  [DirectionalLight3D] S\n    rotation_degrees = [-40, 180, 0]\n  [Camera3D] C\n    position = [0, 2, 0]\n    rotation_degrees = [8, 0, 0]\n    far = 60000\n  [MeshInstance3D] Hill\n    mesh = \"box\"\n    size = [60000, 3000, 10]\n    position = [0, 0, -30000]\n    material = {{\"albedo\": \"#ff0000\", \"unshaded\": true}}\n");
    let draw = |air: &str| { let mut g = game("", &scene(air)); g.steps(1); let i = g.draw(); assert!(g.problems().is_empty()); i };
    let plain = draw("\"fog_enabled\": false");
    let clouds = draw("\"fog_enabled\": false, \"sky_clouds\": 0.6");
    let differs = |a: &Image, b: &Image| (0..320).step_by(8).filter(|x| (px(a, *x, 20)[0] - px(b, *x, 20)[0]).abs() > 12).count();
    assert!(differs(&plain, &clouds) > 8, "no clouds");
    let stars = draw("\"fog_enabled\": false, \"sky_stars\": 1");
    assert!((0..320).any(|x| (0..60).any(|y| px(&stars, x, y)[0] > px(&plain, x, y)[0] + 20)), "no stars");
    // The hill of 30 km away stands before the lower part of the sky, in its color although the fog is green.
    let haze = draw("\"fog_enabled\": true, \"fog_color\": \"#00ff00\", \"fog_density\": 0.0003, \"fog_sky\": 1");
    let hill = px(&haze, 160, 105);
    for (have, want) in hill.iter().zip([0x90, 0xb0, 0xd0]) {
        assert!((have - want).abs() < 12, "{hill:?}");
    }
    // And colors can be shown as they are.
    near(&draw("\"fog_enabled\": true, \"fog_density\": 0.001, \"show\": \"color\""), 160, 105, [255, 0, 0], 2);
}

/// What thins out leaves a trace of its foremost layer only, over whatever is behind, without speckles.
#[test]
fn a_roof_thins_out_like_mist() {
    let mut seen = vec![];
    for open in ["", ", 0.25"] {
        let mut g = game("", &"[Node3D] Root\n  [WorldEnvironment] E\n    environment = {\"tonemap\": \"none\"}\n  [Camera3D] C\n    position = [0, 10, 0]\n    rotation_degrees = [-90, 0, 0]\n    fov = 60\n    reveal = [[0, 0.5, 0, 2OPEN]]\n  [MeshInstance3D] Roof\n    mesh = \"box\"\n    size = [30, 0.1, 30]\n    position = [0, 4, 0]\n    material = {\"albedo\": \"#ff0000\", \"unshaded\": true, \"shader\": \"roof.wgsl\"}\n  [MeshInstance3D] Below\n    mesh = \"box\"\n    size = [30, 0.1, 30]\n    position = [0, 3, 0]\n    material = {\"albedo\": \"#0000ff\", \"unshaded\": true, \"shader\": \"roof.wgsl\"}\n  [MeshInstance3D] Floor\n    mesh = \"box\"\n    size = [60, 0.1, 60]\n    material = {\"albedo\": \"#00ff00\", \"unshaded\": true}\n".replace("OPEN", open));
        g.files.0.borrow_mut().insert("roof.wgsl".into(), b"fn surface(in: SurfaceIn, base: Surface) -> Surface { var s = base; s.veil = 0.75 * smoothstep(0.0, 0.8, hiding(in.world_position, 2.0)); return s; }"[..].into());
        g.steps(1);
        let i = g.draw();
        assert!(g.problems().is_empty());
        let [r, green, b] = px(&i, 160, 90)[..3] else { panic!() };
        seen.push(green);
        if !open.is_empty() { break; }
        // A quarter of red over green, in linear light, and none of the blue between them.
        assert!((130..146).contains(&r) && (218..232).contains(&green) && b < 6, "{r} {green} {b}");
        assert!(px(&i, 4, 90)[0] > 250 && px(&i, 4, 90)[1] < 5, "solid away from it: {:?}", px(&i, 4, 90));
        // Smooth all the way from one to the other.
        let row: Vec<i32> = (4..160).map(|x| px(&i, x, 90)[1] as i32).collect();
        assert!(row.windows(2).all(|w| w[1] >= w[0] - 1 && w[1] - w[0] < 24), "{row:?}");
    }
    assert!(seen[1] > 60 && seen[1] < seen[0] - 40, "it fades in: {seen:?}");
}

#[test]
fn missing_and_changed_images() {
    let mut g = game("", "[Node2D] Root\n  [Sprite2D] A\n    texture = \"tow.png\"\n    position = [160, 90]\n    size = [64, 64]\n");
    let i = g.draw();
    g.draw();
    assert_eq!(g.problems(), ["image `tow.png` not found. Did you mean `two.png`?"]);
    let seen: Vec<_> = [130, 138].map(|x| px(&i, x, 60)).into();
    assert!(seen.contains(&[255, 0, 220]) && seen.contains(&[20, 20, 20]), "{seen:?}");
    for color in [[0, 0, 255, 255], [9, 200, 7, 255]] {
        g.files.0.borrow_mut().insert("tow.png".into(), png(4, 4, |_, _| color).into());
        g.r.invalidate("tow.png");
        near(&g.draw(), 160, 90, [color[0] as i32, color[1] as i32, color[2] as i32], 0);
    }
    // An SVG has its own size and stays sharp when enlarged.
    g.files.0.borrow_mut().insert("tow.svg".into(), b"<svg xmlns='http://www.w3.org/2000/svg' width='16' height='16'><rect width='8' height='16' fill='#f00'/></svg>"[..].into());
    let id = g.at("A");
    g.w.set(id, "texture", "tow.svg".into()).unwrap();
    let i = g.draw();
    near(&i, 157, 90, [255, 0, 0], 3);
    near(&i, 163, 90, [77; 3], 3);
}

#[test]
fn movement_between_ticks_is_smooth() {
    let mut g = game("", "[Node2D] Root\n  [DrawShape2D] A\n    position = [50, 90]\n    size = [10, 10]\n");
    let id = g.at("A");
    let left = |g: &mut Game, alpha: f32| {
        g.draw_with(&View { alpha, ..Default::default() });
        g.r.visible().unwrap()[0].rect.x
    };
    g.steps(1);
    g.w.set(id, "position", Vec2::new(90.0, 90.0).into()).unwrap();
    g.steps(1);
    assert_eq!([0.0, 0.5, 1.0].map(|a| left(&mut g, a)), [45.0, 65.0, 85.0]);
    // A change by hand while the game stands still shows at once.
    g.w.set(id, "position", Vec2::new(200.0, 90.0).into()).unwrap();
    assert_eq!(left(&mut g, 0.5), 195.0);
    // Far jumps are not smoothed.
    g.steps(1);
    g.w.set(id, "position", Vec2::new(-150.0, 90.0).into()).unwrap();
    g.steps(1);
    g.w.set(id, "position", Vec2::new(300.0, 90.0).into()).unwrap();
    g.steps(1);
    assert_eq!(left(&mut g, 0.5), 295.0);
}

/// Rewinding and playing again gives the same pictures, and drawing never changes the world.
#[test]
fn rewind_repeats_the_picture() {
    let scene = format!("{}  [Particles3D] Fire\n    position = [0, 0.2, 1]\n    amount = 50\n", SOLID.replace("0.6, \"bloom_intensity\": 0.3", "0"));
    for scene in [FLAT, &scene] {
        let mut g = game("", scene);
        g.steps(50);
        let saved = g.w.save_snapshot();
        let a = g.draw();
        assert!(saved == g.w.save_snapshot(), "drawing changed the world");
        g.steps(25);
        let b = g.draw();
        assert!(a.rgba != b.rgba);
        g.w.load_snapshot(&saved).unwrap();
        assert!(g.draw().rgba == a.rgba, "after the rewind");
        g.steps(25);
        assert!(g.draw().rgba == b.rgba, "and 25 ticks later");
        // A renderer that has seen nothing before draws the same.
        g.r = Renderer::new_headless(320, 180).unwrap();
        assert!(g.draw().rgba == b.rgba, "with a new renderer");
    }
}

#[test]
fn equal_things_share_draw_calls() {
    let mut g = game("", "[Node2D] Root\n");
    let root = g.w.scene_root();
    for i in 0..20_000 {
        let id = g.w.create("Sprite2D", &format!("S{i}"), root).unwrap();
        g.w.set(id, "texture", "two.png".into()).unwrap();
        g.w.set(id, "position", Vec2::new((i % 320) as f32, (i / 320 * 3) as f32 % 180.0).into()).unwrap();
        g.w.set(id, "rotation", (i as f64).into()).unwrap();
    }
    g.draw();
    let s = g.r.stats();
    assert!(s.draw_calls <= 2 && s.instances > 20_000, "{s:?}");

    let mut g = game("", "[Node3D] Root\n  [Camera3D] C\n    position = [0, 0, 40]\n");
    let root = g.w.scene_root();
    for i in 0..1000 {
        let id = g.w.create("MeshInstance3D", &format!("M{i}"), root).unwrap();
        g.w.set(id, "position", mote_core::glam::Vec3::new((i % 40) as f32 - 20.0, (i / 40) as f32 - 12.0, 0.0).into()).unwrap();
        g.w.set(id, "material", Value::from_json(&serde_json::json!({"albedo": format!("#{:06x}", i * 9999), "roughness": i as f32 / 1000.0}))).unwrap();
    }
    g.draw();
    let s = g.r.stats();
    assert!(s.draw_calls <= 3 && s.instances >= 1000, "{s:?}");
}

#[test]
fn device_loss_and_new_sizes() {
    let mut g = game("", SOLID);
    let a = g.draw();
    g.r.lose_device();
    assert!(g.r.is_lost());
    assert!(g.draw().rgba == a.rgba);
    for (w, h) in [(1, 1), (640, 97), (33, 500), (320, 180)] {
        g.r.resize(w, h);
        let i = g.draw();
        assert_eq!((i.width, i.height), (w, h));
        g.r.visible().unwrap();
    }
    assert!(g.draw().rgba == a.rgba);
    // Interfaces are drawn for the viewport, so it must be right before the first picture.
    g.r.resize(640, 360);
    assert_eq!(g.r.viewport().scale, 2.0);
}

#[test]
fn stretch_modes() {
    let scene = "[Node2D] Root\n  [DrawShape2D] A\n    position = [50, 50]\n    size = [100, 100]\n  [DrawShape2D] Far\n    position = [150, 50]\n    size = [40, 100]\n    color = \"#0f0\"\n";
    let run = |mode: &str, w, h| {
        let mut g = game(&format!("[window]\nwidth = 100\nheight = 100\nstretch = \"{mode}\"\n[render]\nclear_color = \"#0000ff\""), scene);
        g.r.resize(w, h);
        let i = g.draw();
        (i, g.r.viewport())
    };
    let (i, v) = run("keep", 300, 200);
    near(&i, 10, 100, [0; 3], 0);
    near(&i, 290, 100, [0; 3], 0);
    near(&i, 60, 100, [255; 3], 0);
    assert_eq!(v.to_design(Vec2::new(50.0, 0.0)), Vec2::ZERO);
    let (i, _) = run("expand", 300, 200);
    near(&i, 10, 100, [255; 3], 0);
    near(&i, 275, 100, [0, 255, 0], 0);
    // On a phone with 3 pixels for each of the page, a design pixel stays at least that large.
    let phone = mote_core::settings::Window { width: 100, height: 100, stretch: "expand".into(), min_scale: 1.0, ..Default::default() };
    let v = mote_render::Viewport::new(&phone, 300, 200, 3.0);
    assert_eq!((v.scale, v.size), (3.0, Vec2::new(100.0, 200.0 / 3.0)));
    let (i, v) = run("integer", 290, 290);
    assert_eq!((v.scale, v.offset), (2.0, Vec2::splat(45.0)));
    near(&i, 40, 145, [0; 3], 0);
    near(&i, 50, 145, [255; 3], 0);
}

/// Odd values must neither panic nor upset the graphics driver, which reports errors by panicking.
#[test]
fn bad_values_are_survived() {
    let kinds = ["Sprite2D", "AnimatedSprite2D", "DrawShape2D", "Polygon2D", "Line2D", "Label2D", "TileMapLayer", "Camera2D", "Parallax2D", "Particles2D", "PointLight2D", "DirectionalLight2D", "LightOccluder2D", "CanvasModulate", "CanvasLayer", "MeshInstance3D", "MultiMeshInstance3D", "Model3D", "Sprite3D", "Label3D", "Particles3D", "Debris3D", "Camera3D", "DirectionalLight3D", "OmniLight3D", "SpotLight3D", "WorldEnvironment", "CollisionShape2D", "CollisionShape3D", "RayCast2D", "RayCast3D", "NavigationAgent2D", "NavigationAgent3D", "Path2D"];
    let all = Debug { collision: true, names: true, rays: true, cameras: true, navigation: true, wireframe: false };
    let mut g = game("", "[Node3D] Root\n  [Camera3D] C\n");
    for round in 0..4 {
        for wire in [false, true] {
            for kind in kinds {
                let root = g.w.scene_root();
                let id = g.w.create(kind, kind, root).unwrap();
                let props = g.w.node(id).node_type().props.iter().map(|p| (p.name, p.ty)).collect::<Vec<_>>();
                for (name, ty) in props {
                    let n = [0.0, -7.5, 1e30, f64::NAN][round];
                    let v = match ty {
                        Ty::Float => n.into(),
                        Ty::Int => Value::Int([0, -3, 70_000, 5][round]),
                        Ty::Vec2 => Vec2::splat(n as f32).into(),
                        Ty::Vec3 => mote_core::glam::Vec3::splat(n as f32).into(),
                        Ty::Vec4 => Vec4::splat(n as f32).into(),
                        Ty::List => Value::from_json(&[serde_json::json!([1, "x", [3]]), serde_json::json!([[0, 0], [0, 0]]), serde_json::json!([[1e30, 0], [5, 1e-30], [2, 2]]), serde_json::json!([[], null])][round]),
                        Ty::Asset => ["", "robot.glb", "two.png", "nothing.png"][round].into(),
                        Ty::Bool => (round % 2 == 0).into(),
                        _ => continue,
                    };
                    // Many are refused here; what gets through has to draw.
                    let _ = g.w.set(id, name, v);
                }
                g.draw_with(&View { debug: Debug { wireframe: wire, ..all }, ..Default::default() });
                g.r.visible().unwrap();
                g.w.free_now(id);
            }
        }
    }
}

/// Every overlay draws something, and nothing of it stays when switched off.
#[test]
fn debug_overlays() {
    let mut g = game("", "[Node2D] Root\n  [Camera2D] Cam\n    position = [160, 90]\n  [StaticBody2D] B\n    position = [160, 90]\n    [CollisionShape2D] S\n      size = [100, 60]\n  [RayCast2D] R\n    position = [30, 30]\n  [NavigationAgent2D] N\n    path = [[200, 150], [300, 150]]\n");
    let plain = g.draw();
    let d = Debug::default();
    for (flags, x, y) in [(Debug { collision: true, ..d }, 110, 90), (Debug { rays: true, ..d }, 30, 60), (Debug { navigation: true, ..d }, 250, 150)] {
        let i = g.draw_with(&View { debug: flags, ..Default::default() });
        let hit = (x - 1..=x + 1).any(|x| (y - 1..=y + 1).any(|y| (brightness(&i, x, y) - brightness(&plain, x, y)).abs() > 60));
        assert!(hit, "{flags:?} at {x}, {y}");
    }
    let i = g.draw_with(&View { debug: Debug { names: true, ..d }, ..Default::default() });
    assert!(i.rgba != plain.rgba);
    let i = g.draw_with(&View { debug: Debug { cameras: true, ..d }, camera_2d: Some((Vec2::new(160.0, 90.0), 0.5)), ..Default::default() });
    assert!(brightness(&i, 80, 90) + brightness(&i, 79, 90) > 450 + 154);
    assert!(g.draw().rgba == plain.rgba);
}

#[test]
fn mirrored_and_see_through_meshes() {
    let scene = |scale: &str| format!("[Node3D] Root\n  [WorldEnvironment] E\n  [Camera3D] C\n    position = [2, 2, 3]\n    rotation_degrees = [-28, 33, 0]\n  [DirectionalLight3D] L\n    rotation_degrees = [-50, 20, 0]\n    shadow_enabled = true\n  [MeshInstance3D] B\n    scale = {scale}\n    material = {{\"albedo\": \"#c84\"}}\n");
    let [a, b] = ["[1, 1, 1]", "[-1, 1, 1]"].map(|s| game("", &scene(s)).draw());
    for (x, y) in [(150, 80), (175, 85), (160, 60), (160, 100)] {
        near(&b, x, y, px(&a, x, y), 3);
    }
    // Red glass in front of green glass in front of white, whatever their order in the tree.
    let pane = |name: &str, z: f32, color: &str| format!("  [MeshInstance3D] {name}\n    mesh = \"quad\"\n    position = [0, 0, {z}]\n    material = {{\"albedo\": \"{color}\", \"unshaded\": true}}\n");
    let (r, g_, w) = (pane("R", 1.0, "#ff000080"), pane("G", 0.5, "#00ff0080"), pane("W", 0.0, "#ffffff"));
    let head = "[Node3D] Root\n  [WorldEnvironment] E\n    environment = {\"tonemap\": \"none\"}\n  [Camera3D] C\n    position = [0, 0, 3]\n";
    for order in [[&r, &g_, &w], [&w, &g_, &r], [&g_, &w, &r]] {
        // Mixed in linear light: red 0.5 + 0.5 * 0.5 * 1, green 0.5 * (0.5 + 0.5), blue 0.25.
        near(&game("", &format!("{head}{}{}{}", order[0], order[1], order[2])).draw(), 160, 90, [225, 188, 137], 3);
    }
}

#[test]
fn resolution_scale_keeps_the_view() {
    let a = game("", SOLID).draw();
    let b = game("[window]\nwidth = 320\nheight = 180\n[render]\nscale_3d = 0.5\nmsaa = 1", SOLID).draw();
    assert!(a.rgba != b.rgba);
    let mean = a.rgba.iter().zip(&b.rgba).map(|(a, b)| a.abs_diff(*b) as u64).sum::<u64>() / a.rgba.len() as u64;
    assert!(mean < 5, "{mean}");
}

/// Far from the middle of the world the picture is the same as near it, for still and moving
/// things, lights, shadows, fog, projected materials and particles.
#[test]
fn far_worlds_look_the_same() {
    let scene = |x: f32| {
        format!(
            r##"[Node3D] Root
  [Node3D] Far
    position = [{x}, 0, {x}]
    [WorldEnvironment] E
      environment = {{ "fog_enabled": true, "fog_density": 0.02, "fog_height": 1, "fog_height_density": 0.2 }}
    [DirectionalLight3D] L
      rotation_degrees = [-50, 20, 0]
      shadow_enabled = true
    [OmniLight3D] O
      position = [2, 1.5, 1]
      shadow_enabled = true
    [MeshInstance3D] Floor
      mesh = "box"
      size = [20, 1, 20]
      position = [0, -0.5, 0]
      material = {{ "albedo_texture": "two.png", "triplanar": true, "uv_scale": [0.5, 0.5] }}
    [Node3D] Moving
      position = [0.3, 1, 0]
      [MeshInstance3D] Box
        position = [0.123, 0.2, 0.1]
        rotation_degrees = [10, 30, 0]
    [Particles3D] P
      position = [-2, 0.5, 0]
      texture = ""
      amount = 20
    [Camera3D] C
      position = [0, 3, 6]
      rotation_degrees = [-22, 0, 0]
"##
        )
    };
    let picture = |x: f32| {
        let mut g = game("", &scene(x));
        for i in 0..20 {
            let id = g.at("Far/Moving");
            g.w.set(id, "position", glam::Vec3::new(0.3 + i as f32 * 0.02, 1.0, 0.0).into()).unwrap();
            g.steps(1);
        }
        g.draw_with(&View { alpha: 0.4, ..Default::default() })
    };
    let near = picture(0.0);
    // 1024 is where the drawing origin moves for the first time.
    for x in [700.0, 20480.0] {
        let far = picture(x);
        let off = near.rgba.iter().zip(&far.rgba).filter(|(a, b)| a.abs_diff(**b) > 6).count();
        assert!(off < 40, "at {x}: {off} of {} values differ", near.rgba.len());
    }
}

/// Holes let one see what is behind, clouds have a lit and a dark side, and debris lies where it did after a rewind.
#[test]
fn holes_clouds_and_debris() {
    let scene = r##"[Node3D] Root
  [Camera3D] C
    position = [0, 1, 10]
    fov = 40
  [DirectionalLight3D] Sun
    rotation_degrees = [0, -90, 0]
    light_energy = 2
  [MeshInstance3D] Back
    position = [0, 0, -6]
    size = [40, 40, 0.1]
    material = {"albedo": "#00ff00", "unshaded": true}
  [MeshInstance3D] Wall
    mesh = "quad"
    size = [6, 6, 1]
    material = {"albedo": "#ff0000", "unshaded": true}
    cuts = [{"at": [-1.5, 1, 0], "size": [2, 2], "normal": [0, 0, 1], "seed": 2}]
  [Particles3D] Cloud
    position = [1.5, 1, 1]
    amount = 1
    lifetime = 100
    initial_velocity = [0, 0]
    gravity = [0, 0, 0]
    particle_size = [2, 2]
    shaded = true
    softness = 0.5
    colors = ["#ffffff"]
  [Debris3D] Stones
    position = [0, -1, 2]
    amount = 30
    size = [0.2, 0.2, 0.2]
    initial_velocity = [1, 4]
"##;
    let mut g = game("[window]\nwidth = 320\nheight = 240\n", scene);
    g.steps(5);
    let i = g.draw();
    assert_eq!(g.problems(), Vec::<String>::new());
    near(&i, 110, 120, [0, 240, 0], 25);
    near(&i, 110, 215, [240, 0, 0], 25);
    let (left, right) = (px(&i, 195, 120), px(&i, 222, 120));
    assert!((left[2] - right[2]).abs() > 15, "a cloud is lit from one side: {left:?} {right:?}");
    g.steps(600);
    let still = g.draw();
    g.steps(60);
    assert!(still.rgba == g.draw().rgba, "debris still moves");
}

#[test]
fn what_one_run_needed_is_ready_in_the_next() {
    let make = || {
        let mut g = game("", "[Node3D] Root\n  [WorldEnvironment] E\n    environment = {\"tonemap\": \"none\"}\n  [Camera3D] C\n    position = [0, 0, 3]\n  [MeshInstance3D] M\n    mesh = \"quad\"\n    material = {\"unshaded\": true, \"shader\": \"m.wgsl\", \"params\": {\"color\": \"#00ff00\"}}\n");
        g.files.0.borrow_mut().insert("m.wgsl".into(), b"fn surface(in: SurfaceIn, base: Surface) -> Surface { var s = base; s.albedo = params.color.rgb; return s; }"[..].into());
        g
    };
    let mut first = make();
    let picture = first.draw();
    let list = first.r.recipes();
    assert!(!list.is_empty() && list.len() == first.r.recipe_count());
    // As it comes from a file.
    let list: Vec<Recipe> = serde_json::from_str(&serde_json::to_string(&list).unwrap()).unwrap();
    let mut next = make();
    let told = std::sync::Mutex::new(vec![]);
    next.r.prepare(&next.w, &list, &|done, all| told.lock().unwrap().push((done, all)));
    let told = told.into_inner().unwrap();
    assert_eq!(told.iter().max(), Some(&(list.len() + 1, list.len() + 1)), "one shader, and each pipeline");
    assert_eq!(next.r.recipes(), list);
    assert_eq!(next.draw().rgba, picture.rgba);
    assert_eq!(next.r.recipe_count(), list.len(), "nothing was missing");

    // A shader that has a mistake by now is reported when it is used, not before.
    let mut broken = make();
    broken.files.0.borrow_mut().insert("m.wgsl".into(), b"fn surface(in: SurfaceIn, base: Surface) -> Surface { return 5; }"[..].into());
    broken.r.prepare(&broken.w, &list, &|_, _| ());
    assert!(broken.problems().is_empty());
    broken.draw();
    assert_eq!(broken.problems().len(), 1);
}

#[test]
fn fog_of_war_hides_greys_and_remembers() {
    // Four red slabs in a row: in sight, seen before, remembered, unknown. A blue block on each came later, a green one was there once.
    let slab = |x: i32, i: i32| format!(r##"
  [MeshInstance3D] Slab{i}
    position = [{x}, 0, 0]
    size = [30, 1, 60]
    material = {{"albedo": "#e01010"}}
  [MeshInstance3D] Later{i}
    position = [{x}, 3, -12]
    size = [12, 2, 12]
    era = "now"
    material = {{"albedo": "#1010e0"}}
  [MeshInstance3D] Once{i}
    position = [{x}, 3, 12]
    size = [12, 2, 12]
    era = "once"
    material = {{"albedo": "#10c010"}}"##);
    let slabs: String = [-75, -25, 25, 75].iter().zip(0..).map(|(x, i)| slab(*x, i)).collect();
    let scene = format!(r##"
[Node3D] Main
  [DirectionalLight3D] Sun
    rotation_degrees = [-80, 20, 0]
  [Shroud3D] Shroud
    fray = 0
    seen_saturation = 0
    memory_saturation = 1
  [Camera3D] Cam
    position = [0, 150, 0]
    rotation_degrees = [-90, 0, 0]
    fov = 40
    current = true{slabs}
"##);
    let mut g = game("[window]\nwidth = 640\nheight = 240\n", &scene);
    let clear = {
        let shroud = g.at("Shroud");
        g.w.set(shroud, "strength", 0.0f32.into()).unwrap();
        g.steps(1);
        let i = g.draw();
        g.w.set(shroud, "strength", 1.0f32.into()).unwrap();
        i
    };
    let spot = |x: f32, r: f32| -> Value { vec![vec![x.into(), 0.0f32.into(), Value::from(r)].into()].into() };
    let mut call = |f: &str, a: &[Value]| g.w.call_global(&format!("shroud.{f}"), a).map(|_| ()).unwrap_or_else(|e| panic!("{e}"));
    call("mark", &[0.into(), mote_core::glam::Vec3::new(-25.0, 0.0, 0.0).into(), 24.0f32.into()]);
    call("remember", &[0.into(), "home".into(), vec![Value::from(vec![Value::from(25.0f32), 0.0f32.into(), 46.0f32.into(), 80.0f32.into(), 1.0f32.into()])].into()]);
    call("look", &[0.into(), Value::List(Default::default()), spot(-75.0, 24.0)]);
    g.steps(180);
    let i = g.draw();
    assert_eq!(g.problems(), Vec::<String>::new());
    let x = |m: i32| (320.0 + m as f32 / (150.0 * 20f32.to_radians().tan()) * 120.0) as u32;
    let (later, plain, once) = (120 - 26, 120, 120 + 26);
    // In sight: as without a shroud, and what was once is not there.
    for y in [later, plain, once] { near(&i, x(-75), y, px(&clear, x(-75), y), 6); }
    // Seen before: no color.
    let p = px(&i, x(-25), plain);
    assert!((p[0] - p[2]).abs() < 30 && p[0] < px(&clear, x(-25), plain)[0], "{p:?}");
    // Remembered: the slab keeps its color, without what came later and with what was there.
    let (a, b, c) = (px(&i, x(25), later), px(&i, x(25), plain), px(&i, x(25), once));
    assert!(a[0] > a[2] + 20 && b[0] > b[1] + 20, "{a:?} {b:?}");
    assert!(c[1] > c[0] + 10, "{c:?}");
    // Unknown: the same dark clouds over everything, and never quite black.
    let u = [later, plain, once].map(|y| px(&i, x(75), y));
    for p in u { assert!(p[0].max(p[1]).max(p[2]) < 130 && p[2] > 12 && (p[0] - p[2]).abs() < 30, "{u:?}"); }
}

/// Before a level camera the clouds of the unknown are billows as well. Laid in a plane only, they had no height there:
/// everything above the horizon was drawn out into upright stripes.
#[test]
fn unknown_places_above_the_horizon_have_no_stripes() {
    let mut g = game("[window]\nwidth = 320\nheight = 240\n", r##"
[Node3D] Main
  [Shroud3D] Shroud
    lights = 1
  [MeshInstance3D] Wall
    position = [0, 200, -200]
    size = [900, 400, 2]
  [Camera3D] Cam
    position = [0, 60, 0]
    fov = 60
    current = true
"##);
    g.steps(2);
    let i = g.draw();
    assert_eq!(g.problems(), Vec::<String>::new());
    let light = |x: u32, y: u32| px(&i, x, y).iter().take(3).sum::<i32>();
    // From just over the horizon to the upper edge, in columns all over the picture.
    let spread: Vec<i32> = (0..8).map(|c| {
        let column: Vec<i32> = (4..112).step_by(6).map(|y| light(20 + c * 40, y)).collect();
        column.iter().max().unwrap() - column.iter().min().unwrap()
    }).collect();
    assert!(spread.iter().filter(|s| **s > 12).count() >= 6, "{spread:?}");
}

/// What looks away is left out, and nobody sees a difference, also where the shape is turned, mirrored and lit.
#[test]
fn patches_look_the_same_and_spare_triangles() {
    let mut g = game(
        "",
        "[Node3D] Root\n  [WorldEnvironment] E\n    environment = {\"ambient_color\": \"#444\", \"ssao_intensity\": 1}\n  [DirectionalLight3D] L\n    rotation_degrees = [-50, 30, 0]\n    shadow_enabled = true\n  \
         [Camera3D] C\n    position = [0, 1, 6]\n  \
         [MeshInstance3D] Near\n    mesh = \"sphere\"\n    position = [-1.2, 0.5, 0]\n    rotation_degrees = [20, 40, 0]\n  \
         [MeshInstance3D] Mirrored\n    mesh = \"sphere\"\n    position = [1.2, 0.5, -2]\n    scale = [-1, 1.4, 1]\n",
    );
    g.steps(1);
    g.draw();
    let ways = [false, true].map(|patches| Ways { patches, depth_error: 1.0 });
    let all = g.r.compare(&g.w, &mut g.text, &View::default(), &ways, 0.2).unwrap();
    assert!(all.iter().all(|c| c.pictures > 0 && c.whole >= c.prepared && c.prepared > 0.0));
    assert!(all[1].stats.triangles * 10 < all[0].stats.triangles * 9, "{} of {}", all[1].stats.triangles, all[0].stats.triangles);
    let off = all[0].picture.rgba.iter().zip(&all[1].picture.rgba).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    assert!(off <= 2, "a pixel is off by {off}");
    assert_eq!(g.r.ways, None);
}

/// Hands on another one, on a thing and on a point, measured on the skins as they were drawn, and a head that turns.
#[test]
fn hands_lie_on_people_and_things() {
    use mote_core::glam::Vec3;
    let person = mote_model::made::make(r#"{"kind": "person", "triangles": 5000}"#);
    let mut g = game("", &format!("[Node3D] Root\n  [DirectionalLight3D] S\n    rotation_degrees = [-40, 20, 0]\n  [Camera3D] C\n    position = [2.5, 1.3, 0]\n    rotation_degrees = [0, 90, 0]\n  [CrowdInstance3D] People\n    model = {person:?}\n    look = 1\n    [BoneAttachment3D] Front\n      bone_name = \"Chest\"\n      [CrowdInstance3D] Pole\n        position = [0, 0, 0.3]\n        mesh = \"cylinder\"\n        size = [0.03, 1.2, 0.03]\n        look = 2\n        hands = {{\"LeftHand\": {{\"at\": [0, 0, 0], \"around\": [0, 1, 0], \"slide\": [-0.5, 0.5]}}, \"RightHand\": {{\"at\": [0, 0.1, 0], \"from\": [0, 0, 1]}}}}\n"));
    let call = |g: &mut Game, f: &str, a: &[Value]| g.w.call_global(&format!("crowd.{f}"), a).unwrap_or_else(|e| panic!("{e}"));
    let at = |x: f32, z: f32| Value::from(Vec3::new(x, 0.0, z));
    let ids: Vec<Value> = [0.2, -0.2].iter().map(|z| call(&mut g, "add", &[at(0.0, *z)])).collect();
    for (i, id) in ids.iter().enumerate() {
        call(&mut g, "set_ghost", &[id.clone(), true.into()]);
        (0..200).for_each(|_| drop(call(&mut g, "face", &[id.clone(), at(0.0, if i == 0 { -9.0 } else { 9.0 })])));
    }
    g.r.hands();
    call(&mut g, "touch", &[ids[0].clone(), "RightHand".into(), ids[1].clone(), "LeftWaist".into()]);
    call(&mut g, "touch", &[ids[1].clone(), "LeftHand".into(), ids[0].clone(), "RightShoulder".into()]);
    g.steps(1);
    let first = g.draw();
    assert!(g.problems().is_empty());
    // The other hand of each is told of too, as its move has it.
    let on_something = |found: Vec<mote_render::Contact>| found.into_iter().filter(|c| !c.on.is_empty()).collect::<Vec<_>>();
    let found = on_something(g.r.hands());
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.iter().all(|c| c.joints.beyond().is_empty()), "{found:?}");
    let good = |c: &mote_render::Contact| c.weight > 0.99 && c.parts.iter().any(|p| p.1 < 0.004) && c.parts.iter().all(|p| p.2 < 0.015);
    assert!(found.iter().all(good), "{found:?}");
    // Off it goes softly.
    call(&mut g, "let_go", &[ids[1].clone()]);
    g.steps(5);
    g.draw();
    assert!(g.r.hands().iter().any(|c| c.hand == "LeftHand" && c.weight > 0.1 && c.weight < 0.95), "{:?}", g.r.hands());
    for _ in 0..5 {
        g.steps(6);
        g.draw();
    }
    assert_eq!(on_something(g.r.hands()).len(), 1);
    // A point in front of them, and something they hold.
    call(&mut g, "reach", &[ids[0].clone(), "RightHand".into(), Vec3::new(0.15, 1.2, -0.2).into(), Vec3::Z.into()]);
    call(&mut g, "set_look", &[ids[1].clone(), 3.into(), "#ffffff".into(), 0.into()]);
    for _ in 0..12 {
        g.steps(6);
        g.draw();
    }
    let found = on_something(g.r.hands());
    assert!(found.iter().any(|c| c.on == "point" && good(c)), "{found:?}");
    assert_eq!(found.iter().filter(|c| c.on == "Pole").count(), 2, "{found:?}");
    assert!(g.problems().is_empty());
    // A head turns, and back again.
    call(&mut g, "let_go", &[ids[0].clone()]);
    let before = { g.steps(40); g.draw() };
    call(&mut g, "watch_point", &[ids[1].clone(), Vec3::new(5.0, 1.5, 0.0).into()]);
    for _ in 0..12 {
        g.steps(6);
        g.draw();
    }
    let differ = |a: &Image, b: &Image| a.rgba.chunks(4).zip(b.rgba.chunks(4)).filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 24)).count();
    let turned = differ(&before, &g.draw());
    assert!(turned > 30, "{turned}");
    assert!(first.rgba != before.rgba);
}

/// Three small lights at 2, 6 and 40 metres before a dark wall.
const THREE_LIGHTS: &str = r##"
[Node3D] Main
  [WorldEnvironment] Env
    environment = {"background": "color", "background_color": "#000000", "ambient_color": "#000001", "tonemap": "none"}
  [Camera3D] Cam
    fov = 30
    lens = {}
  [MeshInstance3D] Near
    position = [-0.35, 0, -2]
    mesh = "box"
    size = [0.05, 0.05, 0.05]
    material = {"unshaded": true, "albedo": "#ffffff"}
  [MeshInstance3D] Mid
    position = [0, 0, -6]
    mesh = "box"
    size = [0.15, 0.15, 0.15]
    material = {"unshaded": true, "albedo": "#ffffff"}
  [MeshInstance3D] Far
    position = [7, 0, -40]
    mesh = "box"
    size = [1, 1, 1]
    material = {"unshaded": true, "albedo": "#ffffff"}
"##;

fn lens(g: &mut Game, json: &str) -> Image {
    let id = g.w.of_type(nodes::Camera3D::ID)[0];
    g.w.set(id, "lens", Value::from_json(&serde_json::from_str(json).unwrap())).unwrap();
    let i = g.draw();
    assert!(g.r.take_problems().is_empty());
    i
}

#[test]
fn a_lens_blurs_what_is_out_of_focus() {
    let mut g = game("", THREE_LIGHTS);
    let sharp = g.draw();
    // Columns in which each light lies, and how many of its pixels are neither dark nor bright.
    let soft = |i: &Image, from: u32, to: u32| (from..to).flat_map(|x| (60..120).map(move |y| (x, y))).filter(|(x, y)| (30..700).contains(&brightness(i, *x, *y))).count();
    let of = |i: &Image| [soft(i, 60, 130), soft(i, 140, 180), soft(i, 190, 260)];
    let all = of(&sharp);
    let i = lens(&mut g, r#"{"f_stop": 1.4, "focus": 6, "film_height": 100}"#);
    let at_mid = of(&i);
    assert!(at_mid[1] <= all[1] + 6, "what is in focus stays sharp: {all:?} {at_mid:?}");
    assert!(at_mid[0] > all[0] + 60 && at_mid[2] > all[2] + 20, "the others do not: {all:?} {at_mid:?}");
    let at_far = of(&lens(&mut g, r#"{"f_stop": 1.4, "focus": 40, "film_height": 100}"#));
    assert!(at_far[2] <= all[2] + 6 && at_far[1] > all[1] + 20, "{all:?} {at_far:?}");
    // Closed far enough nearly all is sharp, and without a lens everything is as before.
    let closed = of(&lens(&mut g, r#"{"f_stop": 22, "focus": 6, "film_height": 100}"#));
    assert!(closed[0] < at_mid[0] / 2, "{at_mid:?} {closed:?}");
    assert_eq!(lens(&mut g, "{}").rgba, sharp.rgba);
}

#[test]
fn film_changes_colors_and_keeps_grey() {
    let mut g = game("", r##"
[Node3D] Main
  [WorldEnvironment] Env
    environment = {"background": "color", "background_color": "#767676", "tonemap": "none"}
  [Camera3D] Cam
  [MeshInstance3D] Red
    position = [0.4, 0, -2]
    mesh = "box"
    size = [0.4, 0.4, 0.01]
    material = {"unshaded": true, "albedo": "#c03020"}
"##);
    let cam = g.w.of_type(nodes::Camera3D::ID)[0];
    g.w.set(cam, "fov", Value::Float(40.0)).unwrap();
    let plain = g.draw();
    let grey = px(&plain, 20, 90);
    for film in mote_core::resources::FILMS {
        let i = lens(&mut g, &format!(r#"{{"film": "{film}"}}"#));
        let c = px(&i, 20, 90);
        assert!((0..3).all(|k| (c[k] - grey[k]).abs() < 16), "{film}: {grey:?} {c:?}");
        let red = px(&i, 208, 90);
        assert_eq!(film.starts_with("mono"), (red[0] - red[2]).abs() < 4, "{film}: {red:?}");
    }
    // A bent, soft picture with dark corners, grain and a halo has no empty edge.
    let i = lens(&mut g, r#"{"bend": 0.6, "fringes": 1, "softness": 0.3, "corners": 0.5, "halation": 0.4, "grain": 0.4, "grain_size": 0.4, "exposure": 0.5}"#);
    assert!(brightness(&i, 1, 1) > 20 && brightness(&i, 318, 178) > 20);
    assert!(brightness(&i, 160, 30) > brightness(&i, 3, 3) + 20);
    // A square picture is the middle, bent and darkened as a whole of its own, and the rest is black.
    let i = lens(&mut g, r#"{"aspect": 1, "corners": 0.8}"#);
    assert_eq!((px(&i, 60, 90), px(&i, 260, 90)), ([0; 3], [0; 3]));
    assert!(brightness(&i, 80, 90) > 60 && brightness(&i, 160, 20) > brightness(&i, 72, 3) + 60);
    // A name that is none is told once, and the picture still comes.
    g.w.set(cam, "lens", Value::from_json(&serde_json::json!({"film": "kodak"}))).unwrap();
    g.draw();
    assert!(g.r.take_problems().iter().any(|(_, p)| p.contains("portrait")));
}

#[test]
fn a_photograph_shows_the_same_in_more_pixels() {
    let mut g = game("", THREE_LIGHTS);
    let small = g.draw();
    let Game { w, r, text, .. } = &mut g;
    let big = r.photograph(720, |r| {
        text.begin_frame();
        r.render(w, &[], text, &View::default()).map(|_| ())
    }).unwrap();
    assert_eq!((big.width, big.height), (1280, 720));
    for (x, y) in [(160, 90), (100, 90), (20, 20), (160, 60)] {
        assert!((brightness(&small, x, y) - brightness(&big, x * 4 + 2, y * 4 + 2)).abs() < 40, "{x} {y}");
    }
    assert_eq!(g.r.size(), (320, 180));
    assert_eq!(g.draw().rgba, small.rgba);
}
