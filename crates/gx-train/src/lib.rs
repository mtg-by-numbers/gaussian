//! `gx-train`: the native trainer of `mlp/1` and `mlp/2`, their float shadow trained in
//! `f32` and reproducible to the bit.
//!
//! Design: [the net contract](../../../docs/search-bot.md#nets-the-model-contract) and the
//! nets plan's trainer section ("the same weights on any box"); crate graph
//! and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! **Floats live here only.** Inference is exact integer (`gx-infer`); this
//! crate trains the same layers in `f32`, or through the integer net's own
//! forward pass with the weights rounded each step (`quant`), and exports
//! the rounded net as a `gxnet/2` file with its golden digests (`export`).
//!
//! **One order of operations.** Every sum of more than two terms runs through
//! `gx_simd::f32`'s kernels, whose canonical order makes them the same bits
//! at every [`Level`](gx_simd::Level). Everything else is element-wise IEEE
//! 754 single `+`, `-`, `*`, `/` and `sqrt`, each rounded once in the order
//! written (Rust never fuses or reassociates them), so no result depends on
//! the machine. A minibatch splits into fixed shards whatever the thread
//! count, and the shards' gradients reduce in shard order: one seed and one
//! corpus give one weight digest at any thread count.
//!
//! **No NaN carried.** A loss or gradient that is not finite is refused by
//! `gx_simd::f32::finite` before a step changes any weight.

pub mod attn;
pub mod batch;
pub mod cards;
pub mod corpus;
pub mod eval_corpus;
pub mod export;
pub mod fit;
pub mod init;
pub mod input;
pub mod layer;
pub mod mlp3;
pub mod net;
pub mod optim;
pub mod param;
pub mod quant;
pub mod score;

use gx_simd::ShapeError;

/// Why the trainer refused a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A kernel refused a shape.
    Shape(ShapeError),
    /// A value that is NaN or infinite.
    NonFinite {
        /// What held it.
        what: &'static str,
        /// Its index.
        index: usize,
    },
    /// A sample or a target the net cannot take.
    Input(&'static str),
}

impl From<ShapeError> for Error {
    fn from(e: ShapeError) -> Error {
        Error::Shape(e)
    }
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::Shape(e) => write!(f, "{e}"),
            Error::NonFinite { what, index } => write!(f, "{what} {index} is NaN or infinite"),
            Error::Input(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for Error {}

/// Refuses `x` unless every value is finite, naming it `what`.
pub fn finite(what: &'static str, x: &[f32]) -> Result<(), Error> {
    gx_simd::f32::finite(x).map_err(|e| match e {
        ShapeError::NonFinite { index } => Error::NonFinite { what, index },
        e => Error::Shape(e),
    })
}
