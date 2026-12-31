//! The wire protocol between the engine and C#: the only place where operations are defined.
//! `codegen.rs` mirrors these tables into `Mote.Sdk/Generated/Ops.cs`.
//!
//! Both directions use the same function shape:
//!
//! ```text
//! i32 call(i32 op, const u8* in, i32 in_len, u8* out, i32 out_cap)
//! ```
//!
//! Result: `>= 0` bytes written to `out`; `-1` failed; `<= -2` succeeded, but the result needs
//! `-result - 2` bytes. In the last two cases the error text or the result waits, and `TAKE`
//! (op 0) must fetch it at once. The operation itself is never repeated.
//!
//! Payloads are little-endian and packed. `node` is a u64 handle, `str` a u32 byte length plus
//! UTF-8, `value` the tagged form of `mote_core::Value::encode`, `values` a u32 count plus values.

macro_rules! ops {
    ($(#[$m:meta])* $table:ident $module:ident { $($doc:literal $name:ident = $n:literal;)* }) => {
        $(#[$m])*
        pub mod $module { $(#[doc = $doc] pub const $name: i32 = $n;)* }
        pub static $table: &[(&str, i32, &str)] = &[$((stringify!($name), $n, $doc)),*];
    };
}

ops! {
    /// C# calls the engine.
    ENGINE_OPS engine {
        "() -> waiting result or error text" TAKE = 0;
        "(node, prop u32) -> value. `prop` is the index in the node type." GET = 1;
        "(node, prop u32, value)" SET = 2;
        "(node, name str) -> value. Also exported script fields." GET_NAMED = 3;
        "(node, name str, value)" SET_NAMED = 4;
        "(node, builtin u8, method str, values) -> value. With `builtin` 1 script methods are skipped." CALL = 5;
        "(name str, values) -> value. A global such as `random.float`." GLOBAL = 6;
        "(node, path str) -> node, 0 when missing" FIND = 7;
        "(node) -> state u8 (0 freed, 1 alive, 2 freed after this tick), in_tree u8, type u16, parent node, name str" INFO = 8;
        "(node) -> count u32, nodes" CHILDREN = 9;
        "(node, signal str, target node, method str, one_shot u8, values)" CONNECT = 10;
        "(node, signal str, target node, method str)" DISCONNECT = 11;
        "(node, signal str, values)" EMIT = 12;
        "(node, method str, values). Call after the current phase." DEFER = 13;
        "(node, name str)" RENAME = 14;
        "(node) -> str" PATH = 15;
        "(type str, script str) -> node outside the tree" CREATE = 16;
        "(scene path str) -> node outside the tree" INSTANTIATE = 17;
        "(node). Free at once." FREE = 18;
        "(kind u8, name str) -> f32. 0 pressed, 1 just pressed, 2 just released, 3 strength of an action; 4 strength of a source such as `key:Space`." INPUT = 19;
        "() -> mouse x, y, dx, dy, wheel x, y: f32; captured u8" POINTER = 20;
        "() -> tick u64, time f64, time_scale f64, tick_rate u32, paused u8, root node, scene root node, width u32, height u32" WORLD = 21;
        "(node) -> world transform: 6 f32 for 2D or 16 f32 for 3D, column by column" XFORM = 22;
        "(node, the same floats)" SET_XFORM = 23;
        "(level u8, node, message str). 0 debug, 1 info, 2 warning, 3 error." LOG = 24;
        "(path str) -> bytes of a project file" ASSET = 25;
        "() -> x, y: f32. Mouse position in the 2D world." MOUSE_WORLD = 26;
    }
}

ops! {
    /// The engine calls C#.
    SCRIPT_OPS script {
        "() -> waiting result or error text" TAKE = 0;
        "() -> value: list of classes" CLASSES = 1;
        "(node, type u16, class str). Make the script object." ATTACH = 2;
        "(node). Forget the script object." DETACH = 3;
        "(callback u8, delta f64, count u32, nodes)" CALLBACK = 4;
        "(event value, count u32, nodes)" INPUT = 5;
        "(node, method str, values) -> value" CALL = 6;
        "(node, field str) -> value" GET = 7;
        "(node, field str, value)" SET = 8;
        "(node) -> value: map of all fields" STATE = 9;
        "(node, field str) -> value: list with the one field of that name in any spelling, or empty" FIELD = 17;
        "(reload u8) -> bytes. With `reload` 1, fields that still hold their default are left out." SAVE = 10;
        "(reload u8, bytes)" LOAD = 11;
        "() -> value: list of texts naming each pending `await`" WAITING = 12;
        "(bytes). Saved without defaults left out, from another computer that shares the game: fields marked [Local] stay." LOAD_SHARED = 14;
        "(count u32, nodes) -> count u32, { name str, fingerprint u64 }" SHARED = 15;
        "(node, seat u8, method str, values). Run a method marked [Order]." ORDER = 16;
        "(abi u32, registry hash u64). First call; checks that both sides fit." INIT = 13;
    }
}

/// Raise when the meaning of an operation changes.
pub const ABI: u32 = 2;

/// Fingerprint of node types and property order, which C# has compiled in as numbers.
pub fn registry_hash() -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut add = |s: &str| {
        for b in s.bytes().chain([0]) {
            h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
        }
    };
    for t in &mote_core::registry().types {
        add(t.name());
        add(t.def.base.unwrap_or(""));
        for p in t.def.props {
            add(p.name);
            add(p.ty.name());
        }
    }
    h
}
