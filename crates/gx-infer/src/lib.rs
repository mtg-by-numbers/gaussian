//! `gx-infer`: the `Model` trait a net implements, the `gxnet/2` net file
//! and its one loader, the net header check, the model kit, and the `gxnet`
//! command over a net file (`tool`).
//!
//! Design: [the net contract](../../../docs/search-bot.md#nets-the-model-contract),
//! [22-encoders.md](../../../docs/hld/22-encoders.md); crate graph and
//! module map in [00-overview](../../../docs/hld/00-overview.md#module-map).

#![forbid(unsafe_code)]

#[cfg(test)]
gx_alloc::install!(root);

pub mod attn;
pub mod batch;
pub mod file;
pub mod fixed;
pub mod kit;
pub mod mlp;
pub mod mlp3;
pub mod model;
pub mod net;
mod scratch;
pub mod tool;

pub use file::{Arch, Archs, LoadError, Loaded, load};
pub use model::{EvalError, Heads, Model, ModelInfo, Obs, ObsError, Out, POT, Scratch, Uniform};
