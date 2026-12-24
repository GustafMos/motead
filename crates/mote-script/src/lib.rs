//! C# scripting. `CSharpHost` is the engine's `ScriptHost`; it talks to the C# side
//! (`csharp/Mote.Sdk`) through one function in each direction, over one of these bridges:
//!
//! | Bridge | Where | Code |
//! |---|---|---|
//! | `CoreClr` | desktop development, hot reload; games that bring .NET along | JIT, in this process |
//! | `NativeLibrary` | shipped desktop games | NativeAOT shared library |
//! | `StaticBridge` (feature `static`) | consoles | NativeAOT static library |
//! | `BrowserBridge` (wasm32) | web | .NET's own wasm module, joined by `csharp/web/mote-script.js` |
//!
//! `ops.rs` lists every operation. `project.rs` builds game scripts. `codegen.rs` writes the C#
//! node classes. The guide for people and agents who write scripts is `docs/SCRIPTING.md`.

pub mod bridge;
pub mod codegen;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
mod coreclr;
mod host;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
mod native;
pub mod ops;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
mod signals;
#[cfg(not(target_arch = "wasm32"))]
pub mod project;
#[cfg(feature = "static")]
mod statically;
#[cfg(target_arch = "wasm32")]
mod web;

pub use bridge::Bridge;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
pub use coreclr::CoreClr;
pub use host::CSharpHost;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
pub use native::NativeLibrary;
#[cfg(not(target_arch = "wasm32"))]
pub use project::{build, BuildResult, Diagnostic};
#[cfg(feature = "static")]
pub use statically::StaticBridge;
#[cfg(target_arch = "wasm32")]
pub use web::BrowserBridge;
