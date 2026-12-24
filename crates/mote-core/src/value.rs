//! `Value`: the one dynamic type used for properties, signal arguments, method calls,
//! scene files, snapshots, the agent protocol and the C# bridge.

use glam::{Mat4, Quat, Vec2, Vec3, Vec4};
use serde_json::{json, Map as JsonMap, Value as Json};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Handle of a live node. Slot and generation, so a stale handle never aliases a new node.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Debug, serde::Serialize, serde::Deserialize)]
pub struct NodeId(pub u64);

impl NodeId {
    pub const NONE: NodeId = NodeId(0);
    pub fn new(slot: u32, generation: u32) -> Self {
        NodeId((generation as u64) << 32 | slot as u64)
    }
    pub fn slot(self) -> usize {
        (self.0 & 0xffff_ffff) as usize
    }
    pub fn is_none(self) -> bool {
        self.0 == 0
    }
}

/// Declared type of a property, argument or return value.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Ty {
    Nil,
    Bool,
    Int,
    Float,
    Str,
    Vec2,
    Vec3,
    Vec4,
    Quat,
    Color,
    /// Path of a project file, relative to the project root. Stored as a string.
    Asset,
    /// Path to a node, relative to the owning node. Stored as a string.
    Path,
    Node,
    List,
    Map,
    Any,
}

impl Ty {
    pub fn name(self) -> &'static str {
        match self {
            Ty::Nil => "nil",
            Ty::Bool => "bool",
            Ty::Int => "int",
            Ty::Float => "float",
            Ty::Str => "string",
            Ty::Vec2 => "vec2",
            Ty::Vec3 => "vec3",
            Ty::Vec4 => "vec4",
            Ty::Quat => "quat",
            Ty::Color => "color",
            Ty::Asset => "asset",
            Ty::Path => "path",
            Ty::Node => "node",
            Ty::List => "list",
            Ty::Map => "map",
            Ty::Any => "any",
        }
    }
    pub fn parse(s: &str) -> Option<Ty> {
        [
            Ty::Nil, Ty::Bool, Ty::Int, Ty::Float, Ty::Str, Ty::Vec2, Ty::Vec3, Ty::Vec4, Ty::Quat, Ty::Color,
            Ty::Asset, Ty::Path, Ty::Node, Ty::List, Ty::Map, Ty::Any,
        ]
        .into_iter()
        .find(|t| t.name() == s)
    }
    /// How a value of this type is written in scene files and agent commands.
    pub fn syntax(self) -> &'static str {
        match self {
            Ty::Nil => "null",
            Ty::Bool => "true | false",
            Ty::Int => "12",
            Ty::Float => "1.5",
            Ty::Str => "\"text\"",
            Ty::Vec2 => "[x, y]",
            Ty::Vec3 => "[x, y, z]",
            Ty::Vec4 => "[x, y, z, w]",
            Ty::Quat => "[x, y, z, w]",
            Ty::Color => "\"#rrggbb\", \"#rrggbbaa\", a CSS color name, or [r, g, b, a] in 0..1",
            Ty::Asset => "\"art/player.png\"",
            Ty::Path => "\"../Player/Sprite\"",
            Ty::Node => "\"/root/Level/Player\" or \"#slot:generation\"",
            Ty::List => "[...]",
            Ty::Map => "{...}",
            Ty::Any => "any JSON value",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub enum Value {
    #[default]
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(Arc<str>),
    Vec2(Vec2),
    Vec3(Vec3),
    Vec4(Vec4),
    Quat(Quat),
    /// Linear multiplication happens in the renderer; stored as sRGB 0..1 with straight alpha.
    Color(Vec4),
    Node(NodeId),
    List(Arc<Vec<Value>>),
    Map(Arc<BTreeMap<String, Value>>),
}

impl PartialEq for Value {
    fn eq(&self, o: &Value) -> bool {
        use Value::*;
        match (self, o) {
            (Nil, Nil) => true,
            (Bool(a), Bool(b)) => a == b,
            (Int(a), Int(b)) => a == b,
            (Float(a), Float(b)) => a == b,
            (Str(a), Str(b)) => a == b,
            (Vec2(a), Vec2(b)) => a == b,
            (Vec3(a), Vec3(b)) => a == b,
            (Vec4(a), Vec4(b)) | (Color(a), Color(b)) => a == b,
            (Quat(a), Quat(b)) => a == b,
            (Node(a), Node(b)) => a == b,
            // Shared parts need no look inside: large data in which one entry changed is compared in no time.
            (List(a), List(b)) => Arc::ptr_eq(a, b) || a == b,
            (Map(a), Map(b)) => Arc::ptr_eq(a, b) || a == b,
            _ => false,
        }
    }
}

macro_rules! from_impl {
    ($($t:ty => $v:ident $(, $conv:expr)?;)*) => {$(
        impl From<$t> for Value { fn from(x: $t) -> Value { from_impl!(@ $v x $(, $conv)?) } }
    )*};
    (@ $v:ident $x:ident) => { Value::$v($x) };
    (@ $v:ident $x:ident, $c:expr) => { Value::$v($c($x)) };
}
from_impl! {
    bool => Bool; i64 => Int; f64 => Float; Vec2 => Vec2; Vec3 => Vec3; Vec4 => Vec4; Quat => Quat; NodeId => Node;
    i32 => Int, |x| x as i64; u32 => Int, |x| x as i64; usize => Int, |x| x as i64; f32 => Float, |x| x as f64;
    &str => Str, |x: &str| Arc::from(x); String => Str, |x: String| Arc::from(x.as_str()); &String => Str, |x: &String| Arc::from(x.as_str());
    Vec<Value> => List, Arc::new; BTreeMap<String, Value> => Map, Arc::new;
}

/// `Value::Color` from 8-bit channels. Used by node defaults.
pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Value {
    Value::Color(Vec4::new(r, g, b, a))
}

impl Value {
    pub fn ty(&self) -> Ty {
        match self {
            Value::Nil => Ty::Nil,
            Value::Bool(_) => Ty::Bool,
            Value::Int(_) => Ty::Int,
            Value::Float(_) => Ty::Float,
            Value::Str(_) => Ty::Str,
            Value::Vec2(_) => Ty::Vec2,
            Value::Vec3(_) => Ty::Vec3,
            Value::Vec4(_) => Ty::Vec4,
            Value::Quat(_) => Ty::Quat,
            Value::Color(_) => Ty::Color,
            Value::Node(_) => Ty::Node,
            Value::List(_) => Ty::List,
            Value::Map(_) => Ty::Map,
        }
    }

    pub fn as_bool(&self) -> bool {
        match self {
            Value::Bool(b) => *b,
            Value::Int(i) => *i != 0,
            Value::Float(f) => *f != 0.0,
            Value::Nil => false,
            Value::Node(n) => !n.is_none(),
            _ => true,
        }
    }
    pub fn as_i64(&self) -> i64 {
        match self {
            Value::Int(i) => *i,
            Value::Float(f) => *f as i64,
            Value::Bool(b) => *b as i64,
            _ => 0,
        }
    }
    pub fn as_f64(&self) -> f64 {
        match self {
            Value::Float(f) => *f,
            Value::Int(i) => *i as f64,
            Value::Bool(b) => *b as i64 as f64,
            _ => 0.0,
        }
    }
    pub fn as_f32(&self) -> f32 {
        self.as_f64() as f32
    }
    pub fn as_str(&self) -> &str {
        match self {
            Value::Str(s) => s,
            _ => "",
        }
    }
    pub fn as_vec2(&self) -> Vec2 {
        match self {
            Value::Vec2(v) => *v,
            Value::Vec3(v) => v.truncate(),
            Value::Float(_) | Value::Int(_) => Vec2::splat(self.as_f32()),
            _ => Vec2::ZERO,
        }
    }
    pub fn as_vec3(&self) -> Vec3 {
        match self {
            Value::Vec3(v) => *v,
            Value::Vec2(v) => v.extend(0.0),
            Value::Vec4(v) | Value::Color(v) => v.truncate(),
            Value::Float(_) | Value::Int(_) => Vec3::splat(self.as_f32()),
            _ => Vec3::ZERO,
        }
    }
    /// Also reads colors.
    pub fn as_vec4(&self) -> Vec4 {
        match self {
            Value::Vec4(v) | Value::Color(v) => *v,
            Value::Quat(q) => Vec4::from(*q),
            _ => Vec4::ZERO,
        }
    }
    pub fn as_quat(&self) -> Quat {
        match self {
            Value::Quat(q) => *q,
            Value::Vec4(v) => Quat::from_vec4(*v),
            _ => Quat::IDENTITY,
        }
    }
    pub fn as_node(&self) -> NodeId {
        match self {
            Value::Node(n) => *n,
            _ => NodeId::NONE,
        }
    }
    pub fn as_list(&self) -> &[Value] {
        match self {
            Value::List(l) => l,
            _ => &[],
        }
    }
    pub fn as_map(&self) -> Option<&BTreeMap<String, Value>> {
        match self {
            Value::Map(m) => Some(m),
            _ => None,
        }
    }
    /// Field of a map value; `Nil` when absent.
    pub fn field(&self, key: &str) -> &Value {
        const NIL: Value = Value::Nil;
        static NIL_REF: Value = NIL;
        self.as_map().and_then(|m| m.get(key)).unwrap_or(&NIL_REF)
    }

    /// Human and agent readable form. Vectors are arrays, colors `#rrggbbaa`, nodes `#slot:gen`.
    pub fn to_json(&self) -> Json {
        let f = |x: f32| num(x as f64, true);
        match self {
            Value::Nil => Json::Null,
            Value::Bool(b) => json!(b),
            Value::Int(i) => json!(i),
            Value::Float(x) => num(*x, false),
            Value::Str(s) => json!(&**s),
            Value::Vec2(v) => json!([f(v.x), f(v.y)]),
            Value::Vec3(v) => json!([f(v.x), f(v.y), f(v.z)]),
            Value::Vec4(v) => json!([f(v.x), f(v.y), f(v.z), f(v.w)]),
            Value::Quat(q) => json!([f(q.x), f(q.y), f(q.z), f(q.w)]),
            Value::Color(c) => {
                if c.min_element() < 0.0 || c.max_element() > 1.0 {
                    return json!([f(c.x), f(c.y), f(c.z), f(c.w)]);
                }
                let b = |x: f32| (x * 255.0).round() as u8;
                if b(c.w) == 255 {
                    json!(format!("#{:02x}{:02x}{:02x}", b(c.x), b(c.y), b(c.z)))
                } else {
                    json!(format!("#{:02x}{:02x}{:02x}{:02x}", b(c.x), b(c.y), b(c.z), b(c.w)))
                }
            }
            Value::Node(n) if n.is_none() => Json::Null,
            Value::Node(n) => json!(format!("#{}:{}", n.slot(), n.0 >> 32)),
            Value::List(l) => Json::Array(l.iter().map(Value::to_json).collect()),
            Value::Map(m) => Json::Object(m.iter().map(|(k, v)| (k.clone(), v.to_json())).collect::<JsonMap<_, _>>()),
        }
    }

    /// Untyped reading of JSON. Arrays stay lists; use [`Value::coerce`] to apply a declared type.
    pub fn from_json(j: &Json) -> Value {
        match j {
            Json::Null => Value::Nil,
            Json::Bool(b) => Value::Bool(*b),
            Json::Number(n) => match n.as_i64() {
                Some(i) => Value::Int(i),
                None => Value::Float(n.as_f64().unwrap_or(0.0)),
            },
            Json::String(s) => s.as_str().into(),
            Json::Array(a) => a.iter().map(Value::from_json).collect::<Vec<_>>().into(),
            Json::Object(o) => o.iter().map(|(k, v)| (k.clone(), Value::from_json(v))).collect::<BTreeMap<_, _>>().into(),
        }
    }

    /// Convert to the declared type, or explain what was expected. Never guesses silently.
    pub fn coerce(self, ty: Ty) -> Result<Value, String> {
        if self.ty() == ty || ty == Ty::Any {
            return Ok(self);
        }
        let fail = |v: &Value| Err(format!("expected {} written as {}, got {}", ty.name(), ty.syntax(), v.to_json()));
        let nums = |v: &Value| -> Option<Vec<f32>> {
            v.as_list().iter().map(|x| matches!(x, Value::Int(_) | Value::Float(_)).then(|| x.as_f32())).collect()
        };
        Ok(match (&self, ty) {
            (Value::Int(i), Ty::Float) => Value::Float(*i as f64),
            (Value::Float(f), Ty::Int) if f.fract() == 0.0 => Value::Int(*f as i64),
            (Value::Str(_), Ty::Asset | Ty::Path) => self,
            (Value::Nil, Ty::Asset | Ty::Path | Ty::Str) => "".into(),
            (Value::Nil, Ty::Node) => Value::Node(NodeId::NONE),
            (Value::Nil, Ty::Map) => BTreeMap::new().into(),
            (Value::Nil, Ty::List) => Vec::new().into(),
            (Value::Str(s), Ty::Color) => match parse_color(s) {
                Some(c) => Value::Color(c),
                None => return fail(&self),
            },
            (Value::Vec4(v), Ty::Color) => Value::Color(*v),
            (Value::Vec4(v), Ty::Quat) => Value::Quat(Quat::from_vec4(*v)),
            (Value::Str(s), Ty::Node) => match parse_node_ref(s) {
                Some(n) => Value::Node(n),
                None => return fail(&self),
            },
            (Value::List(_), Ty::Vec2 | Ty::Vec3 | Ty::Vec4 | Ty::Quat | Ty::Color) => match (nums(&self).as_deref(), ty) {
                (Some([x, y]), Ty::Vec2) => Vec2::new(*x, *y).into(),
                (Some([x, y, z]), Ty::Vec3) => Vec3::new(*x, *y, *z).into(),
                (Some([x, y, z, w]), Ty::Vec4) => Vec4::new(*x, *y, *z, *w).into(),
                (Some([x, y, z, w]), Ty::Quat) => Quat::from_xyzw(*x, *y, *z, *w).normalize().into(),
                (Some([x, y, z, w]), Ty::Color) => rgba(*x, *y, *z, *w),
                (Some([x, y, z]), Ty::Color) => rgba(*x, *y, *z, 1.0),
                _ => return fail(&self),
            },
            _ => return fail(&self),
        })
    }

    /// Compact little-endian binary form shared with C#. Tags are the `Tag` constants below.
    pub fn encode(&self, out: &mut Vec<u8>) {
        fn floats(out: &mut Vec<u8>, tag: u8, v: &[f32]) {
            out.push(tag);
            for x in v {
                out.extend(x.to_le_bytes());
            }
        }
        match self {
            Value::Nil => out.push(tag::NIL),
            Value::Bool(b) => out.extend([tag::BOOL, *b as u8]),
            Value::Int(i) => {
                out.push(tag::INT);
                out.extend(i.to_le_bytes());
            }
            Value::Float(f) => {
                out.push(tag::FLOAT);
                out.extend(f.to_le_bytes());
            }
            Value::Str(s) => {
                out.push(tag::STR);
                put_str(out, s);
            }
            Value::Vec2(v) => floats(out, tag::VEC2, &v.to_array()),
            Value::Vec3(v) => floats(out, tag::VEC3, &v.to_array()),
            Value::Vec4(v) => floats(out, tag::VEC4, &v.to_array()),
            Value::Quat(q) => floats(out, tag::QUAT, &q.to_array()),
            Value::Color(c) => floats(out, tag::COLOR, &c.to_array()),
            Value::Node(n) => {
                out.push(tag::NODE);
                out.extend(n.0.to_le_bytes());
            }
            Value::List(l) => {
                out.push(tag::LIST);
                out.extend((l.len() as u32).to_le_bytes());
                l.iter().for_each(|v| v.encode(out));
            }
            Value::Map(m) => {
                out.push(tag::MAP);
                out.extend((m.len() as u32).to_le_bytes());
                for (k, v) in m.iter() {
                    put_str(out, k);
                    v.encode(out);
                }
            }
        }
    }
}

/// Binary tags; the C# side mirrors them in `Mote.Sdk/Interop`.
pub mod tag {
    pub const NIL: u8 = 0;
    pub const BOOL: u8 = 1;
    pub const INT: u8 = 2;
    pub const FLOAT: u8 = 3;
    pub const STR: u8 = 4;
    pub const VEC2: u8 = 5;
    pub const VEC3: u8 = 6;
    pub const VEC4: u8 = 7;
    pub const QUAT: u8 = 8;
    pub const COLOR: u8 = 9;
    pub const NODE: u8 = 10;
    pub const LIST: u8 = 11;
    pub const MAP: u8 = 12;
}

/// Append a string as u32 byte length plus UTF-8.
pub fn put_str(out: &mut Vec<u8>, s: &str) {
    out.extend((s.len() as u32).to_le_bytes());
    out.extend(s.as_bytes());
}

/// Bounds-checked reader for the binary form. Every method returns `None` on malformed input.
pub struct Reader<'a> {
    pub buf: &'a [u8],
    depth: u8,
}

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Reader { buf, depth: 0 }
    }
    pub fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.buf.len() < n {
            return None;
        }
        let (a, b) = self.buf.split_at(n);
        self.buf = b;
        Some(a)
    }
    pub fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    pub fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    pub fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    pub fn f32(&mut self) -> Option<f32> {
        Some(f32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    pub fn str(&mut self) -> Option<&'a str> {
        let n = self.u32()? as usize;
        std::str::from_utf8(self.take(n)?).ok()
    }
    pub fn value(&mut self) -> Option<Value> {
        self.depth += 1;
        if self.depth > 32 {
            return None;
        }
        let v = match self.u8()? {
            tag::NIL => Value::Nil,
            tag::BOOL => Value::Bool(self.u8()? != 0),
            tag::INT => Value::Int(self.u64()? as i64),
            tag::FLOAT => Value::Float(f64::from_bits(self.u64()?)),
            tag::STR => self.str()?.into(),
            tag::VEC2 => Vec2::new(self.f32()?, self.f32()?).into(),
            tag::VEC3 => Vec3::new(self.f32()?, self.f32()?, self.f32()?).into(),
            tag::VEC4 => Vec4::new(self.f32()?, self.f32()?, self.f32()?, self.f32()?).into(),
            tag::QUAT => Quat::from_xyzw(self.f32()?, self.f32()?, self.f32()?, self.f32()?).into(),
            tag::COLOR => rgba(self.f32()?, self.f32()?, self.f32()?, self.f32()?),
            tag::NODE => Value::Node(NodeId(self.u64()?)),
            tag::LIST => {
                let n = self.u32()?;
                let mut v = Vec::new();
                for _ in 0..n {
                    v.push(self.value()?);
                }
                v.into()
            }
            tag::MAP => {
                let n = self.u32()?;
                let mut m = BTreeMap::new();
                for _ in 0..n {
                    let k = self.str()?.to_string();
                    m.insert(k, self.value()?);
                }
                m.into()
            }
            _ => return None,
        };
        self.depth -= 1;
        Some(v)
    }
}

/// Finite number as JSON; whole numbers print without a fraction, f32 noise is rounded away.
fn num(x: f64, single: bool) -> Json {
    if !x.is_finite() {
        return json!(if x.is_nan() { "nan" } else if x > 0.0 { "inf" } else { "-inf" });
    }
    if x.fract() == 0.0 && x.abs() < 1e15 {
        return json!(x as i64);
    }
    if single {
        // Shortest decimal that round-trips as f32.
        return serde_json::from_str(&format!("{}", x as f32)).unwrap_or(json!(x));
    }
    json!(x)
}

/// `#12:1` as printed by [`Value::to_json`].
pub fn parse_node_ref(s: &str) -> Option<NodeId> {
    let (slot, generation) = s.strip_prefix('#')?.split_once(':')?;
    Some(NodeId::new(slot.parse().ok()?, generation.parse().ok()?))
}

/// The CSS color names, sorted.
pub static COLOR_NAMES: &[(&str, u32)] = &[
    ("aliceblue", 0xf0f8ff), ("antiquewhite", 0xfaebd7), ("aqua", 0x00ffff), ("aquamarine", 0x7fffd4), ("azure", 0xf0ffff),
    ("beige", 0xf5f5dc), ("bisque", 0xffe4c4), ("black", 0x000000), ("blanchedalmond", 0xffebcd), ("blue", 0x0000ff),
    ("blueviolet", 0x8a2be2), ("brown", 0xa52a2a), ("burlywood", 0xdeb887), ("cadetblue", 0x5f9ea0), ("chartreuse", 0x7fff00),
    ("chocolate", 0xd2691e), ("coral", 0xff7f50), ("cornflowerblue", 0x6495ed), ("cornsilk", 0xfff8dc), ("crimson", 0xdc143c),
    ("cyan", 0x00ffff), ("darkblue", 0x00008b), ("darkcyan", 0x008b8b), ("darkgoldenrod", 0xb8860b), ("darkgray", 0xa9a9a9),
    ("darkgreen", 0x006400), ("darkgrey", 0xa9a9a9), ("darkkhaki", 0xbdb76b), ("darkmagenta", 0x8b008b),
    ("darkolivegreen", 0x556b2f), ("darkorange", 0xff8c00), ("darkorchid", 0x9932cc), ("darkred", 0x8b0000),
    ("darksalmon", 0xe9967a), ("darkseagreen", 0x8fbc8f), ("darkslateblue", 0x483d8b), ("darkslategray", 0x2f4f4f),
    ("darkslategrey", 0x2f4f4f), ("darkturquoise", 0x00ced1), ("darkviolet", 0x9400d3), ("deeppink", 0xff1493),
    ("deepskyblue", 0x00bfff), ("dimgray", 0x696969), ("dimgrey", 0x696969), ("dodgerblue", 0x1e90ff), ("firebrick", 0xb22222),
    ("floralwhite", 0xfffaf0), ("forestgreen", 0x228b22), ("fuchsia", 0xff00ff), ("gainsboro", 0xdcdcdc),
    ("ghostwhite", 0xf8f8ff), ("gold", 0xffd700), ("goldenrod", 0xdaa520), ("gray", 0x808080), ("green", 0x008000),
    ("greenyellow", 0xadff2f), ("grey", 0x808080), ("honeydew", 0xf0fff0), ("hotpink", 0xff69b4), ("indianred", 0xcd5c5c),
    ("indigo", 0x4b0082), ("ivory", 0xfffff0), ("khaki", 0xf0e68c), ("lavender", 0xe6e6fa), ("lavenderblush", 0xfff0f5),
    ("lawngreen", 0x7cfc00), ("lemonchiffon", 0xfffacd), ("lightblue", 0xadd8e6), ("lightcoral", 0xf08080),
    ("lightcyan", 0xe0ffff), ("lightgoldenrodyellow", 0xfafad2), ("lightgray", 0xd3d3d3), ("lightgreen", 0x90ee90),
    ("lightgrey", 0xd3d3d3), ("lightpink", 0xffb6c1), ("lightsalmon", 0xffa07a), ("lightseagreen", 0x20b2aa),
    ("lightskyblue", 0x87cefa), ("lightslategray", 0x778899), ("lightslategrey", 0x778899), ("lightsteelblue", 0xb0c4de),
    ("lightyellow", 0xffffe0), ("lime", 0x00ff00), ("limegreen", 0x32cd32), ("linen", 0xfaf0e6), ("magenta", 0xff00ff),
    ("maroon", 0x800000), ("mediumaquamarine", 0x66cdaa), ("mediumblue", 0x0000cd), ("mediumorchid", 0xba55d3),
    ("mediumpurple", 0x9370db), ("mediumseagreen", 0x3cb371), ("mediumslateblue", 0x7b68ee), ("mediumspringgreen", 0x00fa9a),
    ("mediumturquoise", 0x48d1cc), ("mediumvioletred", 0xc71585), ("midnightblue", 0x191970), ("mintcream", 0xf5fffa),
    ("mistyrose", 0xffe4e1), ("moccasin", 0xffe4b5), ("navajowhite", 0xffdead), ("navy", 0x000080), ("oldlace", 0xfdf5e6),
    ("olive", 0x808000), ("olivedrab", 0x6b8e23), ("orange", 0xffa500), ("orangered", 0xff4500), ("orchid", 0xda70d6),
    ("palegoldenrod", 0xeee8aa), ("palegreen", 0x98fb98), ("paleturquoise", 0xafeeee), ("palevioletred", 0xdb7093),
    ("papayawhip", 0xffefd5), ("peachpuff", 0xffdab9), ("peru", 0xcd853f), ("pink", 0xffc0cb), ("plum", 0xdda0dd),
    ("powderblue", 0xb0e0e6), ("purple", 0x800080), ("rebeccapurple", 0x663399), ("red", 0xff0000), ("rosybrown", 0xbc8f8f),
    ("royalblue", 0x4169e1), ("saddlebrown", 0x8b4513), ("salmon", 0xfa8072), ("sandybrown", 0xf4a460), ("seagreen", 0x2e8b57),
    ("seashell", 0xfff5ee), ("sienna", 0xa0522d), ("silver", 0xc0c0c0), ("skyblue", 0x87ceeb), ("slateblue", 0x6a5acd),
    ("slategray", 0x708090), ("slategrey", 0x708090), ("snow", 0xfffafa), ("springgreen", 0x00ff7f), ("steelblue", 0x4682b4),
    ("tan", 0xd2b48c), ("teal", 0x008080), ("thistle", 0xd8bfd8), ("tomato", 0xff6347), ("turquoise", 0x40e0d0),
    ("violet", 0xee82ee), ("wheat", 0xf5deb3), ("white", 0xffffff), ("whitesmoke", 0xf5f5f5), ("yellow", 0xffff00),
    ("yellowgreen", 0x9acd32),
];

/// `#rgb`, `#rrggbb`, `#rrggbbaa` or a CSS color name.
pub fn parse_color(s: &str) -> Option<Vec4> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix('#') {
        if !h.is_ascii() {
            return None;
        }
        let p = |i: usize| u8::from_str_radix(h.get(i * 2..i * 2 + 2)?, 16).ok().map(|v| v as f32 / 255.0);
        let q = |i: usize| u8::from_str_radix(h.get(i..i + 1)?, 16).ok().map(|v| v as f32 / 15.0);
        return match h.len() {
            3 => Some(Vec4::new(q(0)?, q(1)?, q(2)?, 1.0)),
            4 => Some(Vec4::new(q(0)?, q(1)?, q(2)?, q(3)?)),
            6 => Some(Vec4::new(p(0)?, p(1)?, p(2)?, 1.0)),
            8 => Some(Vec4::new(p(0)?, p(1)?, p(2)?, p(3)?)),
            _ => None,
        };
    }
    let name = s.to_ascii_lowercase();
    if name == "transparent" {
        return Some(Vec4::ZERO);
    }
    let i = COLOR_NAMES.binary_search_by(|c| c.0.cmp(&name)).ok()?;
    let hex = COLOR_NAMES[i].1 << 8 | 0xff;
    let c = |shift: u32| ((hex >> shift) & 255) as f32 / 255.0;
    Some(Vec4::new(c(24), c(16), c(8), c(0)))
}

/// 2D affine transform: rotation, scale and skew-free, y down.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Xform2 {
    pub position: Vec2,
    pub rotation: f32,
    pub scale: Vec2,
}

impl Xform2 {
    pub fn affine(self) -> glam::Affine2 {
        glam::Affine2::from_scale_angle_translation(self.scale, self.rotation, self.position)
    }
}

/// Godot's Euler convention: rotate around Z, then X, then Y (`YXZ`), in radians.
pub fn euler_to_quat(e: Vec3) -> Quat {
    Quat::from_euler(glam::EulerRot::YXZ, e.y, e.x, e.z)
}
pub fn quat_to_euler(q: Quat) -> Vec3 {
    let (y, x, z) = q.to_euler(glam::EulerRot::YXZ);
    Vec3::new(x, y, z)
}
pub fn trs(position: Vec3, rotation: Quat, scale: Vec3) -> Mat4 {
    Mat4::from_scale_rotation_translation(scale, rotation, position)
}
