//! Hands that touch: a hand laid on another body, on a thing or on a point of the world, whatever the sizes of those
//! involved. Only what is drawn changes; the game does not depend on it.
//!
//! | File | Job |
//! |---|---|
//! | `body.rs` | the skin of a person: named places on it, and how deep a point is inside |
//! | `spot.rs` | a piece of surface that a hand can lie on |
//! | `hand.rs` | the palm and the fingers, closed until they touch |
//! | `head.rs` | neck and head that turn towards something |
//! | `arm.rs` | shoulder, elbow and wrist that bring the hand there, around bodies |
//! | `joints.rs` | the angles of an arm, and how far real ones go |

mod arm;
mod body;
mod hand;
mod head;
mod joints;
mod spot;

pub use arm::{Aim, Arm, Bent, Around};
pub use body::{Body, PLACES};
pub use hand::{Grasp, Hand};
pub use head::{Gaze, Head};
pub use joints::Joints;
pub use spot::{nearest, Patch, Spot};

pub use mote_core::draw::HANDS;

/// Three rows for each joint, as in [`crate::crowd::Baked`].
pub type Rows = [[f32; 4]];

pub(crate) fn matrix(rows: &Rows, joint: usize) -> glam::Mat4 {
    let r = &rows[joint * 3..joint * 3 + 3];
    glam::Mat4::from_cols_array_2d(&[r[0], r[1], r[2], [0.0, 0.0, 0.0, 1.0]]).transpose()
}

pub(crate) fn put(rows: &mut Rows, joint: usize, m: glam::Mat4) {
    rows[joint * 3..joint * 3 + 3].copy_from_slice(&[m.row(0).into(), m.row(1).into(), m.row(2).into()]);
}

use mote_core::glam;
