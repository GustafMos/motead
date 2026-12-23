//! Node type registry. Every node type, property, signal and method is declared once in
//! `nodes.rs`; the scene checker, agent protocol, docs, snapshots and the C# API are all
//! generated from this table, so they cannot drift apart.

use crate::value::{Ty, Value};
use std::collections::HashMap;
use std::sync::OnceLock;

pub type TypeId = u16;

/// Extra knowledge about a property, used for validation, docs and editors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hint {
    None,
    /// Accepted numeric range, inclusive.
    Range(f64, f64),
    /// Accepted strings.
    Enum(&'static [&'static str]),
    /// Asset with one of these extensions.
    File(&'static [&'static str]),
    /// Bit mask of physics layers 1..=32 (bit 0 is layer 1).
    Layers,
    /// Runtime state owned by the engine. Readable, saved in snapshots, not written to scenes.
    State,
    /// Not stored: computed from another property, readable and writable.
    Virtual,
    /// Map or asset following the named resource schema (see `resources.rs`).
    Resource(&'static str),
}

pub struct PropDef {
    pub name: &'static str,
    pub doc: &'static str,
    pub ty: Ty,
    pub hint: Hint,
    pub default: fn() -> Value,
}

pub struct SignalDef {
    pub name: &'static str,
    /// Argument list, e.g. `"body: Node"`.
    pub args: &'static str,
    pub doc: &'static str,
}

pub struct MethodDef {
    pub name: &'static str,
    /// Signature such as `"(from: Float = 0) -> Bool"`.
    pub sig: &'static str,
    pub doc: &'static str,
}

/// One declared type, holding only what it adds to its base.
pub struct NodeTypeDef {
    pub name: &'static str,
    pub base: Option<&'static str>,
    pub doc: &'static str,
    pub props: &'static [PropDef],
    pub signals: &'static [SignalDef],
    pub methods: &'static [MethodDef],
}

/// A type with inherited members flattened, base first. A property's index is therefore the
/// same in every descendant, which is what the `nodes::Type::prop` constants rely on.
pub struct NodeType {
    pub id: TypeId,
    pub def: &'static NodeTypeDef,
    pub base: Option<TypeId>,
    pub props: Vec<&'static PropDef>,
    pub signals: Vec<&'static SignalDef>,
    pub methods: Vec<&'static MethodDef>,
    pub defaults: Vec<Value>,
    prop_index: HashMap<&'static str, usize>,
}

impl NodeType {
    pub fn name(&self) -> &'static str {
        self.def.name
    }
    pub fn prop(&self, name: &str) -> Option<usize> {
        self.prop_index.get(name).copied()
    }
    pub fn has_method(&self, name: &str) -> bool {
        self.methods.iter().any(|m| m.name == name)
    }
    pub fn has_signal(&self, name: &str) -> bool {
        self.signals.iter().any(|s| s.name == name)
    }
}

pub struct Registry {
    pub types: Vec<NodeType>,
    by_name: HashMap<&'static str, TypeId>,
}

impl Registry {
    fn build(defs: &'static [NodeTypeDef]) -> Registry {
        let mut r = Registry { types: Vec::new(), by_name: HashMap::new() };
        for (i, def) in defs.iter().enumerate() {
            let base = def.base.map(|b| *r.by_name.get(b).unwrap_or_else(|| panic!("{}: base {b} must be declared first", def.name)));
            let (mut props, mut signals, mut methods) = (Vec::new(), Vec::new(), Vec::new());
            if let Some(b) = base {
                let b: &NodeType = &r.types[b as usize];
                props.extend(b.props.iter().copied());
                signals.extend(b.signals.iter().copied());
                methods.extend(b.methods.iter().copied());
            }
            props.extend(def.props.iter());
            signals.extend(def.signals.iter());
            methods.extend(def.methods.iter());
            let prop_index: HashMap<_, _> = props.iter().enumerate().map(|(i, p)| (p.name, i)).collect();
            assert_eq!(prop_index.len(), props.len(), "{} declares a property twice", def.name);
            let defaults = props.iter().map(|p| (p.default)().coerce(p.ty).unwrap_or_else(|e| panic!("{}.{}: {e}", def.name, p.name))).collect();
            r.by_name.insert(def.name, i as TypeId);
            r.types.push(NodeType { id: i as TypeId, def, base, props, signals, methods, defaults, prop_index });
        }
        r
    }
    pub fn get(&self, id: TypeId) -> &NodeType {
        &self.types[id as usize]
    }
    pub fn find(&self, name: &str) -> Option<&NodeType> {
        self.by_name.get(name).map(|i| self.get(*i))
    }
    /// True when `ty` is `ancestor` or derives from it.
    pub fn is_a(&self, mut ty: TypeId, ancestor: TypeId) -> bool {
        loop {
            if ty == ancestor {
                return true;
            }
            match self.get(ty).base {
                Some(b) => ty = b,
                None => return false,
            }
        }
    }
}

pub fn registry() -> &'static Registry {
    static R: OnceLock<Registry> = OnceLock::new();
    R.get_or_init(|| Registry::build(crate::nodes::NODE_TYPES))
}

/// Closest known names, for "did you mean" hints.
pub fn suggest<'a>(word: &str, options: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let lower = word.to_ascii_lowercase();
    options
        .into_iter()
        .map(|o| (edit_distance(&lower, &o.to_ascii_lowercase()), o))
        .filter(|(d, o)| *d <= (word.len().max(o.len()) / 3).max(1))
        .min_by_key(|(d, _)| *d)
        .map(|(_, o)| o)
}

/// Insertions, deletions, replacements and swapped neighbours that turn `a` into `b`.
fn edit_distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut before = vec![0; b.len() + 1];
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 0..a.len() {
        let mut next = vec![i + 1; b.len() + 1];
        for j in 0..b.len() {
            next[j + 1] = (row[j] + (a[i] != b[j]) as usize).min(row[j + 1] + 1).min(next[j] + 1);
            if i > 0 && j > 0 && a[i] == b[j - 1] && a[i - 1] == b[j] {
                next[j + 1] = next[j + 1].min(before[j - 1] + 1);
            }
        }
        before = std::mem::replace(&mut row, next);
    }
    row[b.len()]
}

/// Declares node types plus one module per type with property index constants, so engine code
/// can write `node.f32(nodes::Timer::time_left)`.
#[macro_export]
macro_rules! node_types {
    ($(
        $doc:literal $name:ident $(: $base:ident)? {
            $(props { $($pdoc:literal $p:ident : $ty:ident = $def:expr $(, $hint:expr)? ;)* })?
            $(signals { $($sdoc:literal $s:ident ( $sargs:literal ) ;)* })?
            $(methods { $($mdoc:literal $m:ident $msig:literal ;)* })?
        }
    )*) => {
        #[allow(non_camel_case_types, dead_code, clippy::upper_case_acronyms)]
        #[repr(u16)]
        enum __TypeIds { $($name),* }

        $(
            #[doc = $doc]
            #[allow(non_snake_case, non_upper_case_globals, unused_imports, dead_code)]
            pub mod $name {
                pub const ID: $crate::registry::TypeId = super::__TypeIds::$name as u16;
                pub const NAME: &str = stringify!($name);
                const BASE: usize = 0 $(+ super::$base::COUNT)?;
                #[allow(non_camel_case_types)]
                #[repr(usize)]
                enum __P { $($($p,)*)? __End }
                pub const COUNT: usize = BASE + __P::__End as usize;
                $(pub use super::$base::inherit::*;)?
                $($( #[doc = $pdoc] pub const $p: usize = BASE + __P::$p as usize; )*)?
                /// Constants visible to derived types.
                pub mod inherit {
                    $(pub use super::super::$base::inherit::*;)?
                    $($( pub const $p: usize = super::BASE + super::__P::$p as usize; )*)?
                }
            }
        )*

        pub static NODE_TYPES: &[$crate::registry::NodeTypeDef] = &[$(
            $crate::registry::NodeTypeDef {
                name: stringify!($name),
                base: $crate::node_types!(@base $($base)?),
                doc: $doc,
                props: &[$($($crate::registry::PropDef {
                    name: stringify!($p), doc: $pdoc, ty: $crate::value::Ty::$ty,
                    hint: $crate::node_types!(@hint $($hint)?),
                    default: || $crate::value::Value::from($def),
                }),*)?],
                signals: &[$($($crate::registry::SignalDef { name: stringify!($s), args: $sargs, doc: $sdoc }),*)?],
                methods: &[$($($crate::registry::MethodDef { name: stringify!($m), sig: $msig, doc: $mdoc }),*)?],
            }
        ),*];
    };
    (@base) => { ::core::option::Option::None };
    (@base $b:ident) => { ::core::option::Option::Some(stringify!($b)) };
    (@hint) => { $crate::registry::Hint::None };
    (@hint $h:expr) => { $h };
}
