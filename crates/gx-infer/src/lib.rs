//! `gx-infer`: the Evaluator trait search calls, and the net header check.
//!
//! Design: [00-overview.md](../../../docs/hld/00-overview.md),
//! [22-encoders.md](../../../docs/hld/22-encoders.md); crate graph and
//! module map in [00-overview](../../../docs/hld/00-overview.md#module-map).

#![forbid(unsafe_code)]

pub mod file;
pub mod fixed;
pub mod kit;
pub mod mlp;
pub mod model;
pub mod net;
pub mod tool;

pub use file::{Arch, Archs, LoadError, Loaded, load};
pub use model::{EvalError, Heads, Model, ModelInfo, Obs, ObsError, Out, POT, Scratch, Uniform};
