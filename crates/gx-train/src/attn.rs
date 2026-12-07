//! `gx-train::attn`: `attn/1` (`Perceiver / ISAB` over `rows/3`) float trainer,
//! `M4` training-only auxiliary heads and value regularization, and `gxnet/2`
//! quantization/export.
//!
//! Design: `docs/reports/commander-bot-iterations/arch-and-rows3-design.md` and
//! `docs/reports/commander-bot-iterations/offline-net-architectures.md` (`M4b`).

pub mod data;
pub mod fit;
pub mod input;
pub mod model;
pub mod param;
pub mod quant;

pub use data::{AttnData, ObsArena, SampleTargets};
pub use fit::{
    AttnEpoch, AttnReport, AttnSettings, EvalMetrics, evaluate, evaluate_parallel, fit, report,
    report_parallel,
};
pub use input::{AttnTarget, InputScratch, InputV3};
pub use model::{AttnLoss, AttnWork, forward, loss_grad};
pub use param::{AttnLayout, AttnParams};
pub use quant::{agreement, export, load};

use gx_infer::attn::Cfg;

/// Loss weights and `M4` regularization settings for `attn/1` training.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttnTrainCfg {
    /// Model architecture dimensions and `attn_shift`.
    pub model: Cfg,
    /// Value cross-entropy loss weight (M4 default: `0.15`).
    pub val_w: f32,
    /// Policy cross-entropy loss weight (default: `1.0`).
    pub pol_w: f32,
    /// Seeded dropout probability on value trunk `t2` during training (`0.0` disables; M4: `0.35`).
    pub val_drop: f32,
    /// Label smoothing on value target during training (`0.0` disables; M4: `0.15`).
    pub val_smooth: f32,
    /// Outcome vs search root-value blend (`0.25` = `0.75 * outcome + 0.25 * root`).
    pub val_mix: f32,
    /// Enable the 4 `M4` training-only auxiliary heads (dropped at export).
    pub aux: bool,
    /// Weight for `aux_place2` softmax cross-entropy (M4: `0.5`).
    pub aux_place2_w: f32,
    /// Weight for `aux_surv` MSE (M4: `0.25`).
    pub aux_surv_w: f32,
    /// Weight for `aux_lead4` MSE (M4: `0.3`).
    pub aux_lead4_w: f32,
    /// Weight for `aux_opt_q` MSE (M4: `0.25`).
    pub aux_opt_q_w: f32,
}

impl Default for AttnTrainCfg {
    fn default() -> Self {
        AttnTrainCfg {
            model: Cfg::DEFAULT,
            val_w: 0.15,
            pol_w: 1.0,
            val_drop: 0.35,
            val_smooth: 0.15,
            val_mix: 0.25,
            aux: true,
            aux_place2_w: 0.5,
            aux_surv_w: 0.25,
            aux_lead4_w: 0.3,
            aux_opt_q_w: 0.25,
        }
    }
}
