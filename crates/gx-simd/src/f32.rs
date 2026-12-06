//! The trainer's `f32` kernels: one canonical order of operations for every
//! sum, so a seed and a corpus give the same weights on any machine and at
//! any [`Level`]. Floats live in the trainer only; inference stays exact
//! integer (the crate doc).
//!
//! Design: [blog 24](../../../docs/blog/24-one-interface-for-nets.md) and the
//! nets plan's trainer section ("the same weights on any box"); crate graph
//! and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! **The specification.** Each function in `spec` is the definition: plain
//! IEEE 754 single `+`, `*` and `/` (round to nearest even, subnormals kept),
//! each rounded once, in the order written. Rust never fuses a multiply and an
//! add, and never reassociates a float expression, so the compiler may
//! vectorise this code only across independent lanes: every level runs the
//! same source and returns the same bits, which the tests hold at every level
//! the host has.
//!
//! - A **dot** (both sides contiguous: [`dot`], [`sum`], [`gemm`]) runs in 16
//!   lanes: lane `j` adds `a[i] * b[i]` for `i = j, j + 16, ...` in turn,
//!   starting at `+0`; then the lanes fold as `l[j] = l[j] + l[j + w]` for
//!   `w = 8, 4, 2, 1`; a bias is added last.
//! - A **strided sum** ([`gemm_nn`], [`gemm_tn`], [`sum_rows`]) adds its terms
//!   into the existing output one at a time in index order (the outputs are
//!   the lanes).
//! - **Element-wise** kernels ([`axpy`], [`scale`], [`clamp`], [`gate`])
//!   have no order to fix.
//!
//! **Error.** A dot of `n` terms is within `g(ceil(n / 16) + 5)` times the sum
//! of the terms' sizes of the exact value, `g(L) = L u / (1 - L u)`, `u =
//! 2^-24` (one rounding per product, per lane add, per fold); a strided sum of
//! `k` terms within `g(k + 1)` times the sizes of the terms and the starting
//! value.
//!
//! **Not a number.** Every result that is not NaN is specified bit for bit,
//! infinities included. A NaN result is a NaN; its sign and payload are not
//! specified (they differ between CPUs). The trainer refuses one with
//! [`finite`] rather than carry it.

use crate::gemm::len;
use crate::{Dims, Level, ShapeError};

/// Lanes of a dot.
pub const LANES: usize = 16;

/// Runs kernel `$f` at `$l`: the specification on every level for now.
macro_rules! run {
    ($l:expr, $f:ident($($a:expr),*)) => {{
        let _ = $l;
        spec::$f($($a),*)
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

/// The first value that is NaN or infinite, refused by index.
pub fn finite(x: &[f32]) -> Result<(), ShapeError> {
    match x.iter().position(|v| !v.is_finite()) {
        Some(index) => Err(ShapeError::NonFinite { index }),
        None => Ok(()),
    }
}

/// The specification: each kernel after its checks. Inlined into every
/// level's code, so the same source compiles once per instruction set.
pub(crate) mod spec {
    use super::LANES;
    use crate::Dims;

    /// The fold: `l[j] = l[j] + l[j + w]` for `w = 8, 4, 2, 1`. Never
    /// inlined: inlined, the vectoriser split a dot's 16 lanes into pairs
    /// (a third of the speed); out of line, a lane array is one register.
    #[inline(never)]
    fn fold(mut l: [f32; LANES]) -> f32 {
        for w in [8, 4, 2, 1] {
            for j in 0..w {
                l[j] += l[j + w];
            }
        }
        l[0]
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
    pub(crate) fn gemm_tn(a: &[f32], b: &[f32], d: Dims, out: &mut [f32]) {
        for i in 0..d.m {
            rank_k(&mut out[i * d.n..][..d.n], |s| a[s * d.m + i], b, d.k, d.n);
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
}
