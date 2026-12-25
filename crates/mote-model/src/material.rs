//! The material that both glTF files and `material` resources turn into.

use glam::{Vec2, Vec3, Vec4};
use mote_core::resources::resource_def;
use mote_core::value::parse_color;
use mote_core::{glam, Value};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Transparency {
    #[default]
    Opaque,
    Mask,
    Blend,
    Add,
}

/// Colors are linear. Textures are project files, or `models/a.glb#image:2` inside a model.
#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    pub name: String,
    pub albedo: Vec4,
    pub albedo_texture: Arc<str>,
    pub metallic: f32,
    pub roughness: f32,
    pub metallic_roughness_texture: Arc<str>,
    pub normal_texture: Arc<str>,
    pub normal_scale: f32,
    pub occlusion_texture: Arc<str>,
    pub emission: Vec3,
    pub emission_texture: Arc<str>,
    pub transparency: Transparency,
    pub alpha_cutoff: f32,
    pub unshaded: bool,
    /// Most light of all lamps together, 0 for no limit.
    pub lamp_limit: f32,
    pub double_sided: bool,
    pub uv_scale: Vec2,
    pub uv_offset: Vec2,
    pub triplanar: bool,
    pub nearest: bool,
    pub shader: Arc<str>,
    pub params: Vec<(String, Param)>,
    /// Only `shader` and `params` count, on top of what the file of the model says.
    pub keep: bool,
}

impl Default for Material {
    fn default() -> Self {
        Material::from_value(&Value::Nil).unwrap()
    }
}

pub fn to_linear(c: Vec4) -> Vec4 {
    let f = |x: f32| if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) };
    Vec4::new(f(c.x), f(c.y), f(c.z), c.w)
}

impl Material {
    /// From a checked `material` resource; missing fields take the declared defaults.
    pub fn from_value(v: &Value) -> Result<Material, String> {
        let def = resource_def("material").expect("declared");
        let f = |n: &str| def.field(v, n);
        let tex = |n: &str| -> Arc<str> { f(n).as_str().into() };
        let albedo = to_linear(f("albedo").as_vec4());
        let transparency = match v.field("transparency").as_str() {
            "" if albedo.w < 1.0 => Transparency::Blend,
            "" | "opaque" => Transparency::Opaque,
            "mask" => Transparency::Mask,
            "blend" => Transparency::Blend,
            "add" => Transparency::Add,
            x => return Err(format!("material: transparency must be opaque, mask, blend or add, got \"{x}\"")),
        };
        let nearest = match f("filter").as_str() {
            "linear" => false,
            "nearest" => true,
            x => return Err(format!("material: filter must be linear or nearest, got \"{x}\"")),
        };
        Ok(Material {
            name: String::new(),
            albedo,
            albedo_texture: tex("albedo_texture"),
            metallic: f("metallic").as_f32(),
            roughness: f("roughness").as_f32(),
            metallic_roughness_texture: tex("metallic_roughness_texture"),
            normal_texture: tex("normal_texture"),
            normal_scale: f("normal_scale").as_f32(),
            occlusion_texture: "".into(),
            emission: to_linear(f("emission").as_vec4()).truncate() * f("emission_energy").as_f32(),
            emission_texture: tex("emission_texture"),
            transparency,
            alpha_cutoff: f("alpha_cutoff").as_f32(),
            unshaded: f("unshaded").as_bool(),
            lamp_limit: f("lamp_limit").as_f32(),
            double_sided: f("double_sided").as_bool(),
            uv_scale: f("uv_scale").as_vec2(),
            uv_offset: f("uv_offset").as_vec2(),
            triplanar: f("triplanar").as_bool(),
            nearest,
            shader: tex("shader"),
            params: params(v.field("params"), true)?,
            keep: f("keep").as_bool(),
        })
    }
    /// This material of a node on a part whose file says `file`.
    pub fn on(&self, file: &Material) -> Material {
        if !self.keep { return self.clone(); }
        Material { shader: self.shader.clone(), params: self.params.clone(), lamp_limit: self.lamp_limit, ..file.clone() }
    }
}

/// A value passed to a project shader.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Param {
    Float(f32),
    Vec2(Vec2),
    Vec3(Vec3),
    Vec4(Vec4),
}

impl Param {
    pub fn wgsl_type(self) -> &'static str {
        match self {
            Param::Float(_) => "f32",
            Param::Vec2(_) => "vec2<f32>",
            Param::Vec3(_) => "vec3<f32>",
            Param::Vec4(_) => "vec4<f32>",
        }
    }
    pub fn vec4(self) -> Vec4 {
        match self {
            Param::Float(x) => Vec4::new(x, 0.0, 0.0, 0.0),
            Param::Vec2(v) => v.extend(0.0).extend(0.0),
            Param::Vec3(v) => v.extend(0.0),
            Param::Vec4(v) => v,
        }
    }
}

/// Shader parameters by name. Colors become linear when `linear`, as 3D shading needs.
pub fn params(v: &Value, linear: bool) -> Result<Vec<(String, Param)>, String> {
    let map = v.as_map().cloned().unwrap_or_default();
    if map.len() > 16 {
        return Err(format!("params: {} values, at most 16 are possible", map.len()));
    }
    let color = |c: Vec4| Param::Vec4(if linear { to_linear(c) } else { c });
    map.iter()
        .map(|(k, v)| {
            let ident = k.starts_with(|c: char| c.is_ascii_alphabetic()) && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            if !ident {
                return Err(format!("params: `{k}` is not a usable name; use letters, digits and _"));
            }
            let l: Vec<f32> = v.as_list().iter().map(Value::as_f32).collect();
            let p = match (v, l.as_slice()) {
                (Value::Float(_) | Value::Int(_) | Value::Bool(_), _) => Param::Float(v.as_f32()),
                (Value::Vec2(x), _) => Param::Vec2(*x),
                (Value::Vec3(x), _) => Param::Vec3(*x),
                (Value::Vec4(x), _) => Param::Vec4(*x),
                (Value::Color(c), _) => color(*c),
                (_, [x, y]) => Param::Vec2(Vec2::new(*x, *y)),
                (_, [x, y, z]) => Param::Vec3(Vec3::new(*x, *y, *z)),
                (_, [x, y, z, w]) => Param::Vec4(Vec4::new(*x, *y, *z, *w)),
                (Value::Str(s), _) if parse_color(s).is_some() => color(parse_color(s).unwrap()),
                _ => return Err(format!("params: `{k}` must be a number, a color, or a list of 2 to 4 numbers, got {}", v.to_json())),
            };
            Ok((k.clone(), p))
        })
        .collect()
}
