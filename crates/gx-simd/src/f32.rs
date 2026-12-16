//! The trainer's `f32` kernels: one canonical order of operations for every
//! sum, so a seed and a corpus give the same weights on any machine and at
//! any [`Level`]. Floats live in the trainer only; inference stays exact
//! integer (the crate doc).
//!
//! Design: [the net contract](../../../docs/search-bot.md#nets-the-model-contract) and the
//! nets plan's trainer section ("the same weights on any box"); crate graph
//! and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! **The specification.** Each function in `spec` is the definition: plain
//! IEEE 754 single `+`, `*` and `/` (round to nearest even, subnormals kept),
//! each rounded once, in the order written. Rust never fuses a multiply and an
//! add, and never reassociates a float expression, so the compiler may
//! vectorise this code only across independent lanes: every level runs the
//! same source (inside a `#[target_feature]` function on x86) and returns the
//! same bits, which the tests hold at every level the host has.
//!
//! - A **dot** (both sides contiguous: [`dot`], [`sum`], [`gemm`]) runs in 16
//!   lanes: lane `j` adds `a[i] * b[i]` for `i = j, j + 16, ...` in turn,
//!   starting at `+0`; then the lanes fold as `l[j] = l[j] + l[j + w]` for
//!   `w = 8, 4, 2, 1`; a bias is added last.
//! - A **strided sum** ([`gemm_nn`], [`gemm_tn`], [`sum_rows`]) adds its terms
//!   into the existing output one at a time in index order (the outputs are
//!   the lanes).
//! - **Element-wise** kernels ([`axpy`], [`scale`], [`clamp`], [`gate`],
//!   [`exp`], [`ln`]) have no order to fix.
//!
//! **Error.** A dot of `n` terms is within `g(ceil(n / 16) + 5)` times the sum
//! of the terms' sizes of the exact value, `g(L) = L u / (1 - L u)`, `u =
//! 2^-24` (one rounding per product, per lane add, per fold); a strided sum of
//! `k` terms within `g(k + 1)` times the sizes of the terms and the starting
//! value. [`exp`] is within 0.94 ulp of the true value wherever the result is
//! normal and within 0.75 of a unit of `2^-149` below; [`ln`] within 0.96 ulp
//! on every positive finite input (each measured against `f64` over every
//! `f32` of its domain; the tests sweep a sample to 1 ulp).
//!
//! **Not a number.** Every result that is not NaN is specified bit for bit,
//! infinities included. A NaN result is a NaN; its sign and payload are not
//! specified (they differ between CPUs). The trainer refuses one with
//! [`finite`] rather than carry it.

mod qat;

use crate::gemm::len;
use crate::{Dims, Level, ShapeError};

/// Lanes of a dot.
pub const LANES: usize = 16;

/// Runs kernel `$f` at `$l`: through the x86 tiers, else the specification.
macro_rules! run {
    ($l:expr, $f:ident($($a:expr),*)) => {{
        #[cfg(target_arch = "x86_64")]
        {
            crate::x86::f32k::$f($l, $($a),*)
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            let _ = $l;
            spec::$f($($a),*)
        }
    }};
}

/// `sum over i of a[i] * b[i]` in the dot order.
pub fn dot(level: Level, a: &[f32], b: &[f32]) -> Result<f32, ShapeError> {
    len("b", Some(a.len()), b.len())?;
    Ok(run!(level, dot(a, b)))
}

/// `sum over i of x[i]` in the dot order (equal to a dot with ones).
pub fn sum(level: Level, x: &[f32]) -> f32 {
    run!(level, sum(x))
}

/// `out[r][j] = dot(x[r], w[j]) + bias[j]`: `x` is `m` rows of `k`, `w` is `n`
/// rows of `k` (output by input), `out` `m` rows of `n`, overwritten. Without
/// a bias `out[r][j]` is the dot alone. Any `k`.
pub fn gemm(
    level: Level,
    x: &[f32],
    w: &[f32],
    bias: Option<&[f32]>,
    d: Dims,
    out: &mut [f32],
) -> Result<(), ShapeError> {
    len("x", d.m.checked_mul(d.k), x.len())?;
    len("w", d.n.checked_mul(d.k), w.len())?;
    if let Some(b) = bias {
        len("bias", Some(d.n), b.len())?;
    }
    len("out", d.m.checked_mul(d.n), out.len())?;
    run!(level, gemm(x, w, bias, d, out));
    Ok(())
}

/// `out[r][c] += sum over t of a[r][t] * b[t][c]`, `t` in order: `a` is `m`
/// rows of `k`, `b` `k` rows of `n`, `out` `m` rows of `n`. The backward
/// pass's input gradient: `dx += dy . w` with `a = dy`, `b = w`.
pub fn gemm_nn(
    level: Level,
    a: &[f32],
    b: &[f32],
    d: Dims,
    out: &mut [f32],
) -> Result<(), ShapeError> {
    len("a", d.m.checked_mul(d.k), a.len())?;
    len("b", d.k.checked_mul(d.n), b.len())?;
    len("out", d.m.checked_mul(d.n), out.len())?;
    run!(level, gemm_nn(a, b, d, out));
    Ok(())
}

/// `out[r][c] = sum over t of a[r][t] * b[t][c]`, `t` in order (overwrites
/// `out`, bit-exact with zeroing `out` then calling [`gemm_nn`]).
pub fn gemm_nn_set(
    level: Level,
    a: &[f32],
    b: &[f32],
    d: Dims,
    out: &mut [f32],
) -> Result<(), ShapeError> {
    len("a", d.m.checked_mul(d.k), a.len())?;
    len("b", d.k.checked_mul(d.n), b.len())?;
    len("out", d.m.checked_mul(d.n), out.len())?;
    run!(level, gemm_nn_set(a, b, d, out));
    Ok(())
}

/// `out[i][c] += sum over s of a[s][i] * b[s][c]`, `s` in order: `a` is `k`
/// rows of `m`, `b` `k` rows of `n`, `out` `m` rows of `n`. The backward
/// pass's weight gradient: `dw += dy^T . x` with `a = dy`, `b = x`.
pub fn gemm_tn(
    level: Level,
    a: &[f32],
    b: &[f32],
    d: Dims,
    out: &mut [f32],
) -> Result<(), ShapeError> {
    len("a", d.k.checked_mul(d.m), a.len())?;
    len("b", d.k.checked_mul(d.n), b.len())?;
    len("out", d.m.checked_mul(d.n), out.len())?;
    run!(level, gemm_tn(a, b, d, out));
    Ok(())
}

/// `out[i][c] = sum over s of a[s][i] * b[s][c]`, `s` in order (overwrites
/// `out`, bit-exact with zeroing `out` then calling [`gemm_tn`]).
pub fn gemm_tn_set(
    level: Level,
    a: &[f32],
    b: &[f32],
    d: Dims,
    out: &mut [f32],
) -> Result<(), ShapeError> {
    len("a", d.k.checked_mul(d.m), a.len())?;
    len("b", d.k.checked_mul(d.n), b.len())?;
    len("out", d.m.checked_mul(d.n), out.len())?;
    run!(level, gemm_tn_set(a, b, d, out));
    Ok(())
}

/// Exact-order reduction across slices: `dst[i] = (if accum { dst[i] } else { 0.0 }) + srcs[0][i] + srcs[1][i] + ...`
/// in strict ascending `srcs` order.
pub fn sum_slices(
    level: Level,
    dst: &mut [f32],
    srcs: &[&[f32]],
    accum: bool,
) -> Result<(), ShapeError> {
    let n = dst.len();
    for s in srcs {
        len("src", Some(n), s.len())?;
    }
    run!(level, sum_slices(dst, srcs, accum));
    Ok(())
}

/// `y[i] = y[i] + a * x[i]`. With `a = 1` it adds `x` exactly once a term.
pub fn axpy(level: Level, a: f32, x: &[f32], y: &mut [f32]) -> Result<(), ShapeError> {
    len("y", Some(x.len()), y.len())?;
    run!(level, axpy(a, x, y));
    Ok(())
}

/// `x[i] = a * x[i]`.
pub fn scale(level: Level, a: f32, x: &mut [f32]) {
    run!(level, scale(a, x));
}

/// `out[c] += x[r][c]` for each row `r` of `width` in order: a bias gradient.
pub fn sum_rows(level: Level, x: &[f32], width: usize, out: &mut [f32]) -> Result<(), ShapeError> {
    len("out", Some(width), out.len())?;
    let rows = x.len().checked_div(width).unwrap_or(0);
    len("x", rows.checked_mul(width), x.len())?;
    run!(level, sum_rows(x, width, out));
    Ok(())
}

/// `out[i] = x[i]` cut to `lo..=hi`, and `mask[i]` whether `lo < x[i] < hi`
/// (the gradient passes): a clamped ReLU is `clamp(0, hi)`. A NaN passes
/// through with a false mask. Refuses bounds that are NaN or out of order.
pub fn clamp(
    level: Level,
    x: &[f32],
    lo: f32,
    hi: f32,
    out: &mut [f32],
    mask: &mut [bool],
) -> Result<(), ShapeError> {
    if lo.is_nan() || hi.is_nan() || lo > hi {
        return Err(ShapeError::Bounds);
    }
    len("out", Some(x.len()), out.len())?;
    len("mask", Some(x.len()), mask.len())?;
    run!(level, clamp(x, lo, hi, out, mask));
    Ok(())
}

/// `out[i] = max(x[i], 0)` and its mask (`x[i] > 0`): [`clamp`] to `0..=inf`.
pub fn relu(level: Level, x: &[f32], out: &mut [f32], mask: &mut [bool]) -> Result<(), ShapeError> {
    clamp(level, x, 0.0, f32::INFINITY, out, mask)
}

/// `out[i] = dy[i]` where `mask[i]`, else `+0`: a mask's backward pass (a
/// select, so a masked NaN or infinity does not leak).
pub fn gate(level: Level, dy: &[f32], mask: &[bool], out: &mut [f32]) -> Result<(), ShapeError> {
    len("mask", Some(dy.len()), mask.len())?;
    len("out", Some(dy.len()), out.len())?;
    run!(level, gate(dy, mask, out));
    Ok(())
}

/// `out[i] = exp(x[i])`, by [`exp`].
pub fn exp_all(level: Level, x: &[f32], out: &mut [f32]) -> Result<(), ShapeError> {
    len("out", Some(x.len()), out.len())?;
    run!(level, exp_all(x, out));
    Ok(())
}

/// `out[i] = ln(x[i])`, by [`ln`].
pub fn ln_all(level: Level, x: &[f32], out: &mut [f32]) -> Result<(), ShapeError> {
    len("out", Some(x.len()), out.len())?;
    run!(level, ln_all(x, out));
    Ok(())
}

/// `out[i] = (x[i] * 127.0).round_ties_even().clamp(0.0, 127.0) as u8`.
pub fn to_u7(level: Level, x: &[f32], out: &mut [u8]) -> Result<(), ShapeError> {
    len("out", Some(x.len()), out.len())?;
    run!(level, to_u7(x, out));
    Ok(())
}

/// `out[i] = f32::from((x[i] * 127.0).round_ties_even().clamp(0.0, 127.0) as u8)`.
pub fn to_u7_f32(level: Level, x: &[f32], out: &mut [f32]) -> Result<(), ShapeError> {
    len("out", Some(x.len()), out.len())?;
    run!(level, to_u7_f32(x, out));
    Ok(())
}

/// `out[i] = f32::from(src[i] & 0x7f) / 127.0`.
pub fn expand_u7(level: Level, src: &[u8], out: &mut [f32]) -> Result<(), ShapeError> {
    len("out", Some(src.len()), out.len())?;
    run!(level, expand_u7(src, out));
    Ok(())
}

/// Output buffers for one fused [`requant_act`] pass.
pub struct RequantOut<'a> {
    /// Quantised `u8` activations in `0..=127`.
    pub out_u8: &'a mut [u8],
    /// Dequantised float activations `f32::from(out_u8[i]) / 127.0`.
    pub y: &'a mut [f32],
    /// Straight-through clamp mask: `0 < acc[i] * mult < (127 << shift)`.
    pub mask: &'a mut [bool],
    /// Optional integer-valued float activations `f32::from(out_u8[i])`.
    pub ints: Option<&'a mut [f32]>,
}

/// Fused QAT `requant` + clamp mask + `u7 / 127.0` + optional `u7 as f32` output.
pub fn requant_act(
    level: Level,
    acc: &[i32],
    mult: i32,
    shift: u8,
    out: RequantOut<'_>,
) -> Result<(), ShapeError> {
    if !(1..=62).contains(&shift) {
        return Err(ShapeError::Shift(shift));
    }
    let n = acc.len();
    len("out_u8", Some(n), out.out_u8.len())?;
    len("y", Some(n), out.y.len())?;
    len("mask", Some(n), out.mask.len())?;
    if let Some(ref iv) = out.ints {
        len("ints", Some(n), iv.len())?;
    }
    run!(level, requant_act(acc, mult, shift, out));
    Ok(())
}

/// QAT weight quantisation + dequantisation for finite `src` and positive `scale`:
/// `q_out[i] = round_half_away(f64::from(src[i]) / scale).clamp(-127, 127) as i8`
/// and `deq_out[i] = (f64::from(q_out[i]) * scale) as f32`.
pub fn quantize_i8_deq(
    level: Level,
    src: &[f32],
    scale: f64,
    q_out: &mut [i8],
    deq_out: &mut [f32],
) -> Result<(), ShapeError> {
    let n = src.len();
    len("q_out", Some(n), q_out.len())?;
    len("deq_out", Some(n), deq_out.len())?;
    run!(level, quantize_i8_deq(src, scale, q_out, deq_out));
    Ok(())
}

/// Hyperparameters for one fused [`adam_step`] pass.
#[derive(Clone, Copy, Debug)]
pub struct AdamCfg {
    /// Learning rate.
    pub lr: f32,
    /// First moment decay `b1`.
    pub b1: f32,
    /// Second moment decay `b2`.
    pub b2: f32,
    /// Bias correction `1 - b1^t`.
    pub c1: f32,
    /// Bias correction `1 - b2^t`.
    pub c2: f32,
    /// Denominator epsilon.
    pub eps: f32,
    /// Decoupled weight decay (`0.0` disables).
    pub wd: f32,
}

/// One fused Adam / AdamW update pass over equal-length slices `p`, `g`, `m`, `v`.
pub fn adam_step(
    level: Level,
    p: &mut [f32],
    g: &[f32],
    m: &mut [f32],
    v: &mut [f32],
    cfg: AdamCfg,
) -> Result<(), ShapeError> {
    let n = p.len();
    len("g", Some(n), g.len())?;
    len("m", Some(n), m.len())?;
    len("v", Some(n), v.len())?;
    run!(level, adam_step(p, g, m, v, cfg));
    Ok(())
}

/// The first value that is NaN or infinite, refused by index.
pub fn finite(x: &[f32]) -> Result<(), ShapeError> {
    match x.iter().position(|v| !v.is_finite()) {
        Some(index) => Err(ShapeError::NonFinite { index }),
        None => Ok(()),
    }
}

/// `ln 2` split in two: `LN2_HI` has 15 significant bits, so `n * LN2_HI` is
/// exact for every exponent `n` either function meets.
const LN2_HI: f32 = f32::from_bits(0x3f31_7200);
const LN2_LO: f32 = (core::f64::consts::LN_2 - LN2_HI as f64) as f32;
/// `1.5 * 2^23`: adding it rounds a value below `2^22` in size to an integer.
const ROUND: f32 = 12_582_912.0;

/// `e^x`. `x` is cut to `-104..=89` first: below, the result rounds to `+0`;
/// above, to `+inf`. NaN gives NaN. The reduction `x = n ln 2 + r`, `|r| <=
/// ln 2 / 2` (Cody and Waite's split constant; `r` kept as an exact part and
/// a small one), `e^r = 1 + r + r^2 q(r)` with `q` the Taylor series to `r^7 /
/// 7!` in Horner form, then `2^n` as two exact powers of two, so a subnormal
/// result is rounded once.
#[inline(always)]
pub fn exp(x: f32) -> f32 {
    let c = x.clamp(-104.0, 89.0);
    let t = c * core::f32::consts::LOG2_E + ROUND;
    let nf = t - ROUND;
    let n = (t.to_bits() as i32).wrapping_sub(ROUND.to_bits() as i32);
    let (rh, rl) = (c - nf * LN2_HI, -(nf * LN2_LO));
    let r = rh + rl;
    let q = 1.0 / 720.0 + r * (1.0 / 5040.0);
    let q = 1.0 / 24.0 + r * (1.0 / 120.0 + r * q);
    let q = 0.5 + r * (1.0 / 6.0 + r * q);
    let p = 1.0 + (rh + (rl + (r * r) * q));
    let (n1, n2) = (n >> 1, n.wrapping_sub(n >> 1));
    let y = p * pow2(n1) * pow2(n2);
    if x.is_nan() { f32::NAN } else { y }
}

/// `2^n` for `n` in `-126..=127` (other `n`: some finite power; NaN only).
#[inline(always)]
fn pow2(n: i32) -> f32 {
    f32::from_bits((n.wrapping_add(127) as u32 & 0xff) << 23)
}

/// The bits of `sqrt(1/2)` rounded: the reduction's lower end.
const SQRT_HALF_BITS: i32 = 0x3f35_04f3;

/// The natural logarithm. `+0` and `-0` give `-inf`, `+inf` gives `+inf`, a
/// negative value or NaN gives NaN. `x = 2^e m`, `m` in `[sqrt(1/2),
/// sqrt(2))` (subnormals scaled by `2^23` first), `f = m - 1` (exact), `s =
/// f / (2 + f)`, and `ln m = 2 atanh s = f - s (f - 2T)`, `T` the series
/// `s^2/3 + s^4/5 + s^6/7 + s^8/9` (the next term is below `2^-28` of `s`).
#[inline(always)]
pub fn ln(x: f32) -> f32 {
    let sub = x < f32::MIN_POSITIVE;
    let xs = if sub { x * 8_388_608.0 } else { x };
    let ix = (xs.to_bits() as i32).wrapping_sub(SQRT_HALF_BITS);
    let e = (ix >> 23) - if sub { 23 } else { 0 };
    let m = f32::from_bits(((ix & 0x007f_ffff) + SQRT_HALF_BITS) as u32);
    let f = m - 1.0;
    let s = f / (2.0 + f);
    let z = s * s;
    let t2 = z * (2.0 / 3.0 + z * (2.0 / 5.0 + z * (2.0 / 7.0 + z * (2.0 / 9.0))));
    let lm = f - s * (f - t2);
    let ef = e as f32;
    let y = ef * LN2_HI + (ef * LN2_LO + lm);
    if x > 0.0 {
        if x == f32::INFINITY { x } else { y }
    } else if x == 0.0 {
        f32::NEG_INFINITY
    } else {
        f32::NAN
    }
}

/// The specification: each kernel after its checks. Inlined into every
/// level's code, so the same source compiles once per instruction set.
pub(crate) mod spec {
    use super::LANES;
    pub(crate) use super::qat::{expand_u7, quantize_i8_deq, requant_act};
    use crate::Dims;

    /// The fold: `l[j] = l[j] + l[j + w]` for `w = 8, 4, 2, 1`.
    /// Inlined so each SIMD tier (`avx2`, `avx512`) reduces in registers
    /// instead of spilling to a scalar SSE2 call.
    #[inline(always)]
    fn fold(l: [f32; LANES]) -> f32 {
        let a8 = [
            l[0] + l[8],
            l[1] + l[9],
            l[2] + l[10],
            l[3] + l[11],
            l[4] + l[12],
            l[5] + l[13],
            l[6] + l[14],
            l[7] + l[15],
        ];
        let a4 = [a8[0] + a8[4], a8[1] + a8[5], a8[2] + a8[6], a8[3] + a8[7]];
        let a2 = [a4[0] + a4[2], a4[1] + a4[3]];
        a2[0] + a2[1]
    }

    /// One step of a dot: lane `j` adds `x[j] * w[j]`.
    #[inline(always)]
    fn step(l: &mut [f32; LANES], x: &[f32; LANES], w: &[f32; LANES]) {
        for j in 0..LANES {
            l[j] += x[j] * w[j];
        }
    }

    /// The tail of a dot: element `j` past the last full chunk to lane `j`,
    /// as one more step padded with zeros. A lane starts at `+0` and never
    /// holds `-0` (a sum is `-0` only when both terms are), so adding `+0`
    /// leaves every lane's bits as they were.
    #[inline(always)]
    fn tail(l: &mut [f32; LANES], x: &[f32], w: &[f32]) {
        let (mut xp, mut wp) = ([0.0f32; LANES], [0.0f32; LANES]);
        xp[..x.len()].copy_from_slice(x);
        wp[..x.len()].copy_from_slice(&w[..x.len()]);
        step(l, &xp, &wp);
    }

    /// Four dots of `x` with `w0..w3` at once: the order of four calls, their
    /// add chains interleaved (each row of `w` at least as long as `x`).
    #[inline(always)]
    fn dot4(x: &[f32], w: [&[f32]; 4]) -> [f32; 4] {
        let (xc, xt) = x.as_chunks::<LANES>();
        let [w0, w1, w2, w3] = w.map(|r| r[..x.len()].as_chunks::<LANES>());
        let mut l = [[0.0f32; LANES]; 4];
        let [l0, l1, l2, l3] = &mut l;
        for (i, xv) in xc.iter().enumerate() {
            step(l0, xv, &w0.0[i]);
            step(l1, xv, &w1.0[i]);
            step(l2, xv, &w2.0[i]);
            step(l3, xv, &w3.0[i]);
        }
        tail(l0, xt, w0.1);
        tail(l1, xt, w1.1);
        tail(l2, xt, w2.1);
        tail(l3, xt, w3.1);
        l.map(fold)
    }

    #[inline(always)]
    pub(crate) fn dot(a: &[f32], b: &[f32]) -> f32 {
        let (ac, at) = a.as_chunks::<LANES>();
        let (bc, bt) = b[..a.len()].as_chunks::<LANES>();
        let mut l = [0.0f32; LANES];
        for (av, bv) in ac.iter().zip(bc) {
            step(&mut l, av, bv);
        }
        tail(&mut l, at, bt);
        fold(l)
    }

    #[inline(always)]
    pub(crate) fn sum(x: &[f32]) -> f32 {
        let mut l = [0.0f32; LANES];
        for (i, v) in x.iter().enumerate() {
            l[i % LANES] += v;
        }
        fold(l)
    }

    #[inline(always)]
    pub(crate) fn gemm(x: &[f32], w: &[f32], bias: Option<&[f32]>, d: Dims, out: &mut [f32]) {
        const G: usize = 4;
        for r in 0..d.m {
            let xr = &x[r * d.k..][..d.k];
            let or = &mut out[r * d.n..][..d.n];
            let row = |j: usize| &w[j * d.k..][..d.k];
            let mut j = 0;
            while j + G <= d.n {
                let v = dot4(xr, core::array::from_fn(|g| row(j + g)));
                or[j..j + G].copy_from_slice(&v);
                j += G;
            }
            for (jj, o) in or.iter_mut().enumerate().skip(j) {
                *o = dot(xr, row(jj));
            }
            if let Some(b) = bias {
                for (o, b) in or.iter_mut().zip(b) {
                    *o += b;
                }
            }
        }
    }

    /// `o[c] = o[c] + s[0] b[0][c] + s[1] b[1][c] + ...`, left to right: the
    /// terms of up to four `t` per pass over `o`, the order unchanged.
    #[inline(always)]
    fn rank_k(o: &mut [f32], s: impl Fn(usize) -> f32, b: &[f32], k: usize, n: usize) {
        let mut t = 0;
        while t + 4 <= k {
            let (s0, s1, s2, s3) = (s(t), s(t + 1), s(t + 2), s(t + 3));
            let b0 = &b[t * n..][..n];
            let b1 = &b[(t + 1) * n..][..n];
            let b2 = &b[(t + 2) * n..][..n];
            let b3 = &b[(t + 3) * n..][..n];
            for c in 0..n {
                o[c] = (((o[c] + s0 * b0[c]) + s1 * b1[c]) + s2 * b2[c]) + s3 * b3[c];
            }
            t += 4;
        }
        for t in t..k {
            let (st, bt) = (s(t), &b[t * n..][..n]);
            for (oc, bc) in o.iter_mut().zip(bt) {
                *oc += st * bc;
            }
        }
    }

    #[inline(always)]
    pub(crate) fn gemm_nn(a: &[f32], b: &[f32], d: Dims, out: &mut [f32]) {
        for r in 0..d.m {
            let ar = &a[r * d.k..][..d.k];
            rank_k(&mut out[r * d.n..][..d.n], |t| ar[t], b, d.k, d.n);
        }
    }

    #[inline(always)]
    pub(crate) fn gemm_nn_set(a: &[f32], b: &[f32], d: Dims, out: &mut [f32]) {
        out.fill(0.0);
        gemm_nn(a, b, d, out);
    }

    #[inline(always)]
    pub(crate) fn gemm_tn(a: &[f32], b: &[f32], d: Dims, out: &mut [f32]) {
        for i in 0..d.m {
            rank_k(&mut out[i * d.n..][..d.n], |s| a[s * d.m + i], b, d.k, d.n);
        }
    }

    #[inline(always)]
    pub(crate) fn gemm_tn_set(a: &[f32], b: &[f32], d: Dims, out: &mut [f32]) {
        out.fill(0.0);
        gemm_tn(a, b, d, out);
    }

    #[inline(always)]
    pub(crate) fn sum_slices(dst: &mut [f32], srcs: &[&[f32]], accum: bool) {
        if !accum {
            dst.fill(0.0);
        }
        for s in srcs {
            for (d, &v) in dst.iter_mut().zip(*s) {
                *d += v;
            }
        }
    }

    #[inline(always)]
    pub(crate) fn axpy(a: f32, x: &[f32], y: &mut [f32]) {
        for (y, x) in y.iter_mut().zip(x) {
            *y += a * x;
        }
    }

    #[inline(always)]
    pub(crate) fn scale(a: f32, x: &mut [f32]) {
        for v in x {
            *v *= a;
        }
    }

    #[inline(always)]
    pub(crate) fn sum_rows(x: &[f32], width: usize, out: &mut [f32]) {
        if width == 0 {
            return;
        }
        for row in x.chunks_exact(width) {
            for (o, v) in out.iter_mut().zip(row) {
                *o += v;
            }
        }
    }

    #[inline(always)]
    pub(crate) fn clamp(x: &[f32], lo: f32, hi: f32, out: &mut [f32], mask: &mut [bool]) {
        for ((o, m), v) in out.iter_mut().zip(mask.iter_mut()).zip(x) {
            let v = *v;
            *o = if v < lo {
                lo
            } else if v > hi {
                hi
            } else {
                v
            };
            *m = (v > lo) & (v < hi);
        }
    }

    #[inline(always)]
    pub(crate) fn gate(dy: &[f32], mask: &[bool], out: &mut [f32]) {
        for ((o, m), v) in out.iter_mut().zip(mask).zip(dy) {
            *o = if *m { *v } else { 0.0 };
        }
    }

    #[inline(always)]
    pub(crate) fn exp_all(x: &[f32], out: &mut [f32]) {
        for (o, v) in out.iter_mut().zip(x) {
            *o = super::exp(*v);
        }
    }

    #[inline(always)]
    pub(crate) fn ln_all(x: &[f32], out: &mut [f32]) {
        for (o, v) in out.iter_mut().zip(x) {
            *o = super::ln(*v);
        }
    }

    #[inline(always)]
    pub(crate) fn to_u7(x: &[f32], out: &mut [u8]) {
        for (o, &v) in out.iter_mut().zip(x) {
            *o = (v * 127.0).round_ties_even().clamp(0.0, 127.0) as u8;
        }
    }

    #[inline(always)]
    pub(crate) fn to_u7_f32(x: &[f32], out: &mut [f32]) {
        for (o, &v) in out.iter_mut().zip(x) {
            *o = f32::from((v * 127.0).round_ties_even().clamp(0.0, 127.0) as u8);
        }
    }

    #[inline(always)]
    pub(crate) fn adam_step(
        p: &mut [f32],
        g: &[f32],
        m: &mut [f32],
        v: &mut [f32],
        c: super::AdamCfg,
    ) {
        let b1m = 1.0 - c.b1;
        let b2m = 1.0 - c.b2;
        if c.wd > 0.0 {
            for (((pi, &gi), mi), vi) in p.iter_mut().zip(g).zip(m.iter_mut()).zip(v.iter_mut()) {
                let m_new = c.b1 * *mi + b1m * gi;
                let v_new = c.b2 * *vi + b2m * (gi * gi);
                *mi = m_new;
                *vi = v_new;
                let mut w = *pi;
                w -= c.lr * c.wd * w;
                w -= c.lr * (m_new / c.c1) / ((v_new / c.c2).sqrt() + c.eps);
                *pi = w;
            }
        } else {
            for (((pi, &gi), mi), vi) in p.iter_mut().zip(g).zip(m.iter_mut()).zip(v.iter_mut()) {
                let m_new = c.b1 * *mi + b1m * gi;
                let v_new = c.b2 * *vi + b2m * (gi * gi);
                *mi = m_new;
                *vi = v_new;
                *pi -= c.lr * (m_new / c.c1) / ((v_new / c.c2).sqrt() + c.eps);
            }
        }
    }
}
