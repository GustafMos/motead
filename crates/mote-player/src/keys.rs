//! Names of keys as `mote-core/src/input.rs` writes them.

/// From a W3C `KeyboardEvent.code`: `KeyA` -> `A`, the rest stays. `None` for unknown keys.
pub fn from_code(code: &str) -> Option<&str> {
    match code {
        "" | "Unidentified" => None,
        // Older browsers.
        "OSLeft" => Some("MetaLeft"),
        "OSRight" => Some("MetaRight"),
        _ => Some(code.strip_prefix("Key").filter(|k| k.len() == 1).unwrap_or(code)),
    }
}

/// winit names its keys after the same standard, except for these two.
#[cfg(all(feature = "window", not(target_arch = "wasm32")))]
pub fn from_winit(k: winit::keyboard::KeyCode) -> String {
    use winit::keyboard::KeyCode as K;
    match k {
        K::SuperLeft => "MetaLeft".into(),
        K::SuperRight => "MetaRight".into(),
        k => {
            let name = format!("{k:?}");
            from_code(&name).unwrap_or_default().into()
        }
    }
}

#[cfg(all(test, feature = "window"))]
mod tests {
    use winit::keyboard::KeyCode as K;

    #[test]
    fn names_are_w3c_codes() {
        for (k, name) in [
            (K::KeyA, "A"), (K::KeyZ, "Z"), (K::Digit1, "Digit1"), (K::ArrowLeft, "ArrowLeft"), (K::ShiftLeft, "ShiftLeft"), (K::Space, "Space"),
            (K::Enter, "Enter"), (K::NumpadEnter, "NumpadEnter"), (K::Numpad0, "Numpad0"), (K::F11, "F11"), (K::SuperLeft, "MetaLeft"), (K::Backquote, "Backquote"),
            (K::BracketLeft, "BracketLeft"), (K::Escape, "Escape"), (K::AltRight, "AltRight"), (K::PageUp, "PageUp"), (K::KeyM, "M"),
        ] {
            assert_eq!(super::from_winit(k), name);
        }
        assert_eq!(super::from_code("KeyQ"), Some("Q"));
        assert_eq!(super::from_code("Unidentified"), None);
    }
}
