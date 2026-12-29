//! Landscapes of tens of kilometres, made from a recipe and a seed, and everyone who lives in them.
//!
//! | File | Job |
//! |---|---|
//! | `recipe.rs` | the JSON file that describes a landscape |
//! | `relief.rs` | mountains, valleys and rivers as a map with a point every 100 m |
//! | `island.rs` | islands drawn by somebody, laid into the open sea, and masonry in the water |
//! | `havens.rs` | quays, moles and jetties at places by the sea |
//! | `network.rs` | places, roads between them, the railway, ways on foot |
//! | `town.rs` | streets and houses |
//! | `old_town.rs` | closed rows of houses, market squares, trams, an underground line |
//! | `ground.rs` | the ground anywhere at any fineness, trees, tiles for the crowd |
//! | `crops.rs` | what stands on the fields, and the modelled plants among it |
//! | `flora.rs` | wild plants by name, in patches where the ground suits them |
//! | `built.rs` | ways and level floors that a game adds |
//! | `draw.rs` | meshes for the camera, fine near it and coarse far away |
//! | `folk.rs` | everyone who exists, at rest, on the way or in full detail |
//! | `module.rs` | loads the ground around people; `land.*` and `folk.*` for scripts |

#![forbid(unsafe_code)]
pub mod bins;
pub mod built;
pub mod crops;
pub mod draw;
pub mod floor;
pub mod flora;
pub mod folk;
pub mod ground;
pub mod havens;
pub mod heights;
pub mod island;
mod module;
pub mod network;
pub mod noise;
pub mod old_town;
pub mod plants;
pub mod recipe;
pub mod relief;
pub mod town;
pub mod ways;

pub use module::Lands;
