//! Loaded font files and the choice of a face for each character.

use crate::TextStyle;
use cosmic_text::{fontdb, FontSystem};
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::sync::Arc;

type Data = Arc<dyn AsRef<[u8]> + Send + Sync>;

pub struct Face {
    pub data: Data,
    offset: u32,
    swash_key: swash::CacheKey,
    id: fontdb::ID,
    /// Family name in `FontSystem`. Unique, so that it finds exactly this face.
    key: String,
    weight: u16,
    italic: bool,
    /// Range of the `wght` axis of a variable font.
    axis: Option<(f32, f32)>,
}

impl Face {
    pub fn swash(&self) -> swash::FontRef<'_> {
        swash::FontRef { data: (*self.data).as_ref(), offset: self.offset, key: self.swash_key }
    }
    /// Variation coordinates for a weight; empty for static fonts.
    pub fn coords(&self, weight: u16) -> Vec<i16> {
        if self.axis.is_none() {
            return vec![];
        }
        self.swash().variations().normalized_coords([(swash::tag_from_bytes(b"wght"), weight as f32)]).collect()
    }
}

/// A face and how to use it for a wanted style.
#[derive(Clone, Copy, PartialEq)]
pub struct Pick {
    pub face: u16,
    pub weight: u16,
    pub fake_bold: bool,
    pub fake_italic: bool,
}

pub struct Fonts {
    pub faces: Vec<Face>,
    /// Faces by lower case family name, file path or `@font-face` name.
    names: BTreeMap<String, Vec<u16>>,
    files: HashMap<String, (String, Arc<[u8]>)>,
    ids: HashMap<fontdb::ID, u16>,
    has: HashMap<(u16, char), bool>,
}

const BUILT_IN: [&[u8]; 8] = [
    include_bytes!("../fonts/Inter-Regular.otf"),
    include_bytes!("../fonts/Inter-Italic.otf"),
    include_bytes!("../fonts/Inter-SemiBold.otf"),
    include_bytes!("../fonts/Inter-Bold.otf"),
    include_bytes!("../fonts/Inter-BoldItalic.otf"),
    include_bytes!("../fonts/JetBrainsMono-Regular.ttf"),
    include_bytes!("../fonts/JetBrainsMono-Bold.ttf"),
    include_bytes!("../fonts/MoteSymbols.ttf"),
];

/// Fonts are chosen here, so shaping itself never falls back.
struct NoFallback;
impl cosmic_text::Fallback for NoFallback {
    fn common_fallback(&self) -> &[&'static str] {
        &[]
    }
    fn forbidden_fallback(&self) -> &[&'static str] {
        &[]
    }
    fn script_fallback(&self, _: unicode_script::Script, _: &str) -> &[&'static str] {
        &[]
    }
}

impl Fonts {
    pub fn new() -> (FontSystem, Fonts) {
        let mut sys = FontSystem::new_with_locale_and_db_and_fallback("en-US".into(), fontdb::Database::new(), NoFallback);
        let mut f = Fonts { faces: vec![], names: BTreeMap::new(), files: HashMap::new(), ids: HashMap::new(), has: HashMap::new() };
        for bytes in BUILT_IN {
            f.add(&mut sys, Arc::new(bytes)).expect("built-in font");
        }
        for (alias, name) in [("sans-serif", "inter"), ("serif", "inter"), ("system-ui", "inter"), ("ui-sans-serif", "inter"), ("monospace", "jetbrains mono"), ("ui-monospace", "jetbrains mono")] {
            f.names.insert(alias.into(), f.names[name].clone());
        }
        (sys, f)
    }

    /// Register all faces of a file. Returns the family name and the face numbers.
    fn add(&mut self, sys: &mut FontSystem, data: Data) -> Result<(String, Vec<u16>), String> {
        // Parse the names with a throwaway database, then register under a private family name.
        let mut db = fontdb::Database::new();
        db.load_font_source(fontdb::Source::Binary(data.clone()));
        let mut family = String::new();
        let mut added = vec![];
        for info in db.faces() {
            let Some(r) = swash::FontRef::from_index((*data).as_ref(), info.index as usize) else { continue };
            let axis = r.variations().find_by_tag(swash::tag_from_bytes(b"wght")).map(|v| (v.min_value(), v.max_value()));
            let n = self.faces.len() as u16;
            let key = format!("#{n}");
            let mut own = info.clone();
            own.families = vec![(key.clone(), fontdb::Language::English_UnitedStates)];
            own.style = fontdb::Style::Normal;
            own.stretch = fontdb::Stretch::Normal;
            own.monospaced = false;
            let name = info.families.first().map(|f| f.0.clone()).unwrap_or_else(|| info.post_script_name.clone());
            let face = Face {
                data: data.clone(),
                offset: r.offset,
                swash_key: r.key,
                id: sys.db_mut().push_face_info(own),
                key,
                weight: info.weight.0,
                italic: info.style != fontdb::Style::Normal,
                axis,
            };
            self.ids.insert(face.id, n);
            self.faces.push(face);
            self.names.entry(name.to_lowercase()).or_default().push(n);
            added.push(n);
            if family.is_empty() {
                family = name;
            }
        }
        if added.is_empty() {
            return Err("not a usable TrueType or OpenType font".into());
        }
        Ok((family, added))
    }

    pub fn load(&mut self, sys: &mut FontSystem, path: &str, data: Arc<[u8]>) -> Result<(String, bool), String> {
        if let Some((name, old)) = self.files.get(path) {
            if *old == data {
                return Ok((name.clone(), false));
            }
        }
        if data.starts_with(b"wOFF") || data.starts_with(b"wOF2") {
            return Err(format!("{path}: web fonts (woff, woff2) are not supported; use the .ttf or .otf file"));
        }
        let (family, faces) = self.add(sys, Arc::new(data.clone())).map_err(|e| format!("{path}: {e}"))?;
        // A changed file takes the place of its old faces under every name that used them.
        let old = self.names.insert(path.to_lowercase(), faces.clone()).unwrap_or_default();
        for list in self.names.values_mut() {
            if list.iter().any(|f| old.contains(f)) {
                list.retain(|f| !old.contains(f) && !faces.contains(f));
                list.extend(&faces);
            }
        }
        self.files.insert(path.into(), (family.clone(), data));
        Ok((family, true))
    }

    pub fn alias(&mut self, name: &str, path: &str) -> bool {
        let Some(faces) = self.names.get(&path.to_lowercase()).cloned() else { return false };
        let list = self.names.entry(name.to_lowercase()).or_default();
        let before = list.len();
        for f in faces {
            if !list.contains(&f) {
                list.push(f);
            }
        }
        list.len() != before
    }

    pub fn families(&self) -> Vec<&str> {
        self.names.keys().map(String::as_str).collect()
    }
    pub fn key(&self, face: u16) -> &str {
        &self.faces[face as usize].key
    }
    pub fn index_of(&self, id: fontdb::ID) -> Option<u16> {
        self.ids.get(&id).copied()
    }

    /// Nearest face of a family, by slant first, then weight.
    fn pick(&self, faces: &[u16], s: &TextStyle) -> Option<Pick> {
        let gap = |f: &Face| match f.axis {
            Some((lo, hi)) => (s.weight as f32 - (s.weight as f32).clamp(lo, hi)).abs() as u16,
            None => s.weight.abs_diff(f.weight),
        };
        // Of two equally near weights take the bolder one for bold text.
        let best = *faces.iter().min_by_key(|i| {
            let f = &self.faces[**i as usize];
            (f.italic != s.italic, gap(f), if s.weight > 500 { u16::MAX - f.weight } else { f.weight })
        })?;
        let f = &self.faces[best as usize];
        let weight = f.axis.map_or(f.weight, |(lo, hi)| (s.weight as f32).clamp(lo, hi) as u16);
        Some(Pick { face: best, weight, fake_bold: s.weight >= 600 && weight < 550, fake_italic: s.italic && !f.italic })
    }

    fn has(&mut self, face: u16, c: char) -> bool {
        let faces = &self.faces;
        *self.has.entry((face, c)).or_insert_with(|| faces[face as usize].swash().charmap().map(c) != 0)
    }

    /// Split a text into pieces that one face can draw.
    pub fn runs(&mut self, text: &str, s: &TextStyle) -> Vec<(Range<usize>, Pick)> {
        let mut chain: Vec<Pick> = vec![];
        for name in s.family.split(',').map(|n| n.trim().trim_matches(['"', '\'']).to_lowercase()).chain(["inter", "mote symbols", "jetbrains mono"].map(String::from)) {
            if let Some(p) = self.names.get(&name).and_then(|f| self.pick(f, s)) {
                if !chain.contains(&p) {
                    chain.push(p);
                }
            }
        }
        let mut out: Vec<(Range<usize>, Pick)> = vec![];
        for (i, c) in text.char_indices() {
            let end = i + c.len_utf8();
            let joins = matches!(c, '\u{300}'..='\u{36f}' | '\u{200b}'..='\u{200f}' | '\u{fe00}'..='\u{fe0f}' | '\u{20d0}'..='\u{20ff}' | '\u{1f3fb}'..='\u{1f3ff}');
            let pick = match out.last() {
                // Spaces, joiners and accents stay with the text before them.
                Some((_, p)) if joins || c.is_whitespace() && c != '\n' => *p,
                _ if c.is_whitespace() || c.is_control() => chain[0],
                _ => match chain.iter().position(|p| self.has(p.face, c)) {
                    Some(k) => chain[k],
                    None => match (0..self.faces.len() as u16).find(|f| self.has(*f, c)) {
                        Some(f) => self.pick(&[f], s).unwrap_or(chain[0]),
                        None => chain[0],
                    },
                },
            };
            match out.last_mut() {
                Some((r, p)) if *p == pick => r.end = end,
                _ => out.push((i..end, pick)),
            }
        }
        out
    }
}
