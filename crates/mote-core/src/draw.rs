//! Flat drawing instructions, the contract between the UI (`mote-ui`), text (`mote-text`) and
//! the renderer (`mote-render`). Coordinates are design pixels, y down. Colors are sRGB 0..1
//! with straight alpha.

use glam::{Affine2, Mat3, Vec2, Vec4};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Tex {
    #[default]
    None,
    /// Project image file.
    File(Arc<str>),
    /// Glyph atlas page from `mote-text`. Coverage is white with alpha, emoji keep their color.
    Page(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum GradientKind {
    #[default]
    Linear,
    Radial,
    Conic,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    pub kind: GradientKind,
    /// CSS angle in degrees: 0 points up, 90 right. Where a conic gradient starts; ignored when radial.
    pub angle: f32,
    /// At most `STOPS` stops: position along the gradient, 0..1 for one length of it, and color.
    pub stops: Vec<(f32, Vec4)>,
    /// Middle of a radial or conic gradient in pixels from the middle of the quad.
    pub center: Vec2,
    /// Where a radial gradient reaches 1; zero means the corners.
    pub radius: Vec2,
    /// Start again after the last stop.
    pub repeat: bool,
}

pub const STOPS: usize = 32;

impl Default for Gradient {
    fn default() -> Self {
        Gradient { kind: GradientKind::Linear, angle: 180.0, stops: vec![], center: Vec2::ZERO, radius: Vec2::ZERO, repeat: false }
    }
}

/// A path of straight pieces, in the space of the quad that shows it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Shape {
    /// Each from `xy` to `zw`. A filled path has closed rings of them.
    pub lines: Vec<Vec4>,
    /// Width of the line; 0 fills the path instead. Corners and ends are round.
    pub stroke: f32,
    /// Ends that are cut off flat, by line: at its start, at its end. Empty means none.
    pub flat: Vec<[bool; 2]>,
    /// A filled path has holes wherever it covers itself an even number of times.
    pub even_odd: bool,
}

impl Shape {
    /// Is a point inside a filled path, or on a line?
    pub fn has(&self, p: Vec2) -> bool {
        if self.stroke > 0.0 {
            return self.lines.iter().any(|l| {
                let (a, b) = (l.truncate().truncate(), Vec2::new(l.z, l.w));
                let e = b - a;
                (p - a - e * ((p - a).dot(e) / e.length_squared().max(1e-9)).clamp(0.0, 1.0)).length() <= self.stroke / 2.0
            });
        }
        let mut winding = 0;
        for l in &self.lines {
            if (l.y <= p.y) != (l.w <= p.y) {
                let x = l.x + (p.y - l.y) / (l.w - l.y) * (l.z - l.x);
                if x > p.x {
                    winding += if l.w > l.y { 1 } else { -1 };
                }
            }
        }
        if self.even_odd { winding % 2 != 0 } else { winding != 0 }
    }
    /// x, y, width, height around the lines and their width.
    pub fn bounds(&self) -> Vec4 {
        let (mut lo, mut hi) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
        for l in &self.lines {
            let (a, b) = (Vec2::new(l.x, l.y), Vec2::new(l.z, l.w));
            (lo, hi) = (lo.min(a).min(b), hi.max(a).max(b));
        }
        if self.lines.is_empty() {
            return Vec4::ZERO;
        }
        let r = Vec2::splat(self.stroke / 2.0);
        let (lo, hi) = (lo - r, hi + r);
        Vec4::new(lo.x, lo.y, hi.x - lo.x, hi.y - lo.y)
    }
}

/// A mesh that a module made, and where it stands.
#[derive(Clone)]
pub struct Made {
    /// A `mote_model::Mesh`, which this crate does not know. It keeps its id for as long as it looks
    /// the same, so a renderer copies it once.
    pub mesh: Arc<dyn std::any::Any + Send + Sync>,
    pub at: Placed,
    /// The lowest and the highest corner of a box in the mesh through which nobody can see. What stands wholly behind it is
    /// not drawn.
    pub solid: Option<[glam::Vec3; 2]>,
    /// `GeometryInstance3D.era` of this one: 0 both, 1 now, 2 once.
    pub era: u32,
}

/// What one side knows of the land around a place, for `Shroud3D`.
#[derive(Clone)]
pub struct Shrouded {
    /// Where the first cell begins in the world.
    pub corner: glam::Vec3,
    /// Metres along the side of a cell, and how many there are along x and along z.
    pub cell: f32,
    pub size: u32,
    /// Four bytes for each: in sight, seen before, remembered, and one that is free.
    pub cells: Arc<Vec<u8>>,
    /// Another one whenever a cell changed.
    pub version: u64,
}

/// How a group mixes with what is behind it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Blend {
    #[default]
    Normal,
    Multiply,
    Screen,
    Add,
    Lighten,
}

/// Commands that are drawn on a picture of their own first.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub opacity: f32,
    /// Standard deviation in pixels.
    pub blur: f32,
    /// Offset, blur as a standard deviation, and color of shadows behind the group.
    pub shadows: Vec<(Vec2, f32, Vec4)>,
    pub blend: Blend,
}

/// One rounded box, image, glyph or shadow.
#[derive(Clone, Debug, PartialEq)]
pub struct Quad {
    pub transform: Affine2,
    /// x, y, width, height.
    pub rect: Vec4,
    /// u0, v0, u1, v1.
    pub uv: Vec4,
    pub tex: Tex,
    pub nearest: bool,
    /// Fill, or tint of `tex`.
    pub color: Vec4,
    /// Lies over `color`.
    pub gradient: Option<Gradient>,
    /// Top left, top right, bottom right, bottom left.
    pub radius: Vec4,
    /// Top, right, bottom, left widths, drawn inside the rect.
    pub border: Vec4,
    pub border_color: Vec4,
    /// Gaussian blur of the edge in pixels, for `box-shadow`.
    pub blur: f32,
    /// Draw only outside this rounded rect (x, y, w, h), so shadows do not show through.
    pub cut_out: Option<Vec4>,
    /// Turns `cut_out` into the light opening of an inner shadow: sharp at `rect`, blurred
    /// towards the opening, whose corners have these radii.
    pub inset: Option<Vec4>,
    /// Draw this path in the plain color, instead of a box.
    pub shape: Option<Arc<Shape>>,
    /// Rows for red, green and blue of a color matrix with an offset in `w`, for images. Plain
    /// colors are expected to have it applied.
    pub filter: Option<Box<[Vec4; 3]>>,
}

impl Default for Quad {
    fn default() -> Self {
        Quad {
            transform: Affine2::IDENTITY, rect: Vec4::ZERO, uv: Vec4::new(0.0, 0.0, 1.0, 1.0), tex: Tex::None, nearest: false,
            color: Vec4::ONE, gradient: None, radius: Vec4::ZERO, border: Vec4::ZERO, border_color: Vec4::ZERO, blur: 0.0, cut_out: None, inset: None, shape: None, filter: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum DrawCmd {
    Quad(Box<Quad>),
    /// Intersect with the current clip until the matching `PopClip`.
    PushClip { transform: Affine2, rect: Vec4, radius: Vec4 },
    /// The same with the inside of a filled path. `PopClip` ends it too.
    PushShape { transform: Affine2, shape: Arc<Shape> },
    PopClip,
    /// Map design pixels through this matrix, after the transforms of all following commands:
    /// the picture of a tilted plane. `None` ends it.
    Project(Option<Box<Mat3>>),
    /// Everything until the matching `PopGroup` is mixed in as one picture.
    PushGroup(Box<Group>),
    PopGroup,
    /// Blur what is already drawn inside the rounded rect (`backdrop-filter: blur()`).
    BackdropBlur { transform: Affine2, rect: Vec4, radius: Vec4, blur: f32 },
}

/// One UI layer, drawn from the first command to the last.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct DrawList {
    /// Higher layers are drawn later.
    pub layer: i64,
    pub cmds: Vec<DrawCmd>,
}

/// CPU copy of a glyph atlas page. Upload again when `version` changes.
pub struct AtlasPage {
    pub size: u32,
    /// `size * size * 4` bytes, straight alpha.
    pub rgba: Vec<u8>,
    pub version: u64,
}

/// One copy of a node's mesh that a module places, for things that are not nodes themselves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub position: glam::Vec3,
    /// Radians around y; 0 looks along -z.
    pub yaw: f32,
    pub scale: f32,
    /// sRGB; multiplies the material's color.
    pub color: glam::Vec4,
    /// Given to the material's shader as `custom`: metres walked, speed, pose and seed.
    pub custom: [f32; 4],
    pub id: i64,
    /// Its `look`.
    pub look: i64,
    /// Seconds since the pose was set; infinite when it always was so.
    pub pose_age: f32,
    /// What its face shows, see `crowd.feel`.
    pub feeling: Feeling,
}

/// What faces can show. `calm` is what everybody begins with.
pub const MOODS: [&str; 14] = ["calm", "glad", "sad", "afraid", "angry", "disgusted", "pain", "surprised", "tired", "thinking", "shouting", "asleep", "dead", "wild"];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Feeling {
    /// Place in `MOODS`.
    pub mood: u8,
    pub strength: f32,
    /// The mouth moves as in speech.
    pub talks: bool,
}

/// The hands of people, by the names of their bones.
pub const HANDS: [&str; 2] = ["LeftHand", "RightHand"];
/// Places on a body that a hand can be laid on; those with `true` are there twice, as `LeftWaist` and `RightWaist`.
pub const BODY_PLACES: &[(&str, bool)] = &[
    ("Waist", true), ("Hip", true), ("Ribs", true), ("Shoulder", true), ("ShoulderBlade", true), ("UpperArm", true), ("Forearm", true), ("Thigh", true), ("Knee", true), ("Cheek", true),
    ("Forehead", false), ("Nape", false), ("Chest", false), ("Belly", false), ("Back", false), ("LowerBack", false),
];

/// Whether there is such a place, or what there is instead.
pub fn body_place(name: &str) -> Result<(), String> {
    let plain = name.strip_prefix("Left").or(name.strip_prefix("Right"));
    if BODY_PLACES.iter().any(|(p, two)| if *two { plain == Some(p) } else { name == *p }) {
        return Ok(());
    }
    let all: Vec<String> = BODY_PLACES.iter().map(|(p, two)| if *two { format!("Left{p}, Right{p}") } else { p.to_string() }).collect();
    Err(format!("a body has no place `{name}`; there are {}", all.join(", ")))
}

/// A unit that lays a hand on something. Only the picture shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Touch {
    pub unit: i64,
    /// Which of [`HANDS`].
    pub hand: u8,
    pub on: TouchOn,
    /// Where the fingers point: in the world for a point, and as seen from the one who is touched for a unit, x to the left, y
    /// up, z ahead. Zero leaves it to the arm.
    pub fingers: glam::Vec3,
}

/// Whom or what a unit looks at with neck and head. Only the picture shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Watch {
    Unit(i64),
    Point(glam::Vec3),
}

#[derive(Clone, Debug, PartialEq)]
pub enum TouchOn {
    /// A place on the body of another one, see [`BODY_PLACES`].
    Unit(i64, Arc<str>),
    /// A point of the world, and the way out of the surface there.
    Point(glam::Vec3, glam::Vec3),
}

/// Whether a `CrowdInstance3D` with this `look` and `look_mask` draws a unit with the look `unit`.
pub fn shares_look(unit: i64, look: i64, mask: i64) -> bool {
    if mask == 0 { unit & look != 0 } else { unit & mask == look & mask }
}
