//! `gx-train::mlp3`: `mlp/3` (4-seat Commander-native pooled MLP with 1-hop
//! `EdgesV3` relation edges, `posing_obj`, option-set competition, trunk
//! integer LayerNorm, 3 routed policy heads, and optional `rows/4` card/option
//! tables) parameter storage, QAT quantization, untrained-column masking, and
//! `gxnet/2` export.
//!
//! Design: [the net contract](../../../docs/search-bot.md#nets-the-model-contract);
//! module map row `gx-train` in [00-overview](../../../docs/hld/00-overview.md#module-map).

pub mod batched;
pub mod batched_bwd;
pub mod bwd;
pub mod cli;
pub mod export;
pub mod fit;
pub mod fwd;
pub mod input;
pub mod param;
mod pool;
pub mod quant;
mod step;

pub use batched::{BatchWork, forward_batch};
pub use batched_bwd::loss_grad_batch;
pub use bwd::loss_grad;
pub use export::{export_gxnet2, front_for, load};
pub use fit::{Mlp3Epoch, Mlp3Report, Mlp3Settings, evaluate_parallel, fit, fit_from, report};
pub use fwd::{Mlp3Loss, Mlp3Work, forward};
pub use input::{Mlp3Input, Mlp3InputScratch, Mlp3Target, encode_data_sample};
pub use param::{Mlp3Layout, Mlp3Params};
pub use quant::{Mlp3Quant, QDense, QTable};

use gx_infer::mlp3::Cfg;

/// Loss weights and training switches for `mlp/3`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mlp3TrainCfg {
    /// Model architecture dimensions, shifts, and optional `rows/4` tables.
    pub model: Cfg,
    /// Value cross-entropy loss weight (default: `0.25`).
    pub val_w: f32,
    /// Policy cross-entropy loss weight (default: `1.0`).
    pub pol_w: f32,
    /// Label smoothing on value target during training (`0.0` disables; default: `0.10`).
    pub val_smooth: f32,
    /// Outcome vs search root-value blend (`0.25` = `0.75 * outcome + 0.25 * root`).
    pub val_mix: f32,
    /// Train through the integer net's forward pass (QAT).
    pub quant: bool,
    /// Omit `CardFacts` enrichment on unkeyed `rows/2` corpora (`FRONT_NO_FACTS`).
    pub without_facts: bool,
}

impl Default for Mlp3TrainCfg {
    fn default() -> Self {
        Mlp3TrainCfg {
            model: Cfg::DEFAULT,
            val_w: 0.25,
            pol_w: 1.0,
            val_smooth: 0.10,
            val_mix: 0.25,
            quant: false,
            without_facts: false,
        }
    }
}
