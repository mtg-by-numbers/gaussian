//! `gx-infer::attn`: `attn/1`, the exact integer Perceiver / ISAB architecture
//! over `rows/3` features (`front = 3`).
//!
//! Design: `docs/search-bot.md` ("rows/3 and attn/1").
//!
//! Every kernel is exact integer arithmetic (`#![forbid(unsafe_code)]`, zero
//! floating point, zero heap allocation during `eval` / `eval_view`), so every
//! [`gx_simd::Level`] and every machine produces the exact same bits:
//!
//! 1. **Front end (`front = 3`)**: `rows/3` `u7` (`0..=127`) features via
//!    `gx_encode::rows::v3::{encode_obs_v3, encode_view_v3}` over `rows/2`'s
//!    pinned schema (`ROWS_2`), optionally enriched with `CardFacts`.
//! 2. **Perceiver / ISAB object encoder**:
//!    - `obj_in: Dense(72 -> d)` (`u7`)
//!    - Learned latent queries `Q: K x d` (`i8` in `-127..=127`)
//!    - `k_proj: Dense(d -> d)` (signed `requant_i8` -> `i8`),
//!      `v_proj: Dense(d -> d)` (`u7`)
//!    - Multi-head cross-attention (`H` heads, `d_head = d / H`): exact `i32`
//!      dot products `Q · K^T`, `fixed::softmax_q16` at `attn_shift`, exact
//!      Q16 weighted average over `V` -> `u7` (zeros when `N == 0`)
//!    - `o_proj: Dense(d -> d)` (signed `requant_i8` -> `i8`, skipped when
//!      `N == 0`), residual `+ Q`, integer [`LayerNorm`] `ln_attn` -> `u7`
//!    - Latent FFN: `ffn1: Dense(d -> 2*d)` (`u7`), `ffn2: Dense(2*d -> d)`
//!      (signed `requant_i8` -> `i8`), residual `+ lat1`, integer [`LayerNorm`]
//!      `ln_ffn` -> `lat2` (`K * d` `u7`)
//! 3. **Seat-equivariant trunk & value head**:
//!    - `seat_enc: Dense(28 -> d_seat)` (`u7`) per seat row `r in 0..m`
//!    - Permutation-invariant `seat_ctx` (exact integer mean over `m` seats)
//!    - `trunk_in[r] = [game (8), seat_emb[r] (d_seat), seat_ctx (d_seat), lat2 (K*d)]`
//!    - `trunk1: Dense(trunk_in -> h_trunk)` (`u7`) -> `ln_trunk` -> `t1` (`u7`)
//!    - `trunk2: Dense(h_trunk -> h_trunk)` (`u7`) -> residual `min(t1 + t2, 127)` -> `t` (`u7`)
//!    - `val_head: Dense(h_trunk -> 1)` -> `softmax_q16` at `val_head.shift` -> `POT` shares
//! 4. **Option-set context (`opt_ctx`) policy head** (skipped when `!want.policy` or `M == 0`):
//!    - `opt_in: Dense(32 + 3*d -> d_opt)` (`u7`) over `[opt3, subj_emb, tgt_emb, att_emb]`
//!    - `opt_mean`, `opt_max` over `0..M` via `gx_simd::{pool_sum, pool_max}`
//!    - `pol1: Dense(3*d_opt + h_trunk -> d_pol)` (`u7`) over `[opt_emb[m], t_viewer, opt_mean, opt_max]`
//!    - `pol2: Dense(d_pol -> 1)` -> Q16 `LOGIT_SHIFT` logits

pub mod model;
pub mod net;
mod stage1;

pub use model::{Attn, Layers};
pub use net::{AttnArch, test_net, test_net_cfg, test_net_cfg_front, write_net};

use gx_encode::rows::v3::{FRONT_V3, GAME3_DIM, OBJ3_CARDLIB_DIM, OBJ3_DIM, OPT3_DIM, SEAT3_DIM};

/// The architecture's registry name.
pub const NAME: &str = "attn";
/// The architecture's major version.
pub const MAJOR: u16 = 1;
/// The front-end version `attn/1` reads (`rows/3` features over `rows/2` schema).
pub const FRONT: u32 = FRONT_V3;
/// The front end of a net trained without [`CardFacts`](gx_encode::facts::CardFacts):
/// [`FRONT`]'s features with every fact absent, whatever the view carries. The
/// trainer writes it, so a net reads in play what it read in training.
pub const FRONT_NO_FACTS: u32 = 5;
/// The front end of an `attn/1` net augmented with a frozen 64D card-library
/// vector appended to each known object's `rows/3` row (`72 + 64 = 136` bytes).
pub const FRONT_CARDLIB: u32 = 6;
/// The encoder schema name `attn/1` pins.
pub const ENCODER: &str = "rows/2";

/// `LAYR` entry kind: 8-word hyperparameter config block.
pub const KIND_CONFIG: u8 = 0;
/// `LAYR` entry kind: `Dense` (`Dense::bytes`).
pub const KIND_DENSE: u8 = 1;
/// `LAYR` entry kind: learned latent queries `Q` (`K * d` `i8` bytes).
pub const KIND_LATENTS: u8 = 2;
/// `LAYR` entry kind: integer [`LayerNorm`] (`2 * dim` little-endian `i32`s).
pub const KIND_LAYERNORM: u8 = 3;

/// Number of `LAYR` entries in an `attn/1` `gxnet/2` file.
pub const LAYER_COUNT: usize = 18;

/// Q8 fixed-point unit (`1.0`) for [`LayerNorm`] parameters and intermediates.
pub const LN_Q8: i64 = 256;
/// Variance epsilon in Q16 (`16 / 65536` ≈ `2.44e-4`, `std_q8 >= 4`).
pub const LN_EPS_Q16: u64 = 16;

/// Parameterised dimensions and shifts of an `attn/1` model (layer 0 in `LAYR`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cfg {
    /// Number of learned latent queries `K` (`1..=16`, default `4`).
    pub k_latents: usize,
    /// Perceiver model width `d` (`4..=128`, multiple of 4, default `32`).
    pub d_model: usize,
    /// Attention head count `H` (`1..=16`, divides `d_model`, default `4`).
    pub n_heads: usize,
    /// Seat embedding width `d_seat` (`4..=128`, multiple of 4, default `32`).
    pub d_seat: usize,
    /// Trunk hidden width `h_trunk` (`4..=256`, multiple of 4, default `64`).
    pub h_trunk: usize,
    /// Option embedding width `d_opt` (`4..=128`, multiple of 4, default `32`).
    pub d_opt: usize,
    /// Policy hidden width `d_pol` (`4..=128`, multiple of 4, default `32`).
    pub d_pol: usize,
    /// `softmax_q16` shift for attention scores (`0..=24`, default `12`).
    pub attn_shift: u8,
}

impl Cfg {
    /// Default `M4b` Perceiver/ISAB configuration (`K=4, d=32, H=4, d_seat=32, h_trunk=64, d_opt=32, d_pol=32`).
    pub const DEFAULT: Cfg = Cfg {
        k_latents: 4,
        d_model: 32,
        n_heads: 4,
        d_seat: 32,
        h_trunk: 64,
        d_opt: 32,
        d_pol: 32,
        attn_shift: 12,
    };

    /// Validates all dimension bounds and divisibility invariants.
    pub fn validate(&self) -> Result<(), &'static str> {
        if !(1..=16).contains(&self.k_latents) {
            return Err("attn/1 k_latents out of 1..=16");
        }
        if !(4..=128).contains(&self.d_model) || !self.d_model.is_multiple_of(4) {
            return Err("attn/1 d_model must be a multiple of 4 in 4..=128");
        }
        if !(1..=16).contains(&self.n_heads) || !self.d_model.is_multiple_of(self.n_heads) {
            return Err("attn/1 n_heads must be in 1..=16 and divide d_model");
        }
        if !(4..=128).contains(&self.d_seat) || !self.d_seat.is_multiple_of(4) {
            return Err("attn/1 d_seat must be a multiple of 4 in 4..=128");
        }
        if !(4..=256).contains(&self.h_trunk) || !self.h_trunk.is_multiple_of(4) {
            return Err("attn/1 h_trunk must be a multiple of 4 in 4..=256");
        }
        if !(4..=128).contains(&self.d_opt) || !self.d_opt.is_multiple_of(4) {
            return Err("attn/1 d_opt must be a multiple of 4 in 4..=128");
        }
        if !(4..=128).contains(&self.d_pol) || !self.d_pol.is_multiple_of(4) {
            return Err("attn/1 d_pol must be a multiple of 4 in 4..=128");
        }
        if self.attn_shift > 24 {
            return Err("attn/1 attn_shift past 24");
        }
        Ok(())
    }

    /// Per-head dimension `d_model / n_heads`.
    #[inline]
    pub const fn d_head(&self) -> usize {
        self.d_model / self.n_heads
    }

    /// Trunk input width: `game (8) + seat_emb (d_seat) + seat_ctx (d_seat) + latents (K * d)`.
    #[inline]
    pub const fn trunk_in(&self) -> usize {
        GAME3_DIM + 2 * self.d_seat + self.k_latents * self.d_model
    }

    /// Option encoder input width: `opt3 (32) + 3 * d_model` (`[opt, subj, tgt, att]`).
    #[inline]
    pub const fn opt_in(&self) -> usize {
        OPT3_DIM + 3 * self.d_model
    }

    /// Policy hidden input width: `opt_emb (d_opt) + t_viewer (h_trunk) + opt_mean (d_opt) + opt_max (d_opt)`.
    #[inline]
    pub const fn pol1_in(&self) -> usize {
        3 * self.d_opt + self.h_trunk
    }

    /// Serialises this config into layer 0's 32-byte payload (8 little-endian `u32`s).
    pub fn to_bytes(&self) -> Vec<u8> {
        let words = [
            self.k_latents as u32,
            self.d_model as u32,
            self.n_heads as u32,
            self.d_seat as u32,
            self.h_trunk as u32,
            self.d_opt as u32,
            self.d_pol as u32,
            u32::from(self.attn_shift),
        ];
        let mut out = Vec::with_capacity(32);
        for w in words {
            out.extend_from_slice(&w.to_le_bytes());
        }
        out
    }

    /// Parses and validates layer 0's 32-byte payload.
    pub fn from_bytes(b: &[u8]) -> Result<Cfg, &'static str> {
        if b.len() != 32 {
            return Err("attn/1 config layer must be 32 bytes");
        }
        let words: Vec<u32> = b
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| u32::from_le_bytes(*c))
            .collect();
        let attn_shift = u8::try_from(words[7]).map_err(|_| "attn/1 attn_shift past 24")?;
        let cfg = Cfg {
            k_latents: words[0] as usize,
            d_model: words[1] as usize,
            n_heads: words[2] as usize,
            d_seat: words[3] as usize,
            h_trunk: words[4] as usize,
            d_opt: words[5] as usize,
            d_pol: words[6] as usize,
            attn_shift,
        };
        cfg.validate()?;
        Ok(cfg)
    }

    /// Expected `(kind, k, n)` for all [`LAYER_COUNT`] `LAYR` entries at [`FRONT`].
    pub fn shapes(&self) -> [(u8, u32, u32); LAYER_COUNT] {
        self.shapes_for_front(FRONT)
    }

    /// Expected `(kind, k, n)` for all [`LAYER_COUNT`] `LAYR` entries at `front`.
    pub fn shapes_for_front(&self, front: u32) -> [(u8, u32, u32); LAYER_COUNT] {
        let obj_dim = if front == FRONT_CARDLIB {
            OBJ3_CARDLIB_DIM as u32
        } else {
            OBJ3_DIM as u32
        };
        let (k, d, ds, ht, do_, dp) = (
            self.k_latents as u32,
            self.d_model as u32,
            self.d_seat as u32,
            self.h_trunk as u32,
            self.d_opt as u32,
            self.d_pol as u32,
        );
        [
            (KIND_CONFIG, 0, 8),
            (KIND_DENSE, obj_dim, d),
            (KIND_LATENTS, k, d),
            (KIND_DENSE, d, d),
            (KIND_DENSE, d, d),
            (KIND_DENSE, d, d),
            (KIND_LAYERNORM, d, d),
            (KIND_DENSE, d, 2 * d),
            (KIND_DENSE, 2 * d, d),
            (KIND_LAYERNORM, d, d),
            (KIND_DENSE, SEAT3_DIM as u32, ds),
            (KIND_DENSE, self.trunk_in() as u32, ht),
            (KIND_LAYERNORM, ht, ht),
            (KIND_DENSE, ht, ht),
            (KIND_DENSE, ht, 1),
            (KIND_DENSE, self.opt_in() as u32, do_),
            (KIND_DENSE, self.pol1_in() as u32, dp),
            (KIND_DENSE, dp, 1),
        ]
    }

    /// Total learnable parameter count (weights + biases + latents + LayerNorm gamma/beta).
    pub fn param_count(&self) -> usize {
        let mut total = 0usize;
        for (kind, k, n) in self.shapes() {
            let (k, n) = (k as usize, n as usize);
            total += match kind {
                KIND_DENSE => k * n + n,
                KIND_LATENTS => k * n,
                KIND_LAYERNORM => 2 * n,
                _ => 0,
            };
        }
        total
    }
}

/// Exact integer affine LayerNorm producing `u7` (`0..=127`) activations.
///
/// Parameters `gamma` and `beta` are stored in Q8 fixed-point (`256 = 1.0`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerNorm {
    /// Scale per channel in Q8 (`256 = 1.0`).
    pub gamma: Vec<i32>,
    /// Bias per channel in Q8 (`256 = 1.0`, in `u7` output units).
    pub beta: Vec<i32>,
}

impl LayerNorm {
    /// Serialises `gamma` then `beta` as little-endian `i32`s (`8 * dim` bytes).
    pub fn bytes(gamma: &[i32], beta: &[i32]) -> Vec<u8> {
        let mut out = Vec::with_capacity(4 * (gamma.len() + beta.len()));
        for &g in gamma {
            out.extend_from_slice(&g.to_le_bytes());
        }
        for &b in beta {
            out.extend_from_slice(&b.to_le_bytes());
        }
        out
    }

    /// Reads a [`LayerNorm`] of width `dim` from [`LayerNorm::bytes`].
    pub fn read(b: &[u8], dim: usize) -> Result<LayerNorm, &'static str> {
        if dim == 0 || b.len() != 8 * dim {
            return Err("a layernorm layer's length is not 8 * dim");
        }
        let mut words = b.as_chunks::<4>().0.iter().map(|c| i32::from_le_bytes(*c));
        let gamma: Vec<i32> = words.by_ref().take(dim).collect();
        let beta: Vec<i32> = words.take(dim).collect();
        Ok(LayerNorm { gamma, beta })
    }

    /// Normalises `x` (`dim` `i32` values) into `out` (`dim` `u7` values in `0..=127`).
    ///
    /// Exact integer arithmetic:
    /// 1. `mean_q8 = (sum_j x[j] * 256) / dim`
    /// 2. `var_q16 = (sum_j (x[j] * 256 - mean_q8)^2) / dim`
    /// 3. `std_q8 = isqrt(var_q16 + LN_EPS_Q16).max(1)`
    /// 4. `norm_q8 = ((x[j] * 256 - mean_q8) * 256) / std_q8`
    /// 5. `out[j] = clamp((norm_q8 * gamma[j] + beta[j] * 256 + 32768) >> 16, 0, 127)`
    #[inline]
    pub fn apply(&self, x: &[i32], out: &mut [u8]) {
        let d = self.gamma.len();
        debug_assert_eq!(x.len(), d);
        debug_assert_eq!(out.len(), d);
        let d_i64 = d as i64;
        let sum: i64 = x.iter().map(|&v| i64::from(v)).sum();
        let mean_q8 = if d.is_power_of_two() && d <= LN_Q8 as usize {
            sum << (8 - d.trailing_zeros())
        } else {
            (sum * LN_Q8) / d_i64
        };
        let mut sq_sum: i64 = 0;
        for &v in x {
            let diff = (i64::from(v) << 8) - mean_q8;
            sq_sum += diff * diff;
        }
        let var_q16 = if d.is_power_of_two() {
            (sq_sum as u64) >> d.trailing_zeros()
        } else {
            (sq_sum / d_i64).max(0) as u64
        };
        let std_q8 = (var_q16.saturating_add(LN_EPS_Q16)).isqrt().max(1);
        if std_q8 == 1 {
            for ((&v, (&g, &b)), dst) in x
                .iter()
                .zip(self.gamma.iter().zip(&self.beta))
                .zip(out.iter_mut())
            {
                let norm_q8 = ((i64::from(v) << 8) - mean_q8) << 8;
                let y_q16 = norm_q8 * i64::from(g) + (i64::from(b) << 8);
                *dst = ((y_q16 + 32_768) >> 16).clamp(0, 127) as u8;
            }
            return;
        }
        // Single 64-bit Q64 reciprocal (`u64::MAX / std_q8`, no 128-bit `__udivti3`)
        // replaces `d` signed hardware `idiv`s: for any `std_q8 >= 2` and `mag: u64`,
        // `floor((2^64 - 1) / std_q8) <= floor(2^64 / std_q8)` and
        // `(mag * inv) >> 64` is either exact `mag / std_q8` or one below it.
        let inv = u64::MAX / std_q8;
        for ((&v, (&g, &b)), dst) in x
            .iter()
            .zip(self.gamma.iter().zip(&self.beta))
            .zip(out.iter_mut())
        {
            let num = ((i64::from(v) << 8) - mean_q8) << 8;
            let mag = num.unsigned_abs();
            let mut q = ((u128::from(mag) * u128::from(inv)) >> 64) as u64;
            q += u64::from(mag - q * std_q8 >= std_q8);
            let norm_q8 = if num < 0 { -(q as i64) } else { q as i64 };
            let y_q16 = norm_q8 * i64::from(g) + (i64::from(b) << 8);
            *dst = ((y_q16 + 32_768) >> 16).clamp(0, 127) as u8;
        }
    }

    /// Normalises `x` (`dim` `u8` values) in place into `u7` (`0..=127`) values
    /// via [`gx_simd::layernorm_u7`], bit-exact with [`Self::apply`].
    #[inline]
    pub fn apply_u7_in_place(
        &self,
        level: gx_simd::Level,
        x: &mut [u8],
    ) -> Result<(), gx_simd::ShapeError> {
        gx_simd::layernorm_u7(level, x, &self.gamma, &self.beta, LN_EPS_Q16)
    }
}

/// Signed requantisation: `out[i] = clamp((acc[i] * mult + 2^(shift - 1)) >> shift, -127, 127)`
/// stored as `i8 as u8` into `out`. Matches `gx_simd::requant`'s rounding (halves up in `i64`).
#[inline]
pub fn requant_i8(acc: &[i32], mult: i32, shift: u8, out: &mut [u8]) {
    debug_assert!((1..=62).contains(&shift));
    debug_assert_eq!(acc.len(), out.len());
    let round = 1i64 << (shift - 1);
    let m = i64::from(mult);
    for (&a, dst) in acc.iter().zip(out.iter_mut()) {
        let v = ((i64::from(a) * m + round) >> shift).clamp(-127, 127) as i8;
        *dst = v as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply_reference(ln: &LayerNorm, x: &[i32], out: &mut [u8]) {
        let d = ln.gamma.len() as i64;
        let sum: i64 = x.iter().map(|&v| i64::from(v)).sum();
        let mean_q8 = (sum * LN_Q8) / d;
        let mut sq_sum: i64 = 0;
        for &v in x {
            let diff = i64::from(v) * LN_Q8 - mean_q8;
            sq_sum += diff * diff;
        }
        let var_q16 = (sq_sum / d).max(0) as u64;
        let std_q8 = (var_q16.saturating_add(LN_EPS_Q16)).isqrt().max(1) as i64;
        for ((&v, (&g, &b)), dst) in x
            .iter()
            .zip(ln.gamma.iter().zip(&ln.beta))
            .zip(out.iter_mut())
        {
            let diff_q8 = i64::from(v) * LN_Q8 - mean_q8;
            let norm_q8 = (diff_q8 * LN_Q8) / std_q8;
            let y_q16 = norm_q8 * i64::from(g) + i64::from(b) * LN_Q8;
            *dst = ((y_q16 + 32_768) >> 16).clamp(0, 127) as u8;
        }
    }

    #[test]
    fn layernorm_apply_matches_reference_across_widths_and_ranges() {
        let mut state: u64 = 0x517c_c1b7_2722_0a95;
        let mut next = || -> i32 {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            (state >> 32) as i32
        };

        for &d in &[1usize, 3, 4, 7, 13, 32, 64, 256, 300] {
            let gamma: Vec<i32> = (0..d).map(|_| (next() % 1024) - 512).collect();
            let beta: Vec<i32> = (0..d).map(|_| (next() % 32768) - 16384).collect();
            let ln = LayerNorm { gamma, beta };
            let cases: Vec<Vec<i32>> = vec![
                vec![0; d],
                vec![-127; d],
                vec![254; d],
                (0..d).map(|_| (next() % 511) - 255).collect(),
                (0..d).map(|_| (next() % 200_001) - 100_000).collect(),
                (0..d)
                    .map(|i| if i % 2 == 0 { -200 } else { -199 })
                    .collect(),
            ];
            let mut got = vec![0u8; d];
            let mut want = vec![0u8; d];
            for x in &cases {
                ln.apply(x, &mut got);
                apply_reference(&ln, x, &mut want);
                assert_eq!(got, want, "mismatch for d={d}");
            }
            let u7: Vec<u8> = (0..d)
                .map(|_| (next().unsigned_abs() % 128) as u8)
                .collect();
            let u7_i32: Vec<i32> = u7.iter().map(|&v| i32::from(v)).collect();
            ln.apply(&u7_i32, &mut want);
            for lv in gx_simd::Level::detect().available() {
                let mut got_u7 = u7.clone();
                ln.apply_u7_in_place(lv, &mut got_u7).expect("apply_u7");
                assert_eq!(got_u7, want, "apply_u7 mismatch for d={d} at {}", lv.name());
            }
        }
    }
}
