//! The page of the playtest.

pub use mote_runtime::overlay::{Act, Overlay};

pub const TALK: &[(&str, &str)] = &[
    ("main.scene", "[Node] Overlay\n  [UILayer] Page\n    document = \"overlay.html\"\n"),
    ("overlay.html", include_str!("ui/overlay.html")),
    ("overlay.css", include_str!("ui/overlay.css")),
];
