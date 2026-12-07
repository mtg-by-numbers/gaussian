//! Flat `f32` parameter storage for `attn/1` plus the 4 training-only `M4`
//! auxiliary heads (dropped on `.gxn` export).

use crate::param::POLICY_INIT;
use gx_encode::rows::v3::{OBJ3_DIM, SEAT3_DIM};
use gx_infer::attn::Cfg;

/// Span `(offset, len)` inside [`AttnParams::data`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub off: usize,
    pub len: usize,
}

/// Span of a dense layer `(k -> n)`: `w` (`n * k`) then `b` (`n`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DenseSpan {
    pub k: usize,
    pub n: usize,
    pub w: Span,
    pub b: Span,
}

/// Span of a LayerNorm (`dim`): `gamma` (`dim`) then `beta` (`dim`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LnSpan {
    pub dim: usize,
    pub gamma: Span,
    pub beta: Span,
}

/// Exact parameter layout for an [`AttnParams`] vector of configuration `cfg`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttnLayout {
    pub cfg: Cfg,
    pub obj_in: DenseSpan,
    pub latents: Span,
    pub k_proj: DenseSpan,
    pub v_proj: DenseSpan,
    pub o_proj: DenseSpan,
    pub ln_attn: LnSpan,
    pub ffn1: DenseSpan,
    pub ffn2: DenseSpan,
    pub ln_ffn: LnSpan,
    pub seat_enc: DenseSpan,
    pub trunk1: DenseSpan,
    pub ln_trunk: LnSpan,
    pub trunk2: DenseSpan,
    pub val_head: DenseSpan,
    pub opt_in: DenseSpan,
    pub pol1: DenseSpan,
    pub pol2: DenseSpan,
    /// Number of inference parameters (everything before the 4 training-only aux heads).
    pub infer_len: usize,
    // Training-only M4 auxiliary heads (dropped at `.gxn` export).
    pub aux_place2: DenseSpan,
    pub aux_surv: DenseSpan,
    pub aux_lead4: DenseSpan,
    pub aux_opt_q: DenseSpan,
    /// Total parameter count including training-only aux heads.
    pub total_len: usize,
}

impl AttnLayout {
    /// Computes the flat parameter layout for `cfg`.
    pub fn new(cfg: Cfg) -> Self {
        fn take_span(cur: &mut usize, len: usize) -> Span {
            let s = Span { off: *cur, len };
            *cur += len;
            s
        }
        fn take_dense(cur: &mut usize, k: usize, n: usize) -> DenseSpan {
            let w = take_span(cur, n * k);
            let b = take_span(cur, n);
            DenseSpan { k, n, w, b }
        }
        fn take_ln(cur: &mut usize, dim: usize) -> LnSpan {
            let gamma = take_span(cur, dim);
            let beta = take_span(cur, dim);
            LnSpan { dim, gamma, beta }
        }

        let mut cur = 0usize;
        let d = cfg.d_model;
        let ds = cfg.d_seat;
        let ht = cfg.h_trunk;
        let do_ = cfg.d_opt;
        let dp = cfg.d_pol;

        let obj_in = take_dense(&mut cur, OBJ3_DIM, d);
        let latents = take_span(&mut cur, cfg.k_latents * d);
        let k_proj = take_dense(&mut cur, d, d);
        let v_proj = take_dense(&mut cur, d, d);
        let o_proj = take_dense(&mut cur, d, d);
        let ln_attn = take_ln(&mut cur, d);
        let ffn1 = take_dense(&mut cur, d, 2 * d);
        let ffn2 = take_dense(&mut cur, 2 * d, d);
        let ln_ffn = take_ln(&mut cur, d);
        let seat_enc = take_dense(&mut cur, SEAT3_DIM, ds);
        let trunk1 = take_dense(&mut cur, cfg.trunk_in(), ht);
        let ln_trunk = take_ln(&mut cur, ht);
        let trunk2 = take_dense(&mut cur, ht, ht);
        let val_head = take_dense(&mut cur, ht, 1);
        let opt_in = take_dense(&mut cur, cfg.opt_in(), do_);
        let pol1 = take_dense(&mut cur, cfg.pol1_in(), dp);
        let pol2 = take_dense(&mut cur, dp, 1);
        let infer_len = cur;

        let aux_place2 = take_dense(&mut cur, ht, 1);
        let aux_surv = take_dense(&mut cur, ht, 1);
        let aux_lead4 = take_dense(&mut cur, ht, 1);
        let aux_opt_q = take_dense(&mut cur, dp, 1);
        let total_len = cur;

        AttnLayout {
            cfg,
            obj_in,
            latents,
            k_proj,
            v_proj,
            o_proj,
            ln_attn,
            ffn1,
            ffn2,
            ln_ffn,
            seat_enc,
            trunk1,
            ln_trunk,
            trunk2,
            val_head,
            opt_in,
            pol1,
            pol2,
            infer_len,
            aux_place2,
            aux_surv,
            aux_lead4,
            aux_opt_q,
            total_len,
        }
    }
}

/// Flat `f32` parameter vector (weights or gradients) for `attn/1` + `M4` aux heads.
#[derive(Clone, Debug, PartialEq)]
pub struct AttnParams {
    pub layout: AttnLayout,
    pub data: Vec<f32>,
}

fn splitmix(x: &mut u64) -> u64 {
    *x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *x;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn unit(x: &mut u64) -> f32 {
    (splitmix(x) >> 40) as f32 * (1.0 / 16_777_216.0)
}

impl AttnParams {
    /// All-zero parameter or gradient buffer for `cfg`.
    pub fn zeros(cfg: Cfg) -> Self {
        let layout = AttnLayout::new(cfg);
        AttnParams {
            data: vec![0.0; layout.total_len],
            layout,
        }
    }

    /// Seeded Glorot initialization (deterministic across platforms).
    pub fn init(cfg: Cfg, seed: u64) -> Self {
        let mut p = Self::zeros(cfg);
        let l = p.layout;
        let mut x = seed;

        let init_dense =
            |data: &mut [f32], s: DenseSpan, open_bias: bool, cap: Option<f64>, x: &mut u64| {
                let mut a = (6.0 / (s.k + s.n) as f64).sqrt();
                if let Some(c) = cap {
                    a = a.min(c);
                }
                let a = a as f32;
                for v in &mut data[s.w.off..s.w.off + s.w.len] {
                    *v = (unit(x) * 2.0 - 1.0) * a;
                }
                for v in &mut data[s.b.off..s.b.off + s.b.len] {
                    *v = if open_bias { unit(x) * 0.05 } else { 0.0 };
                }
            };
        let init_ln = |data: &mut [f32], s: LnSpan| {
            for v in &mut data[s.gamma.off..s.gamma.off + s.gamma.len] {
                *v = 0.25;
            }
            for v in &mut data[s.beta.off..s.beta.off + s.beta.len] {
                *v = 0.5;
            }
        };

        init_dense(&mut p.data, l.obj_in, true, None, &mut x);
        for v in &mut p.data[l.latents.off..l.latents.off + l.latents.len] {
            *v = (unit(&mut x) * 2.0 - 1.0) * 0.5;
        }
        init_dense(&mut p.data, l.k_proj, false, None, &mut x);
        init_dense(&mut p.data, l.v_proj, true, None, &mut x);
        init_dense(&mut p.data, l.o_proj, false, None, &mut x);
        init_ln(&mut p.data, l.ln_attn);
        init_dense(&mut p.data, l.ffn1, true, None, &mut x);
        init_dense(&mut p.data, l.ffn2, false, None, &mut x);
        init_ln(&mut p.data, l.ln_ffn);
        init_dense(&mut p.data, l.seat_enc, true, None, &mut x);
        init_dense(&mut p.data, l.trunk1, true, None, &mut x);
        init_ln(&mut p.data, l.ln_trunk);
        init_dense(&mut p.data, l.trunk2, true, None, &mut x);
        init_dense(&mut p.data, l.val_head, false, None, &mut x);
        init_dense(&mut p.data, l.opt_in, true, None, &mut x);
        init_dense(&mut p.data, l.pol1, true, None, &mut x);
        init_dense(&mut p.data, l.pol2, false, Some(POLICY_INIT), &mut x);
        init_dense(&mut p.data, l.aux_place2, false, None, &mut x);
        init_dense(&mut p.data, l.aux_surv, false, None, &mut x);
        init_dense(&mut p.data, l.aux_lead4, false, None, &mut x);
        init_dense(&mut p.data, l.aux_opt_q, false, None, &mut x);

        p
    }

    #[inline]
    pub fn slice(&self, s: Span) -> &[f32] {
        &self.data[s.off..s.off + s.len]
    }

    #[inline]
    pub fn slice_mut(&mut self, s: Span) -> &mut [f32] {
        &mut self.data[s.off..s.off + s.len]
    }

    #[inline]
    pub fn dense(&self, s: DenseSpan) -> (&[f32], &[f32]) {
        (self.slice(s.w), self.slice(s.b))
    }

    #[inline]
    pub fn dense_mut(&mut self, s: DenseSpan) -> (&mut [f32], &mut [f32]) {
        let end = s.b.off + s.b.len;
        self.data[s.w.off..end].split_at_mut(s.w.len)
    }

    #[inline]
    pub fn ln(&self, s: LnSpan) -> (&[f32], &[f32]) {
        (self.slice(s.gamma), self.slice(s.beta))
    }

    #[inline]
    pub fn ln_mut(&mut self, s: LnSpan) -> (&mut [f32], &mut [f32]) {
        let end = s.beta.off + s.beta.len;
        self.data[s.gamma.off..end].split_at_mut(s.gamma.len)
    }

    /// Clamps learned latent queries `Q` to `[-1.0, 1.0]` so `i8` quantization never clips.
    pub fn clamp_latents(&mut self) {
        let s = self.layout.latents;
        for v in &mut self.data[s.off..s.off + s.len] {
            *v = v.clamp(-1.0, 1.0);
        }
    }

    /// FNV-1a 64 over every parameter's IEEE 754 bits.
    pub fn digest(&self) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for b in self.data.iter().flat_map(|v| v.to_bits().to_le_bytes()) {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
        h
    }
}
