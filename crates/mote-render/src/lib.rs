//! wgpu renderer for 2D, 3D and UI. One code path serves Vulkan, Metal, DX12, WebGPU and WebGL2.
//!
//! A frame: `scene3d` and `scene2d` read the node tree → `pass3d` draws light values, `post`
//! turns them into the picture → `canvas` draws 2D and UI on top, blending like a browser.
//! The world is never changed; `docs/RENDERING.md` has the features and shader interfaces.

mod canvas;
#[cfg(not(target_arch = "wasm32"))]
mod compare;
mod covers;
mod crowd3d;
mod background;
mod debug;
mod faces;
mod gpu;
mod hands;
mod interp;
mod kept;
mod lens;
mod meshes;
mod noise;
mod particles;
mod patches;
mod pass3d;
mod post;
mod scene2d;
mod scene3d;
mod shader;
mod shadow2d;
mod textures;
mod timing;

#[cfg(not(target_arch = "wasm32"))]
pub use compare::Compared;
pub use debug::Debug;
pub use hands::Contact;
pub use mote_model::Image;
pub use pass3d::{Recipe, Ways};
pub use scene2d::Viewport;
pub use scene3d::FreeCamera3D;
pub use shader::{check_shader, with_includes};
pub use timing::{CardTime, Timing};
pub use wgpu;

use canvas::{Canvas, CanvasPass, Inst, Style, NO_TEXTURE};
use gpu::{color_pass, Gpu, Target, SCREEN};
use interp::Interp;
use mote_core::draw::{DrawList, Tex};
use mote_core::glam::{Affine2, Mat4, Vec2, Vec3, Vec4};
use mote_core::nodes::UILayer;
use mote_core::{NodeId, World};
use mote_model::Param;
use mote_text::TextEngine;
use shader::{Problems, ShaderId, Shaders, DEFAULT};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use textures::{TexId, Textures};
use timing::{Moment, Stamps};

/// How to look at the world this frame.
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// Position between the last two ticks: 0 shows the previous one, 1 the current one.
    pub alpha: f32,
    pub debug: Debug,
    /// Look at the 3D scene from here instead of from its camera.
    pub camera_3d: Option<FreeCamera3D>,
    /// Center and zoom that replace the 2D camera.
    pub camera_2d: Option<(Vec2, f32)>,
    /// Only the world, to see what lies behind an interface. For whoever gives the draw lists.
    pub hide_ui: bool,
}

impl Default for View {
    fn default() -> Self {
        View { alpha: 1.0, debug: Debug::default(), camera_3d: None, camera_2d: None, hide_ui: false }
    }
}

/// What the last frame took to draw.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub draw_calls: u32,
    /// Sprites, glyphs, boxes and copies of meshes.
    pub instances: u32,
    pub triangles: u64,
    /// Those of `triangles` that only make shadow maps.
    pub shadow_triangles: u64,
    pub lights: u32,
    pub shadow_maps: u32,
    /// Pixels of the 3D picture before it is scaled to the window, and samples in each.
    pub pixels: u32,
    pub samples: u32,
}

/// What one mesh of a node cost in the last picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Heavy {
    /// The first node that shows it. Others with the same mesh are counted here too.
    pub node: NodeId,
    /// Triangles of the mesh in full.
    pub whole: u32,
    /// Copies that the camera sees, and their triangles.
    pub copies: u32,
    pub triangles: u64,
    pub shadow_triangles: u64,
}

/// How much of the 3D work is done, for devices that are too slow for all of it. The project's
/// settings are the best a game asks for; this only takes away. Interfaces stay sharp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Detail {
    /// Times `render.scale_3d`.
    pub scale: f32,
    pub msaa: u32,
    pub shadow_resolution: u32,
    pub ssao: bool,
    /// Times the `detail` of a `LandMesh3D`: how far away hills, trees and grass are drawn finely.
    pub land: f32,
    /// Times `render.model_error`; also how coarse shapes may be in shadow maps, and how small what casts none.
    pub coarse: f32,
    /// Shadow maps for the sun, 1 to 3, and times its `shadow_max_distance`.
    pub cascades: usize,
    pub shadow_reach: f32,
}

impl Detail {
    /// From everything to the least that still looks like the game.
    pub const LEVELS: [Detail; 5] = [
        Detail { scale: 1.0, msaa: 8, shadow_resolution: u32::MAX, ssao: true, land: 1.0, coarse: 1.0, cascades: 3, shadow_reach: 1.0 },
        Detail { scale: 1.0, msaa: 4, shadow_resolution: 1024, ssao: false, land: 1.0, coarse: 1.0, cascades: 3, shadow_reach: 1.0 },
        Detail { scale: 0.8, msaa: 4, shadow_resolution: 1024, ssao: false, land: 0.8, coarse: 1.5, cascades: 3, shadow_reach: 0.9 },
        Detail { scale: 0.67, msaa: 4, shadow_resolution: 1024, ssao: false, land: 0.65, coarse: 2.0, cascades: 2, shadow_reach: 0.75 },
        Detail { scale: 0.6, msaa: 4, shadow_resolution: 1024, ssao: false, land: 0.5, coarse: 3.0, cascades: 2, shadow_reach: 0.65 },
    ];
    /// Pixels up to which a scale above 1 may fill the picture, those of a 4K screen. On such a screen edges are fine.
    const FINEST: f32 = 3840.0 * 2160.0;
    /// So many real pixels for one of the system are enough in each direction.
    const DENSE: f32 = 1.5;

    /// The scale of the 3D picture where a game asks for `scale_3d` and the window has so many pixels. More pixels
    /// than the window has are the first thing to go on a slow computer.
    /// `fine`: real pixels for one that the system counts with, 2 on a Retina screen. Nobody sees all of those in 3D, and each costs as much
    /// as on a coarse screen.
    fn of(&self, scale_3d: f32, pixels: f32, fine: f32) -> f32 {
        if fine >= Self::DENSE {
            return scale_3d.clamp(0.1, Self::DENSE / fine) * self.scale;
        }
        let most = if *self == Self::LEVELS[0] { (Self::FINEST / pixels.max(1.0)).sqrt().clamp(1.0, 2.0) } else { 1.0 };
        scale_3d.clamp(0.1, most) * self.scale
    }
}

/// A node on screen. Positions are in design pixels, as input events use them.
#[derive(Clone, Debug, PartialEq)]
pub struct Visible {
    pub node: NodeId,
    /// Bounds of its uncovered pixels: x, y, width, height.
    pub rect: Vec4,
    pub pixels: u32,
    /// Part of the picture, 0..1.
    pub share: f32,
}

/// What every part of the renderer works with.
struct Shared {
    gpu: Gpu,
    textures: Textures,
    shaders2d: Shaders,
    interp: Interp,
    problems: Problems,
    /// Target size in pixels.
    size: (u32, u32),
    /// Inside a repeated parallax layer, where nothing may be culled.
    repeating: bool,
    /// Node by pick id - 1. Ids are given out anew each frame.
    picks: Vec<NodeId>,
    crowds: crowd3d::Crowds,
}

impl Shared {
    fn error(&mut self, node: NodeId, message: String) {
        self.problems.add(node, &mut vec![message]);
    }
    fn texture(&mut self, w: &World, node: NodeId, path: &Arc<str>, srgb: bool) -> TexId {
        let mut errors = vec![];
        let id = self.textures.load(&self.gpu, w, path, srgb, &mut errors);
        self.problems.add(node, &mut errors);
        id
    }
    fn page(&mut self, page: u32, text: &TextEngine) -> TexId {
        self.textures.page(&self.gpu, text.pages(), page)
    }
    fn pick_id(&mut self, node: NodeId) -> u32 {
        if self.picks.last() != Some(&node) {
            self.picks.push(node);
        }
        self.picks.len() as u32
    }
    fn shader2d(&mut self, w: &World, node: NodeId, path: &Arc<str>, params: &[(String, Param)]) -> ShaderId {
        let mut errors = vec![];
        let id = self.shaders2d.load(&self.gpu.device, w, path, params, &mut errors);
        self.problems.add(node, &mut errors);
        id
    }
    /// The inverse of `to_linear`.
    fn srgb(&self, c: Vec4) -> Vec4 {
        let f = |x: f32| if x <= 0.0031308 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
        Vec4::new(f(c.x), f(c.y), f(c.z), c.w)
    }
}

/// Everything that lives on the graphics device and is made again when the device is lost.
struct Engine {
    sh: Shared,
    meshes: meshes::Meshes,
    canvas_pass: CanvasPass,
    pass3d: pass3d::Pass3d,
    post: post::Post,
    glass: lens::LensPass,
    /// The finished picture, and a second one for effects that read the first.
    screen: Target,
    spare: Option<Target>,
}

impl Engine {
    fn new(gpu: Gpu, size: (u32, u32), interp: Interp) -> Engine {
        let meshes = meshes::Meshes::new(&gpu);
        Engine {
            canvas_pass: CanvasPass::new(&gpu),
            pass3d: pass3d::Pass3d::new(&gpu, &meshes),
            post: post::Post::new(&gpu),
            glass: lens::LensPass::new(&gpu),
            screen: gpu.target("screen", size, SCREEN, 1),
            spare: None,
            meshes,
            sh: Shared { textures: Textures::new(&gpu), shaders2d: canvas::shaders(&gpu.device), interp, problems: Problems::default(), size, repeating: false, picks: vec![], crowds: Default::default(), gpu },
        }
    }
}

/// The place on screen, which a [`Guest`] shares.
struct Face {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    /// A guest shows its pictures now, and those of the owner are not seen.
    covered: bool,
}

struct Window {
    face: Arc<Mutex<Face>>,
    guest: bool,
}

impl Window {
    fn new(surface: wgpu::Surface<'static>, config: wgpu::SurfaceConfiguration) -> Window {
        Window { face: Arc::new(Mutex::new(Face { surface, config, covered: false })), guest: false }
    }
    fn face(&self) -> MutexGuard<'_, Face> {
        self.face.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Makes a second renderer for the same window, on another thread: for a picture that keeps moving while the first one,
/// or the thread it is on, is busy. Only one of the two is seen, see [`Renderer::cover`].
#[cfg(not(target_arch = "wasm32"))]
pub struct Guest {
    gpu: Gpu,
    face: Arc<Mutex<Face>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Guest {
    pub fn renderer(self) -> Renderer {
        let window = Window { face: self.face, guest: true };
        let (w, h) = {
            let f = window.face();
            (f.config.width, f.config.height)
        };
        Renderer::with(self.gpu, w, h, Some(window))
    }
}

/// While all of this is the same, a paused 3D picture is too.
#[derive(Clone, Copy, PartialEq)]
struct DrawnAs {
    seen: Mat4,
    origin: Vec3,
    detail: Detail,
    size: (u32, u32),
    wire: bool,
}
/// So many pictures behind a menu show the same 3D picture.
const STILL_FOR: u32 = 30;

pub struct Renderer {
    e: Engine,
    window: Option<Window>,
    canvas: Canvas,
    scene2d: scene2d::Scene2d,
    /// Ids of the last frame's pixels, once someone asked.
    ids: Option<Vec<u32>>,
    viewport: Viewport,
    /// Design size and stretch mode of the world drawn last.
    design: mote_core::settings::Window,
    drawn_3d: bool,
    /// What the 3D picture that is there was drawn with, and how many pictures ago.
    drawn_as: Option<(DrawnAs, u32)>,
    /// How many of the numbers for picking belong to it.
    picks_3d: usize,
    /// Camera of the last picture, for tools.
    seen: Option<scene3d::Camera>,
    stats: Stats,
    pub detail: Detail,
    /// Milliseconds from any fixed point. While there is one, [`Renderer::timing`] is kept up to date.
    pub clock: Option<fn() -> f64>,
    timing: Timing,
    /// Target pixels per pixel as web pages count them: more than 1 on phones and sharp screens.
    pub density: f32,
    /// The same for a window of a computer, where it only says how finely 3D is worth drawing.
    pub fine: f32,
    /// Draw at least this level less, whatever the game or the player chose: a battery is to last.
    pub at_least: usize,
    /// Ways of drawing instead of those of the project's settings, to compare them.
    pub ways: Option<Ways>,
    /// Draw everything, whatever the game or the player chose: see [`Renderer::photograph`].
    whole: bool,
}

fn instance() -> wgpu::InstanceDescriptor {
    wgpu::InstanceDescriptor::new_without_display_handle_from_env()
}

impl Renderer {
    /// Without a window: for tests, screenshots and servers.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new_headless(width: u32, height: u32) -> Result<Renderer, String> {
        pollster::block_on(Self::new_headless_async(width, height))
    }
    pub async fn new_headless_async(width: u32, height: u32) -> Result<Renderer, String> {
        let gpu = Gpu::new(wgpu::util::new_instance_with_webgpu_detection(instance()).await, None).await?;
        Ok(Self::with(gpu, width, height, None))
    }

    /// For a window or canvas. Size is in physical pixels.
    pub async fn new_for_surface(target: impl Into<wgpu::SurfaceTarget<'static>>, width: u32, height: u32, vsync: bool) -> Result<Renderer, String> {
        let instance = wgpu::util::new_instance_with_webgpu_detection(instance()).await;
        let surface = instance.create_surface(target).map_err(|e| format!("cannot draw to this window: {e}"))?;
        let gpu = Gpu::new(instance, Some(&surface)).await?;
        let config = configure(&gpu, &surface, width, height, vsync)?;
        Ok(Self::with(gpu, width, height, Some(Window::new(surface, config))))
    }

    fn with(gpu: Gpu, width: u32, height: u32, window: Option<Window>) -> Renderer {
        let size = (width.clamp(1, gpu.max_texture), height.clamp(1, gpu.max_texture));
        let viewport = Viewport { scale: 1.0, offset: Vec2::ZERO, size: Vec2::new(size.0 as f32, size.1 as f32) };
        Renderer { e: Engine::new(gpu, size, Interp::default()), window, canvas: Canvas::default(), scene2d: Default::default(), ids: None, viewport, design: mote_core::settings::Window { width: size.0, height: size.1, ..Default::default() }, drawn_3d: false, drawn_as: None, picks_3d: 0, seen: None, stats: Stats::default(), detail: Detail::LEVELS[0], clock: None, timing: Timing::default(), density: 1.0, fine: 1.0, at_least: 0, ways: None, whole: false }
    }

    /// Name of the graphics card and API in use.
    pub fn adapter(&self) -> String {
        let i = self.e.sh.gpu.adapter.get_info();
        format!("{} ({})", i.name, i.backend)
    }
    /// Its driver, as far as the system tells.
    pub fn driver(&self) -> String {
        let i = self.e.sh.gpu.adapter.get_info();
        format!("{} {}", i.driver, i.driver_info).trim().to_string()
    }
    pub fn stats(&self) -> Stats {
        self.stats
    }
    /// Where the time of the last pictures went. Needs [`Renderer::clock`].
    pub fn timing(&self) -> Timing {
        self.timing
    }
    /// Megabytes that the driver gave to pictures, meshes and everything else. `None` where it does not tell.
    pub fn memory(&self) -> Option<f64> {
        self.e.sh.gpu.device.generate_allocator_report().map(|r| r.total_allocated_bytes as f64 / 1e6)
    }
    /// Target size in pixels.
    pub fn size(&self) -> (u32, u32) {
        self.e.sh.size
    }
    /// How design pixels lie in the target; `to_design` converts mouse positions.
    pub fn viewport(&self) -> Viewport {
        self.viewport
    }
    /// Problems found while drawing, each once. Log them with `World::error`.
    /// The hands that lay on something in the last picture; measured from the first call on, so call it before and after one.
    pub fn hands(&mut self) -> Vec<Contact> {
        let h = &mut self.e.sh.crowds.hands;
        h.measures = true;
        h.contacts.clone()
    }

    pub fn take_problems(&mut self) -> Vec<(NodeId, String)> {
        std::mem::take(&mut self.e.sh.problems.new)
    }

    /// New size of the window or picture in physical pixels.
    pub fn resize(&mut self, width: u32, height: u32) {
        let sh = &mut self.e.sh;
        let size = (width.clamp(1, sh.gpu.max_texture), height.clamp(1, sh.gpu.max_texture));
        if size == sh.size {
            return;
        }
        sh.size = size;
        self.viewport = Viewport::new(&self.design, size.0, size.1, self.density);
        self.e.screen = sh.gpu.target("screen", size, SCREEN, 1);
        self.e.spare = None;
        self.ids = None;
        self.drawn_3d = false;
        self.drawn_as = None;
        if let Some(w) = self.window.as_ref().filter(|w| !w.guest) {
            let mut f = w.face();
            (f.config.width, f.config.height) = size;
            f.surface.configure(&sh.gpu.device, &f.config);
        }
    }

    /// For a second renderer on another thread that shows its pictures in this window.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn guest(&self) -> Option<Guest> {
        self.window.as_ref().map(|w| Guest { gpu: self.e.sh.gpu.share(), face: w.face.clone() })
    }
    /// As a guest: show pictures instead of the owner's, or let those be seen again. Also takes over the window's size.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn cover(&mut self, on: bool) {
        let Some(w) = &self.window else { return };
        let (width, height) = {
            let mut f = w.face();
            f.covered = on;
            (f.config.width, f.config.height)
        };
        self.resize(width, height);
    }

    /// The pipelines that 3D pictures needed so far, for `prepare` the next time the game starts.
    pub fn recipes(&self) -> Vec<Recipe> {
        let mut all = self.e.pass3d.used(&self.e.meshes);
        all.sort_unstable();
        all.dedup();
        all
    }
    /// How many there are, to notice new ones.
    pub fn recipe_count(&self) -> usize {
        self.e.pass3d.pipelines()
    }
    /// Compile shaders and pipelines on several threads before something needs them. `told` hears how many of all are done.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn prepare(&mut self, w: &World, recipes: &[Recipe], told: &(dyn Fn(usize, usize) + Sync)) {
        let Engine { sh, meshes, pass3d, .. } = &mut self.e;
        pass3d.prepare(&sh.gpu, meshes, w, recipes, told);
    }
    /// Make pipelines that nobody prepared on threads of their own instead of holding up the picture. Until one is there,
    /// its things have the engine's plain shading, and see-through ones are left out. Meant for a window that somebody
    /// plays in; pictures that must be complete leave it off. Does nothing in a browser.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_background(&mut self, on: bool) {
        self.e.pass3d.set_background(on);
    }
    /// How many pipelines are still being made.
    pub fn pipelines_waiting(&self) -> usize {
        self.e.pass3d.waiting()
    }
    /// How many steps [`Renderer::load`] still has: files of models and meshes, and bodies of crowds.
    pub fn loads_waiting(&self, w: &World) -> usize {
        mote_model::needs(w).len() + self.e.meshes.bodies_waiting(w)
    }
    /// Load what no picture showed yet, for about so many milliseconds: first the files of all models and meshes, on
    /// all cores of the processor, then the bodies of crowds, so that their first unit does not make a picture late.
    /// Gives how many steps are left.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load(&mut self, w: &World, milliseconds: u64) -> usize {
        let begun = std::time::Instant::now();
        let late = || begun.elapsed().as_millis() as u64 >= milliseconds;
        let needs = mote_model::needs(w);
        let mut read = 0;
        for some in needs.chunks(16) {
            mote_model::ahead(w, some);
            read += some.len();
            if late() {
                break;
            }
        }
        let Engine { sh, meshes, .. } = &mut self.e;
        if read == needs.len() {
            while !late() && meshes.next_body(w, sh) {}
        }
        needs.len() - read + meshes.bodies_waiting(w)
    }

    pub fn set_vsync(&mut self, on: bool) {
        if let Some(w) = &self.window {
            let mut f = w.face();
            f.config.present_mode = present_mode(on);
            f.surface.configure(&self.e.sh.gpu.device, &f.config);
        }
    }

    /// Give the renderer a new window, for systems that take the old one away while suspended.
    pub fn set_surface(&mut self, target: impl Into<wgpu::SurfaceTarget<'static>>) -> Result<(), String> {
        let gpu = &self.e.sh.gpu;
        let surface = gpu.instance.create_surface(target).map_err(|e| format!("cannot draw to this window: {e}"))?;
        let vsync = self.window.as_ref().is_none_or(|w| w.face().config.present_mode == present_mode(true));
        let (w, h) = self.e.sh.size;
        let config = configure(gpu, &surface, w, h, vsync)?;
        match &self.window {
            // A guest goes on with the new one.
            Some(w) => {
                let mut f = w.face();
                (f.surface, f.config) = (surface, config);
            }
            None => self.window = Some(Window::new(surface, config)),
        }
        Ok(())
    }

    /// Call after each `World::step`, so movement between ticks is smooth and particles know
    /// where their emitter was.
    pub fn after_tick(&mut self, w: &World) {
        self.e.sh.interp.after_tick(w);
    }

    /// Load a changed project file again when it is next needed; an empty path means all.
    pub fn invalidate(&mut self, path: &str) {
        mote_model::invalidate(path);
        let e = &mut self.e;
        e.sh.textures.invalidate(path);
        e.sh.shaders2d.invalidate(path);
        e.meshes.shaders.invalidate(path);
        e.meshes.invalidate();
        e.sh.problems.forget(path);
    }

    pub fn is_lost(&self) -> bool {
        self.e.sh.gpu.is_lost()
    }

    /// Open the graphics device again after the system took it away. Native programs need not
    /// call this; in a browser do so when `is_lost`.
    pub async fn recover(&mut self) -> Result<(), String> {
        let old = &mut self.e.sh;
        let gpu = {
            let face = self.window.as_ref().map(Window::face);
            let gpu = Gpu::new(old.gpu.instance.clone(), face.as_ref().map(|f| &f.surface)).await?;
            if let Some(f) = &face {
                f.surface.configure(&gpu.device, &f.config);
            }
            gpu
        };
        self.e = Engine::new(gpu, old.size, std::mem::take(&mut old.interp));
        self.ids = None;
        self.drawn_3d = false;
        self.drawn_as = None;
        Ok(())
    }

    /// As `recover`, for a canvas whose WebGL context was taken away and given back: nothing of
    /// the old one may be used, not even its surface.
    pub async fn recover_on(&mut self, target: impl Into<wgpu::SurfaceTarget<'static>>) -> Result<(), String> {
        let (w, h) = self.e.sh.size;
        let new = Self::new_for_surface(target, w, h, true).await?;
        let old = std::mem::replace(self, new);
        self.e.sh.interp = old.e.sh.interp;
        (self.design, self.detail, self.density, self.fine, self.at_least, self.clock, self.ways) = (old.design, old.detail, old.density, old.fine, old.at_least, old.clock, old.ways);
        Ok(())
    }

    /// Draw a frame, and show it if there is a window. `ui` must have been built after
    /// `text.begin_frame()`. Problems in the project do not stop drawing, see `take_problems`.
    pub fn render(&mut self, w: &World, ui: &[DrawList], text: &mut TextEngine, view: &View) -> Result<Stats, String> {
        if self.is_lost() {
            if self.window.as_ref().is_some_and(|w| w.guest) {
                return Err("the graphics device was lost".into());
            }
            #[cfg(not(target_arch = "wasm32"))]
            pollster::block_on(self.recover())?;
            #[cfg(target_arch = "wasm32")]
            return Err("the graphics device was lost; call Renderer::recover".into());
        }
        self.ids = None;
        if self.whole {
            self.detail = Detail::LEVELS[0];
        } else if let Some(level) = w.detail {
            self.detail = Detail::LEVELS[(level as usize).max(self.at_least).min(Detail::LEVELS.len() - 1)];
        }
        let Engine { sh, meshes, canvas_pass, pass3d, post, glass, screen, spare } = &mut self.e;
        let size = sh.size;
        sh.interp.after_tick(w);
        sh.interp.alpha = view.alpha.clamp(0.0, 1.0);
        let vp = Viewport::new(&w.settings.window, size.0, size.1, self.density);
        self.viewport = vp;
        self.design.clone_from(&w.settings.window);
        let area = vp.area(size.0, size.1);
        let time = sh.interp.time(w);
        for path in mote_model::forgotten() {
            meshes.forget(&path);
            sh.textures.forget(&path);
        }
        meshes.begin(w);
        meshes.set_wire(view.debug.wireframe);
        let r = &w.settings.render;
        pass3d.ways = self.ways.unwrap_or(Ways { patches: r.patches, depth_error: r.depth_error });
        if pass3d.ways.patches {
            meshes.need_patches();
        }

        // Read the world.
        let (mut env, has_env) = scene3d::Env::find(w, sh);
        (env.land, env.coarse) = (self.detail.land, self.detail.coarse);
        let cam = scene3d::Camera::find(w, sh, &vp, view.camera_3d);
        let lens = cam.filter(|_| view.camera_3d.is_none()).and_then(|_| lens::Lens::find(w, sh));
        if let Some(l) = &lens {
            env.exposure *= l.light;
        }
        let k = self.detail.of(w.settings.render.scale_3d, area[2] as f32 * area[3] as f32, self.fine);
        let fit = |v: u32| ((v as f32 * k).round() as u32).clamp(1, sh.gpu.max_texture);
        let inner = (fit(area[2]), fit(area[3]));
        // Behind a menu the picture stays as it is. Now and then it is drawn all the same, for what was still being loaded.
        let as_now = cam.map(|c| DrawnAs { seen: c.view_proj, origin: c.origin, detail: self.detail, size: inner, wire: view.debug.wireframe });
        let age = self.drawn_as.filter(|(a, _)| Some(*a) == as_now).map_or(u32::MAX, |(_, n)| n);
        let keep = w.display.still && lens.is_none() && w.paused && self.ways.is_none() && age < STILL_FOR;
        self.drawn_as = as_now.map(|a| (a, if keep { age + 1 } else { 1 }));
        if !keep {
            sh.picks.clear();
        }
        let mut scene = cam.filter(|_| !keep).map(|cam| scene3d::collect(w, sh, meshes, text, cam, env.clone(), time));
        if keep {
            // The nodes of the 3D picture keep their numbers, and those of the interface come after them as before.
            sh.picks.truncate(self.picks_3d);
        } else {
            self.picks_3d = sh.picks.len();
        }
        let canvas = &mut self.canvas;
        canvas.clear();
        if cam.is_none() {
            // Behind all layers, so that bars stay black.
            let color = scene3d::clear_color(w);
            let r = Vec4::new(area[0] as f32, area[1] as f32, area[2] as f32, area[3] as f32);
            let style = Style { layer: i64::MIN, z: 0, tex: NO_TEXTURE, multiply: false, shader: DEFAULT, params: 0 };
            canvas.push(Inst::new(canvas::kind::IMAGE, 0, Affine2::IDENTITY, r, color.truncate().extend(1.0)), &style);
        }
        let view2 = vp.affine() * scene2d::camera_view(w, sh, &vp, view.camera_2d);
        let ambient = scene2d::Walk { w, sh, text, canvas, vp, view: view2, time }.run(&mut self.scene2d);
        let layers: Vec<(i64, NodeId)> = w.of_type(UILayer::ID).into_iter().map(|id| (w.node(id).i64(UILayer::layer), id)).collect();
        for list in ui {
            let id = layers.iter().find(|(l, _)| *l == list.layer).map_or(0, |(_, id)| sh.pick_id(*id));
            let owner = layers.iter().find(|(l, _)| *l == list.layer).map_or(NodeId::NONE, |(_, id)| *id);
            canvas.ui(list, vp.affine(), id, |t| match t {
                Tex::None => textures::WHITE,
                Tex::File(p) => sh.texture(w, owner, p, false),
                Tex::Page(p) => sh.page(*p, text),
            });
        }
        if view.debug != (Debug { wireframe: view.debug.wireframe, ..Default::default() }) {
            debug::Overlay { w, sh, text, canvas, vp, view: view2, cam: scene.as_ref().map(|s| s.cam), flags: view.debug }.run();
        }
        sh.textures.update_pages(&sh.gpu, text.pages());
        let flat = canvas_pass.prepare(&sh.gpu, &sh.textures, &sh.shaders2d, canvas, &canvas::Frame { size, view: view2, time: time as f32, ambient });
        self.stats = Stats { draw_calls: flat.draws, instances: flat.instances, triangles: flat.instances as u64 * 2, lights: canvas_pass.light_count(), ..Default::default() };

        // Draw.
        match (self.clock, &mut sh.gpu.stamps) {
            (Some(_), Some(s)) => self.timing.card = s.begin().or(self.timing.card),
            (Some(_), s) => *s = Stamps::new(&sh.gpu.device, &sh.gpu.queue),
            (None, s) => (*s, self.timing) = (None, Timing::default()),
        }
        let gpu = &sh.gpu;
        let mut e = gpu.encoder();
        gpu.stamp(&mut e, Moment::Start);
        drop(color_pass(&mut e, "clear", &screen.view, Some(wgpu::Color::BLACK)));
        self.drawn_3d = cam.is_some();
        self.seen = cam;
        if let Some(s) = &mut scene {
            if !self.detail.ssao {
                s.env.ssao = 0.0;
            }
            let samples = gpu.msaa(w.settings.render.msaa.min(self.detail.msaa));
            s.depth_too = lens.as_ref().is_some_and(|l| l.blurs(&s.cam));
            let r = pass3d.draw(gpu, &mut e, &sh.textures, meshes, s, inner, samples, (w.settings.render.shadow_resolution.min(self.detail.shadow_resolution), self.detail.cascades, self.detail.shadow_reach), post);
            gpu.stamp(&mut e, Moment::World);
            let focused = lens.as_ref().filter(|l| l.blurs(&s.cam)).and_then(|l| Some(glass.focus(gpu, &mut e, l, &s.cam, pass3d.color(), pass3d.depth()?)));
            let light = focused.as_ref().unwrap_or(pass3d.color());
            let plate = lens.as_ref().and_then(|l| Some((l, glass.plate(gpu, l, area)?)));
            match &plate {
                Some((l, t)) => {
                    post.finish(gpu, &mut e, &sh.textures, light, &s.env, false, time as f32, t, [0, 0, area[2], area[3]]);
                    glass.develop(gpu, &mut e, l, t, time as f32, screen, area);
                }
                None => post.finish(gpu, &mut e, &sh.textures, light, &s.env, false, time as f32, screen, area),
            }
            if lens.is_none() {
                glass.rest();
            }
            self.stats.draw_calls += r.draws;
            self.stats.instances += r.instances;
            self.stats.triangles += r.triangles;
            self.stats.lights += (s.suns.len() + s.lamps.len()) as u32;
            self.stats.shadow_triangles = r.shadow_triangles;
            self.stats.shadow_maps = r.shadow_maps;
            (self.stats.pixels, self.stats.samples) = (inner.0 * inner.1, samples);
        } else {
            gpu.stamp(&mut e, Moment::Shadows);
            gpu.stamp(&mut e, Moment::World);
            if keep {
                post.finish(gpu, &mut e, &sh.textures, pass3d.color(), &env, false, time as f32, screen, area);
            }
        }
        gpu.stamp(&mut e, Moment::Effects);
        canvas_pass.draw_lights(gpu, &mut e, &sh.textures);
        let mut blur = |e: &mut wgpu::CommandEncoder, t: &Target, sigma: f32, exact: bool| post.blur(gpu, e, t, sigma, exact);
        canvas_pass.draw(gpu, &mut e, &sh.textures, &sh.shaders2d, screen, area, false, false, &mut blur);
        if cam.is_none() && has_env && (env.bloom > 0.0 || env.vignette > 0.0 || env.contrast != 1.0 || env.saturation != 1.0) {
            // The world of a 2D game gets the same finish; interfaces in front of it do not.
            let from = std::mem::replace(screen, spare.take().unwrap_or_else(|| gpu.target("screen", size, SCREEN, 1)));
            drop(color_pass(&mut e, "clear", &screen.view, Some(wgpu::Color::BLACK)));
            post.finish(gpu, &mut e, &sh.textures, &from, &env, true, time as f32, screen, [0, 0, size.0, size.1]);
            *spare = Some(from);
        }
        let mut blur = |e: &mut wgpu::CommandEncoder, t: &Target, sigma: f32, exact: bool| post.blur(gpu, e, t, sigma, exact);
        canvas_pass.draw(gpu, &mut e, &sh.textures, &sh.shaders2d, screen, area, true, false, &mut blur);
        gpu.stamp(&mut e, Moment::End);
        gpu.queue.submit([e.finish()]);
        if let Some(s) = &mut self.e.sh.gpu.stamps {
            s.ask();
        }
        let begun = self.clock.map(|c| c());
        self.present()?;
        if let (Some(t), Some(c)) = (begun, self.clock) {
            self.timing.wait = c() - t;
        }
        Ok(self.stats)
    }

    /// Was the last 3D picture kept from the one before? See `Display::still`.
    pub fn kept_still(&self) -> bool {
        self.drawn_as.is_some_and(|(_, n)| n > 1)
    }

    fn present(&mut self) -> Result<(), String> {
        let Some(w) = &self.window else { return Ok(()) };
        let guest = w.guest;
        let w = w.face();
        if w.covered != guest {
            return Ok(());
        }
        let gpu = &self.e.sh.gpu;
        use wgpu::CurrentSurfaceTexture as T;
        let frame = match w.surface.get_current_texture() {
            T::Success(t) | T::Suboptimal(t) => t,
            // Nothing to show now: minimised or covered.
            T::Timeout | T::Occluded => return Ok(()),
            T::Outdated | T::Lost => {
                w.surface.configure(&gpu.device, &w.config);
                match w.surface.get_current_texture() {
                    T::Success(t) | T::Suboptimal(t) => t,
                    T::Lost if !gpu.is_lost() => return Err("the window's surface was lost; call Renderer::set_surface".into()),
                    _ => return Ok(()),
                }
            }
            T::Validation => return Err("the window's surface refused a new frame".into()),
        };
        let mut e = gpu.encoder();
        self.e.post.copy(gpu, &mut e, &self.e.screen, &frame.texture.create_view(&Default::default()), w.config.format);
        gpu.queue.submit([e.finish()]);
        gpu.queue.present(frame);
        Ok(())
    }

    /// The last picture.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn capture(&self) -> Result<Image, String> {
        pollster::block_on(self.capture_async())
    }
    pub async fn capture_async(&self) -> Result<Image, String> {
        let (width, height) = self.e.sh.size;
        Ok(Image { width, height, rgba: self.e.sh.gpu.read(&self.e.screen).await? })
    }

    /// A picture for a file: as the window shows it, but without the interface, with everything drawn and in another size. `draw`
    /// is told to render once or twice.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn photograph(&mut self, height: u32, mut draw: impl FnMut(&mut Renderer) -> Result<(), String>) -> Result<Image, String> {
        let (old, density, fine, detail) = (self.size(), self.density, self.fine, self.detail);
        let most = self.e.sh.gpu.max_texture as f32 / old.0.max(old.1) as f32;
        let k = (height as f32 / old.1 as f32).min(most);
        // The window keeps its size meanwhile.
        let window = self.window.take();
        // Counted in the same steps, so that as much is seen.
        (self.density, self.fine) = (density * k, 1.0);
        self.whole = true;
        self.resize((old.0 as f32 * k).round() as u32, (old.1 as f32 * k).round() as u32);
        // Shadows and pictures that are made on the way are there the second time.
        let done = draw(self).and_then(|()| draw(self)).and_then(|()| self.capture());
        self.whole = false;
        (self.density, self.fine, self.detail) = (density, fine, detail);
        self.resize(old.0, old.1);
        self.window = window;
        done
    }

    /// Node whose pixel is on top at a position in design pixels.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn pick(&mut self, x: f32, y: f32) -> Result<Option<NodeId>, String> {
        pollster::block_on(self.pick_async(x, y))
    }
    pub async fn pick_async(&mut self, x: f32, y: f32) -> Result<Option<NodeId>, String> {
        let p = Vec2::new(x, y) * self.viewport.scale + self.viewport.offset;
        let (w, h) = self.size();
        if p.x < 0.0 || p.y < 0.0 || p.x >= w as f32 || p.y >= h as f32 {
            return Ok(None);
        }
        let i = (p.y as u32 * w + p.x as u32) as usize;
        let id = self.id_buffer_async().await?[i];
        Ok(self.node_of(id))
    }

    /// Which meshes the triangles of the last picture went into, the most expensive first.
    pub fn heavy(&self) -> Vec<Heavy> {
        let mut found: HashMap<u64, Heavy> = HashMap::new();
        for c in if self.drawn_3d { &self.e.pass3d.costs[..] } else { &[] } {
            let Some(node) = self.node_of(c.pick) else { continue };
            let h = found.entry(c.mesh).or_insert_with(|| Heavy { node, whole: self.e.meshes.mesh(c.mesh).count / 3, copies: 0, triangles: 0, shadow_triangles: 0 });
            if c.shadow {
                h.shadow_triangles += c.triangles;
            } else {
                h.copies += c.copies;
                h.triangles += c.triangles;
            }
        }
        let mut all: Vec<Heavy> = found.into_values().collect();
        all.sort_by_key(|h| (std::cmp::Reverse(h.triangles + h.shadow_triangles), h.node));
        all
    }

    /// As `pick`, with the place in the world of the surface that is seen there. The place is missing for what is
    /// flat on the screen, and where the graphics device cannot tell depths.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn pick_point(&mut self, x: f32, y: f32) -> Result<Option<(NodeId, Option<Vec3>)>, String> {
        let Some(node) = self.pick(x, y)? else { return Ok(None) };
        let Some(cam) = self.seen.filter(|_| self.drawn_3d) else { return Ok(Some((node, None))) };
        let p = Vec2::new(x, y) * self.viewport.scale + self.viewport.offset;
        let Engine { sh, pass3d, .. } = &self.e;
        let Some(depth) = pass3d.id_depth().filter(|_| sh.gpu.reads_depth()) else { return Ok(Some((node, None))) };
        let bytes = pollster::block_on(sh.gpu.read(depth))?;
        let i = (p.y as usize * sh.size.0 as usize + p.x as usize) * 4;
        let z = f32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
        Ok(Some((node, (z > 0.0).then(|| cam.place(p, z)))))
    }

    /// Line of sight through a position in design pixels, for the camera of the last picture: start and direction.
    pub fn ray(&self, x: f32, y: f32) -> Option<(Vec3, Vec3)> {
        self.seen.map(|c| c.ray(Vec2::new(x, y) * self.viewport.scale + self.viewport.offset))
    }

    /// Where the last picture shows a point of the 3D world, in design pixels. `None` behind the camera.
    pub fn project(&self, p: Vec3) -> Option<Vec2> {
        Some(self.viewport.to_design(self.seen?.project(p)?.0))
    }

    /// All nodes with at least one visible pixel in the last picture, largest first.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn visible(&mut self) -> Result<Vec<Visible>, String> {
        pollster::block_on(self.visible_async())
    }
    pub async fn visible_async(&mut self) -> Result<Vec<Visible>, String> {
        let (w, _) = self.size();
        let mut found: HashMap<NodeId, (u32, [u32; 4])> = HashMap::new();
        self.id_buffer_async().await?;
        for (i, id) in self.ids.as_ref().unwrap().iter().enumerate() {
            let Some(node) = self.node_of(*id) else { continue };
            let (x, y) = (i as u32 % w, i as u32 / w);
            let (n, b) = found.entry(node).or_insert((0, [x, y, x, y]));
            *n += 1;
            *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
        }
        let vp = self.viewport;
        let total = (vp.size * vp.scale).element_product();
        let mut out: Vec<Visible> = found.into_iter().map(|(node, (pixels, b))| {
            let (lo, hi) = (vp.to_design(Vec2::new(b[0] as f32, b[1] as f32)), vp.to_design(Vec2::new(b[2] as f32 + 1.0, b[3] as f32 + 1.0)));
            Visible { node, rect: Vec4::new(lo.x, lo.y, hi.x - lo.x, hi.y - lo.y), pixels, share: pixels as f32 / total }
        }).collect();
        out.sort_by_key(|v| (std::cmp::Reverse(v.pixels), v.node));
        Ok(out)
    }

    fn node_of(&self, id: u32) -> Option<NodeId> {
        self.e.sh.picks.get((id as usize).checked_sub(1)?).copied()
    }

    /// One id per target pixel, drawn on demand from what the last frame uploaded.
    async fn id_buffer_async(&mut self) -> Result<&[u32], String> {
        if self.ids.is_none() {
            let Engine { sh, meshes, canvas_pass, pass3d, .. } = &mut self.e;
            let gpu = &sh.gpu;
            let target = gpu.target("ids", sh.size, SCREEN, 1);
            let mut e = gpu.encoder();
            drop(color_pass(&mut e, "clear", &target.view, Some(wgpu::Color::TRANSPARENT)));
            let area = self.viewport.area(sh.size.0, sh.size.1);
            if self.drawn_3d {
                pass3d.draw_ids(gpu, &mut e, meshes, &target, area);
            }
            for front in [false, true] {
                canvas_pass.draw(gpu, &mut e, &sh.textures, &sh.shaders2d, &target, area, front, true, &mut |_, t, _, _| t.view.clone());
            }
            gpu.queue.submit([e.finish()]);
            let bytes = gpu.read(&target).await?;
            self.ids = Some(bytes.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect());
        }
        Ok(self.ids.as_ref().unwrap())
    }

    /// Wait until the graphics device has done everything it was given.
    pub fn wait(&self) {
        let _ = self.e.sh.gpu.device.poll(wgpu::PollType::wait_indefinitely());
    }

    /// Take the device away, to test recovery.
    #[doc(hidden)]
    pub fn lose_device(&self) {
        self.e.sh.gpu.device.destroy();
        let _ = self.e.sh.gpu.device.poll(wgpu::PollType::wait_indefinitely());
    }
}

/// PNG file of a picture.
pub fn encode_png(i: &Image) -> Result<Vec<u8>, String> {
    let mut out = std::io::Cursor::new(vec![]);
    image::write_buffer_with_format(&mut out, &i.rgba, i.width, i.height, image::ExtendedColorType::Rgba8, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

fn present_mode(vsync: bool) -> wgpu::PresentMode {
    if vsync { wgpu::PresentMode::AutoVsync } else { wgpu::PresentMode::AutoNoVsync }
}

fn configure(gpu: &Gpu, surface: &wgpu::Surface, width: u32, height: u32, vsync: bool) -> Result<wgpu::SurfaceConfiguration, String> {
    let caps = surface.get_capabilities(&gpu.adapter);
    let mut config = surface.get_default_config(&gpu.adapter, width.clamp(1, gpu.max_texture), height.clamp(1, gpu.max_texture)).ok_or("this window cannot be drawn to with the graphics adapter")?;
    // The picture is sRGB encoded already, so a plain format shows it as it is.
    if let Some(f) = caps.formats.iter().find(|f| matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm)) {
        config.format = *f;
    }
    config.present_mode = present_mode(vsync);
    surface.configure(&gpu.device, &config);
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::Detail;

    #[test]
    fn more_pixels_than_the_window_has_are_only_for_fast_computers() {
        let (full, uhd) = (1920.0 * 1080.0, 3840.0 * 2160.0);
        assert_eq!(Detail::LEVELS[0].of(1.5, full, 1.0), 1.5);
        assert_eq!(Detail::LEVELS[0].of(1.5, uhd, 1.0), 1.0);
        assert_eq!(Detail::LEVELS[1].of(1.5, full, 1.0), 1.0);
        assert_eq!(Detail::LEVELS[4].of(1.5, full, 1.0), 0.6);
        assert_eq!(Detail::LEVELS[2].of(0.5, full, 1.0), 0.4);
        // A Retina screen: no more than one and a half for each pixel of the system, and less from there.
        let retina = 3024.0 * 1898.0;
        assert_eq!(Detail::LEVELS[0].of(1.5, retina, 2.0), 0.75);
        assert_eq!(Detail::LEVELS[1].of(1.0, retina, 2.0), 0.75);
        assert!((Detail::LEVELS[4].of(1.5, retina, 2.0) - 0.45).abs() < 1e-5);
        assert_eq!(Detail::LEVELS[0].of(1.5, full, 1.25), 1.5, "a system that only writes larger");
    }
}
