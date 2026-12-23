//! Method signatures such as `"(from: Float = 0, name: Str) -> Bool"`: parsing, and checking
//! of call arguments. Implementations always receive every argument with its declared type.

use crate::value::{Ty, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub name: String,
    pub ty: Ty,
    pub default: Option<Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sig {
    pub params: Vec<Param>,
    pub ret: Ty,
}

pub fn parse_params(s: &str) -> Result<Vec<Param>, String> {
    let mut out = Vec::new();
    let (mut depth, mut start, mut quoted) = (0, 0, false);
    let mut parts = Vec::new();
    for (i, c) in s.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '[' | '{' if !quoted => depth += 1,
            ']' | '}' if !quoted => depth -= 1,
            ',' if depth == 0 && !quoted => {
                parts.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&s[start..]);
    for p in parts.into_iter().map(str::trim).filter(|p| !p.is_empty()) {
        let (decl, default) = match p.split_once('=') {
            Some((d, v)) => (d, Some(v.trim())),
            None => (p, None),
        };
        let (name, ty) = decl.split_once(':').ok_or_else(|| format!("bad parameter `{p}`"))?;
        let ty = parse_ty(ty.trim())?;
        let default = match default {
            Some(d) => Some(Value::from_json(&serde_json::from_str(d).map_err(|e| format!("{p}: {e}"))?).coerce(ty)?),
            None => None,
        };
        out.push(Param { name: name.trim().into(), ty, default });
    }
    Ok(out)
}

fn parse_ty(s: &str) -> Result<Ty, String> {
    let low = s.to_ascii_lowercase();
    Ty::parse(if low == "str" { "string" } else { &low }).ok_or_else(|| format!("unknown type `{s}`"))
}

pub fn parse_sig(sig: &str) -> Result<Sig, String> {
    let open = sig.strip_prefix('(').ok_or("a signature starts with (")?;
    let (params, ret) = match open.rsplit_once(") -> ") {
        Some((p, r)) => (p, parse_ty(r.trim())?),
        None => (open.strip_suffix(')').ok_or("a signature ends with )")?, Ty::Nil),
    };
    Ok(Sig { params: parse_params(params)?, ret })
}

/// Check and convert arguments, filling in defaults.
pub fn bind(name: &str, sig: &'static str, args: &[Value]) -> Result<Vec<Value>, String> {
    thread_local!(static CACHE: RefCell<HashMap<(usize, usize), Rc<Sig>>> = Default::default());
    let parsed = CACHE.with(|c| {
        c.borrow_mut().entry((sig.as_ptr() as usize, sig.len())).or_insert_with(|| Rc::new(parse_sig(sig).unwrap_or_else(|e| panic!("{name}{sig}: {e}")))).clone()
    });
    if args.len() > parsed.params.len() {
        return Err(format!("{name}{sig} takes at most {} arguments, got {}", parsed.params.len(), args.len()));
    }
    parsed
        .params
        .iter()
        .enumerate()
        .map(|(i, p)| match args.get(i) {
            Some(v) => v.clone().coerce(p.ty).map_err(|e| format!("{name}{sig}: {}: {e}", p.name)),
            None => p.default.clone().ok_or_else(|| format!("{name}{sig}: missing argument `{}`", p.name)),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_declared_signature_parses() {
        for t in crate::nodes::NODE_TYPES {
            for m in t.methods {
                parse_sig(m.sig).unwrap_or_else(|e| panic!("{}.{}: {e}", t.name, m.name));
            }
            for s in t.signals {
                parse_params(s.args).unwrap_or_else(|e| panic!("{}.{}: {e}", t.name, s.name));
            }
        }
        for g in crate::methods::GLOBALS {
            parse_sig(g.sig).unwrap_or_else(|e| panic!("{}: {e}", g.name));
        }
    }

    /// Two signatures lying so that address and length, mixed into one number, give the same.
    #[test]
    fn neighbours_in_memory_are_told_apart() {
        #[repr(align(64))]
        struct Aligned([u8; 12]);
        static TEXT: Aligned = Aligned(*b"(a: Int)  ()");
        let text = std::str::from_utf8(&TEXT.0).unwrap();
        let (one, none) = (&text[..8], &text[10..]);
        assert_eq!(one.as_ptr() as usize ^ one.len(), none.as_ptr() as usize ^ none.len());
        assert_eq!(bind("none", none, &[]).unwrap().len(), 0);
        assert_eq!(bind("one", one, &[Value::Int(1)]).unwrap().len(), 1);
    }

    #[test]
    fn binds_defaults_and_rejects_wrong_types() {
        const S: &str = "(a: Float, b: Vec2 = [1, 2]) -> Bool";
        assert_eq!(bind("f", S, &[Value::Int(3)]).unwrap(), vec![Value::Float(3.0), glam::Vec2::new(1.0, 2.0).into()]);
        assert!(bind("f", S, &[]).unwrap_err().contains("missing argument `a`"));
        assert!(bind("f", S, &["x".into()]).is_err());
        assert!(bind("f", S, &[1.into(), Value::Nil, 1.into()]).is_err());
    }
}
