//! Project shaders (WGSL): composing them with the engine's part, checking them, and reporting
//! errors with the project's own file and line.

use mote_core::{NodeId, World};
use mote_model::Param;
use std::collections::HashMap;
use std::sync::Arc;
use wgpu::naga;

/// Engine source that surrounds a project shader. `USER` in it is replaced.
pub struct Template {
    pub source: &'static str,
    /// Used when there is no project shader.
    pub default: &'static str,
    /// The function a project shader must have.
    pub entry: &'static str,
}

/// 2D nodes, and 3D surfaces.
pub const CANVAS: Template = Template {
    source: include_str!("shaders/canvas.wgsl"),
    default: "fn fragment(in: FragmentIn, color: vec4<f32>) -> vec4<f32> { return color; }",
    entry: "fn fragment(in: FragmentIn, color: vec4<f32>) -> vec4<f32>",
};
pub const MESH: Template = Template {
    source: concat!(include_str!("shaders/scene.wgsl"), include_str!("shaders/mesh.wgsl")),
    default: "fn surface(in: SurfaceIn, base: Surface) -> Surface { return base; }",
    entry: "fn surface(in: SurfaceIn, base: Surface) -> Surface",
};

pub type ShaderId = u32;
/// The engine's own shading.
pub const DEFAULT: ShaderId = 0;

struct Loaded {
    module: wgpu::ShaderModule,
    path: Arc<str>,
    types: String,
    /// Asks how far away the solid things behind it are.
    depth: bool,
    /// Thins out in front of what should stay in sight.
    veil: bool,
    /// Shows a mirror image of the scene.
    mirror: bool,
    /// Metres by which `displace` moves a vertex at most, 0 without one. A shader says it with `const moves_at_most = 0.3;`.
    moves: f32,
}

/// Compiled variants of one template. A variant is a file plus the types of its parameters.
pub struct Shaders {
    template: Template,
    list: Vec<Loaded>,
    by_key: HashMap<(Arc<str>, String), ShaderId>,
    /// Pipelines made from a shader id are stale when its version changed.
    versions: Vec<u32>,
}

/// `struct Params` with one 16 byte slot per value, in the order of their names.
fn param_struct(params: &[(String, Param)]) -> String {
    if params.is_empty() {
        return "struct Params { unused: vec4<f32> }".into();
    }
    format!("struct Params {{ {} }}", params.iter().map(|(n, p)| format!("@size(16) @align(16) {n}: {}", p.wgsl_type())).collect::<Vec<_>>().join(", "))
}

pub fn param_data(params: &[(String, Param)]) -> [[f32; 4]; 16] {
    let mut out = [[0.0; 4]; 16];
    for (o, (_, p)) in out.iter_mut().zip(params) {
        *o = p.vec4().to_array();
    }
    out
}

impl Shaders {
    pub fn new(device: &wgpu::Device, template: Template) -> Shaders {
        let src = compose(&template, &param_struct(&[]), template.default);
        if let Err((line, e)) = check(&src) {
            panic!("engine shader, line {line}: {e}\n{}", src.lines().nth(line.saturating_sub(1)).unwrap_or(""));
        }
        let module = compile(device, &src);
        Shaders { template, list: vec![Loaded { module, path: "".into(), types: String::new(), depth: false, veil: false, mirror: false, moves: 0.0 }], by_key: HashMap::new(), versions: vec![0] }
    }

    pub fn module(&self, id: ShaderId) -> &wgpu::ShaderModule {
        &self.list[id as usize].module
    }
    pub fn reads_depth(&self, id: ShaderId) -> bool {
        self.list[id as usize].depth
    }
    pub fn mirrors(&self, id: ShaderId) -> bool {
        self.list[id as usize].mirror
    }
    /// Metres by which it may move vertices at most.
    pub fn moves(&self, id: ShaderId) -> f32 {
        self.list[id as usize].moves
    }
    pub fn veils(&self, id: ShaderId) -> bool {
        self.list[id as usize].veil
    }
    pub fn version(&self, id: ShaderId) -> u32 {
        self.versions[id as usize]
    }

    /// File and parameters of a variant.
    pub fn named(&self, id: ShaderId) -> (&str, &str) {
        let l = &self.list[id as usize];
        (&l.path, &l.types)
    }
    pub fn find(&self, path: &str, types: &str) -> Option<ShaderId> {
        if path.is_empty() {
            return Some(DEFAULT);
        }
        self.by_key.iter().find(|((p, t), _)| **p == *path && t == types).map(|x| *x.1).filter(|id| *id != DEFAULT)
    }

    /// Compile variants, given by file and parameters, on several threads. Those with mistakes are left for `load`, which reports them.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn prepare(&mut self, device: &wgpu::Device, w: &World, kinds: &[(&str, &str)], step: &(dyn Fn() + Sync)) {
        let sources: Vec<_> = kinds.iter().filter(|(p, t)| self.find(p, t).is_none()).filter_map(|(p, t)| Some((*p, *t, source(w, p).ok()?))).collect();
        let made = crate::pass3d::together(&sources, |(path, types, user)| {
            let made = make(&self.template, device, path, types, user).ok();
            step();
            made
        });
        for ((path, types, _), made) in sources.iter().zip(made) {
            let Some((module, [depth, veil, mirror], moves)) = made else { continue };
            let path: Arc<str> = (*path).into();
            self.list.push(Loaded { module, path: path.clone(), types: types.to_string(), depth, veil, mirror, moves });
            self.versions.push(0);
            self.by_key.insert((path, types.to_string()), self.list.len() as ShaderId - 1);
        }
    }

    /// Variant for a project file. When it does not compile, the error is reported once and
    /// the last working version, or the default shading, stays in use.
    pub fn load(&mut self, device: &wgpu::Device, w: &World, path: &Arc<str>, params: &[(String, Param)], errors: &mut Vec<String>) -> ShaderId {
        if path.is_empty() {
            return DEFAULT;
        }
        let types = param_struct(params);
        let key = (path.clone(), types);
        if let Some(id) = self.by_key.get(&key) {
            return *id;
        }
        let (path, types) = &key;
        let old = self.list.iter().position(|l| l.path == *path && l.types == *types);
        let id = match source(w, path).and_then(|user| make(&self.template, device, path, types, &user)) {
            Ok((module, [depth, veil, mirror], moves)) => {
                let new = Loaded { module, path: path.clone(), types: types.clone(), depth, veil, mirror, moves };
                match old {
                    Some(i) => {
                        self.list[i] = new;
                        self.versions[i] += 1;
                        i
                    }
                    None => {
                        self.list.push(new);
                        self.versions.push(0);
                        self.list.len() - 1
                    }
                }
            }
            Err(e) => {
                errors.push(e);
                old.unwrap_or(0)
            }
        };
        self.by_key.insert(key, id as ShaderId);
        id as ShaderId
    }

    /// Compile a changed file again when it is next used.
    pub fn invalidate(&mut self, path: &str) {
        // A file that is no material's shader may be included by any of them.
        let shared = path.ends_with(".wgsl") && !self.by_key.keys().any(|(p, _)| &**p == path);
        self.by_key.retain(|(p, _), _| !path.is_empty() && !shared && &**p != path);
    }
}

/// The text of a project shader with what it includes.
fn source(w: &World, path: &str) -> Result<String, String> {
    let bytes = w.assets.read(path).ok_or_else(|| {
        let files = w.assets.list();
        let hint = mote_core::registry::suggest(path, files.iter().map(String::as_str).filter(|f| f.ends_with(".wgsl"))).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
        format!("shader `{path}` not found.{hint}")
    })?;
    let user = std::str::from_utf8(&bytes).map_err(|_| format!("{path}: not UTF-8 text"))?;
    with_includes(path, user, &|p| w.assets.read(p).and_then(|b| String::from_utf8(b.to_vec()).ok()))
}

/// Compiled; whether it asks for the depth behind it, whether it thins out, whether it mirrors the scene, and how far it moves vertices.
fn make(t: &Template, device: &wgpu::Device, path: &str, types: &str, user: &str) -> Result<(wgpu::ShaderModule, [bool; 3], f32), String> {
    let src = checked(t, types, path, user)?;
    let mirror = user.contains(".mirror");
    let said = || user.split_once("const moves_at_most = ")?.1.split_once(';')?.0.trim().parse().ok();
    let moves = if user.contains("fn displace(") { said().unwrap_or(f32::INFINITY) } else { 0.0 };
    Ok((compile(device, &src), [mirror || user.contains("scene_depth(") || user.contains("distance_behind("), user.contains(".veil"), mirror], moves))
}

/// Puts files named by lines such as `#include "shaders/shared.wgsl"` behind the text, so that its own lines
/// keep their numbers. Included files may include others; each comes once.
pub fn with_includes(path: &str, user: &str, read: &dyn Fn(&str) -> Option<String>) -> Result<String, String> {
    let mut seen: Vec<String> = vec![];
    let mut out = String::new();
    let mut rest = vec![(path.to_string(), user.to_string())];
    while let Some((from, text)) = rest.pop() {
        for (i, line) in text.lines().enumerate() {
            if let Some(name) = line.trim().strip_prefix("#include") {
                let name = name.trim().trim_matches('"').to_string();
                if !seen.contains(&name) {
                    let more = read(&name).ok_or_else(|| format!("{from}:{}: `{name}` to include not found", i + 1))?;
                    seen.push(name.clone());
                    rest.push((name, more));
                }
                out.push_str("//");
            }
            out.push_str(line);
            out.push('\n');
        }
    }
    Ok(out)
}

/// The complete source for a project shader that is correct.
fn checked(t: &Template, types: &str, path: &str, user: &str) -> Result<String, String> {
    if !user.contains(t.entry.split('(').next().unwrap()) {
        return Err(format!("{path}: missing `{}`", t.entry));
    }
    let src = compose(t, types, user);
    check(&src).map_err(|(line, e)| {
        let first = src[..src.find(user).unwrap_or(0)].matches('\n').count();
        match line.checked_sub(first) {
            Some(n @ 1..) if n <= user.lines().count() => format!("{path}:{n}: {e}\n    {}", user.lines().nth(n - 1).unwrap_or("").trim()),
            _ => format!("{path}: {e} (where the engine calls it; expected `{}`)", t.entry),
        }
    })?;
    Ok(src)
}

/// Check the text of a project shader without a graphics device. `params` are the ones that a
/// material gives it.
pub fn check_shader(path: &str, user: &str, params: &[(String, Param)]) -> Result<(), String> {
    let has = |t: &Template| user.contains(t.entry.split('(').next().unwrap());
    if !has(&CANVAS) && !has(&MESH) {
        return Err(format!("{path}: missing `{}` for 2D or `{}` for 3D", CANVAS.entry, MESH.entry));
    }
    checked(if has(&CANVAS) { &CANVAS } else { &MESH }, &param_struct(params), path, user).map(drop)
}

fn compose(t: &Template, types: &str, user: &str) -> String {
    // Most shaders leave `displace` out; it then does nothing.
    let displace = if t.source.contains("displace(") && !user.contains("fn displace(") { "fn displace(position: vec3<f32>, normal: vec3<f32>, uv: vec2<f32>, time: f32) -> vec3<f32> { return position; }\n" } else { "" };
    t.source.replace("//PARAMS", types).replace("//USER", &format!("{user}\n{displace}const READS_SHOWN: bool = {};\n", user.contains("shown.")))
}

/// Line and message of the first error.
fn check(src: &str) -> Result<(), (usize, String)> {
    let module = naga::front::wgsl::parse_str(src).map_err(|e| (e.location(src).map_or(0, |l| l.line_number as usize), e.message().to_string()))?;
    let mut v = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty());
    v.validate(&module).map_err(|e| {
        let mut msg = e.as_inner().to_string();
        let mut cause = std::error::Error::source(e.as_inner());
        while let Some(c) = cause {
            msg += &format!(": {c}");
            cause = c.source();
        }
        // The last span is the innermost and most exact.
        (e.spans().last().map_or(0, |(s, _)| s.location(src).line_number as usize), msg)
    })?;
    Ok(())
}

fn compile(device: &wgpu::Device, src: &str) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(src.into()) })
}

/// An engine shader without a project part.
pub fn engine_module(device: &wgpu::Device, src: &str) -> wgpu::ShaderModule {
    if let Err((line, e)) = check(src) {
        panic!("engine shader, line {line}: {e}\n{}", src.lines().nth(line.saturating_sub(1)).unwrap_or(""));
    }
    compile(device, src)
}

/// Problems found while drawing. The world is read-only here, so the host logs them.
#[derive(Default)]
pub struct Problems {
    seen: std::collections::HashSet<String>,
    pub new: Vec<(NodeId, String)>,
}

impl Problems {
    pub fn add(&mut self, node: NodeId, errors: &mut Vec<String>) {
        for e in errors.drain(..) {
            if self.seen.insert(e.clone()) {
                self.new.push((node, e));
            }
        }
    }
    /// Report again after a file changed.
    pub fn forget(&mut self, path: &str) {
        self.seen.retain(|e| !path.is_empty() && !e.contains(path));
    }
}

#[cfg(test)]
mod tests {
    use super::with_includes;

    #[test]
    fn includes_come_once_and_behind_the_text() {
        let read = |p: &str| match p { "a.wgsl" => Some("#include \"b.wgsl\"\nfn a() {}".to_string()), "b.wgsl" => Some("fn b() {}".to_string()), _ => None };
        let all = with_includes("x.wgsl", "#include \"a.wgsl\"\n#include \"b.wgsl\"\nfn x() {}", &read).unwrap();
        assert_eq!(all.lines().nth(2), Some("fn x() {}"), "{all}");
        assert_eq!((all.matches("fn a()").count(), all.matches("fn b()").count()), (1, 1), "{all}");
        assert_eq!(with_includes("x.wgsl", "\n#include \"c.wgsl\"", &read).unwrap_err(), "x.wgsl:2: `c.wgsl` to include not found");
    }
}
