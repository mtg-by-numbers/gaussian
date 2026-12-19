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
mod cards;
pub mod cli;
pub mod export;
pub mod fit;
pub mod fwd;
pub mod input;
pub mod param;
mod pool;
pub mod quant;
mod report;
mod step;

pub use batched::{BatchWork, forward_batch};
pub use batched_bwd::loss_grad_batch;
pub use bwd::loss_grad;
pub use export::{export_gxnet2, front_for, front_for_obj_dim, load};
pub use fit::{
    Mlp3Epoch, Mlp3Report, Mlp3Settings, agreement, agreement_with, evaluate_parallel, fit,
    fit_from, report,
};
pub use fwd::{Mlp3Loss, Mlp3Work, forward};
pub use input::{
    EncodeOpts, Mlp3Input, Mlp3InputScratch, Mlp3Target, apply_cardlib_drop, encode_data_sample,
    encode_data_sample_opts,
};
pub use param::{Mlp3CkptMeta, Mlp3Layout, Mlp3Params};
pub use quant::{Mlp3Quant, QDense, QTable};

use gx_encode::rows::v3::{OBJ3_CARDLIB_DIM, OBJ3_DIM};
use gx_infer::mlp3::{Cfg, FRONT, FRONT_CARDLIB, FRONT_KEYED, FRONT_KEYED_CARDLIB, FRONT_NO_FACTS};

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
    /// Omit `CardFacts` enrichment on corpora without compiled `FaceFacts` (`FRONT_NO_FACTS`).
    pub without_facts: bool,
    /// Append 64D frozen `GXCL` v1 `CardLib` vectors (`obj_dim = 136`, `front = 6` or `7`).
    pub cardlib: bool,
    /// Modality dropout probability on the 64D `CardLib` lanes during training (`0.0..=1.0`).
    pub cardlib_drop: f32,
}

impl Mlp3TrainCfg {
    /// Object input width (`136` when `cardlib`, else `72`).
    #[inline]
    pub const fn obj_dim(&self) -> usize {
        if self.cardlib {
            OBJ3_CARDLIB_DIM
        } else {
            OBJ3_DIM
        }
    }

    /// `gxnet/2` front-end version for this configuration.
    #[inline]
    pub const fn front(&self) -> u32 {
        match (self.model.keyed(), self.cardlib, self.without_facts) {
            (true, true, _) => FRONT_KEYED_CARDLIB,
            (true, false, _) => FRONT_KEYED,
            (false, true, _) => FRONT_CARDLIB,
            (false, false, true) => FRONT_NO_FACTS,
            (false, false, false) => FRONT,
        }
    }

    /// Whether `rows/3` `FaceFacts` enrichment is active.
    #[inline]
    pub const fn reads_facts(&self) -> bool {
        !self.without_facts && (!self.model.keyed() || self.cardlib)
    }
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
            cardlib: false,
            cardlib_drop: 0.0,
        }
    }
}
