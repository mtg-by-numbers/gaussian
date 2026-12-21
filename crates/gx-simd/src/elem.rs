//! The element-wise kernels: `requant`, `narrow`, `pool_sum`, `pool_max`,
//! `layernorm_u7`, `argmax`, and `add_row`. Every tier returns the scalar
//! bits; `argmax` runs the scalar code on every level. A few instructions an
//! element, beside a gemm's `k` multiply-adds an output.

use crate::gemm::{acts, bound, len};
#[cfg(not(target_arch = "x86_64"))]
use crate::scalar::portable as kernels;
#[cfg(target_arch = "x86_64")]
use crate::x86 as kernels;
use crate::{Level, ShapeError, scalar};

/// `out[i] = clamp((acc[i] * mult + 2^(shift - 1)) >> shift, 0, 127)`, in
/// `i64` with an arithmetic shift: the product scaled by `2^-shift`, rounded
/// to the nearest integer with halves up. `shift` is 1 to 62. Every level
/// gives the scalar bits.
pub fn requant(
    level: Level,
    acc: &[i32],
    mult: i32,
    shift: u8,
    out: &mut [u8],
) -> Result<(), ShapeError> {
    if !(1..=62).contains(&shift) {
        return Err(ShapeError::Shift(shift));
    }
    len("out", Some(acc.len()), out.len())?;
    kernels::requant(level, acc, mult, shift, out);
    Ok(())
}

/// Signed symmetric requantisation:
/// `out[i] = clamp((acc[i] * mult + 2^(shift - 1)) >> shift, -127, 127)`, in
/// `i64` with halves rounded up. `shift` is 1 to 62. Every level gives the
/// scalar bits.
pub fn requant_i8(
    level: Level,
    acc: &[i32],
    mult: i32,
    shift: u8,
    out: &mut [i8],
) -> Result<(), ShapeError> {
    if !(1..=62).contains(&shift) {
        return Err(ShapeError::Shift(shift));
    }
    len("out", Some(acc.len()), out.len())?;
    kernels::requant_i8(level, acc, mult, shift, out);
    Ok(())
}

/// Shape of one attention head slice `[head_off..head_off + d_head]` over
/// `m` active rows of stride `d`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct AttnShape {
    /// Active entity rows.
    pub m: usize,
    /// Full row stride across all heads.
    pub d: usize,
    /// Width of one attention head.
    pub d_head: usize,
    /// Column offset of this head inside each row.
    pub head_off: usize,
}

/// Computes `m x m` attention dot-product scores for one head slice
/// `[head_off..head_off + d_head]` of row-stride-`d` `q` (`u8` in `0..=127`)
/// and `k` (`i8`): `out[i * m + j] = sum_c q[i * d + head_off + c] * k[j * d + head_off + c]`.
/// Every level returns the scalar bits.
pub fn attn_qk_scores(
    level: Level,
    q: &[u8],
    k: &[i8],
    shape: AttnShape,
    out: &mut [i32],
) -> Result<(), ShapeError> {
    let AttnShape {
        m,
        d,
        d_head,
        head_off,
    } = shape;
    len("q", m.checked_mul(d), q.len())?;
    len("k", m.checked_mul(d), k.len())?;
    len("out", m.checked_mul(m), out.len())?;
    if head_off.checked_add(d_head).is_none_or(|e| e > d) {
        return Err(ShapeError::Len {
            what: "head_slice",
            want: head_off.saturating_add(d_head),
            got: d,
        });
    }
    bound(d_head, 0)?;
    acts(level, q)?;
    kernels::attn_qk_scores(level, q, k, shape, out);
    Ok(())
}

/// Q16 weighted average over one head slice `[head_off..head_off + d_head]` of
/// row-stride-`d` `v` (`u8` in `0..=127`):
/// `out[c] = clamp((sum_j weights[j] * v[j * d + head_off + c] + 32768) >> 16, 0, 127)`.
/// Every level returns the scalar bits.
pub fn attn_wv_u8(
    level: Level,
    weights: &[i32],
    v: &[u8],
    shape: AttnShape,
    out: &mut [u8],
) -> Result<(), ShapeError> {
    let AttnShape {
        m,
        d,
        d_head,
        head_off,
    } = shape;
    len("weights", Some(m), weights.len())?;
    len("v", m.checked_mul(d), v.len())?;
    len("out", Some(d_head), out.len())?;
    if head_off.checked_add(d_head).is_none_or(|e| e > d) {
        return Err(ShapeError::Len {
            what: "head_slice",
            want: head_off.saturating_add(d_head),
            got: d,
        });
    }
    kernels::attn_wv_u8(level, weights, v, shape, out);
    Ok(())
}

/// `out[i] = clamp(x[i] >> shift, 0, 127)` with an arithmetic shift (rounds
/// down); `shift` is 0 to 31.
pub fn narrow(level: Level, x: &[i32], shift: u8, out: &mut [u8]) -> Result<(), ShapeError> {
    if shift > 31 {
        return Err(ShapeError::Shift(shift));
    }
    len("out", Some(x.len()), out.len())?;
    kernels::narrow(level, x, shift, out);
    Ok(())
}

/// `out[i] += mult * w[i]`: one table row added to a layer's sums. The caller
/// bounds the sums inside `i32`.
pub fn add_row(level: Level, w: &[i8], mult: i32, out: &mut [i32]) -> Result<(), ShapeError> {
    len("out", Some(w.len()), out.len())?;
    kernels::add_row(level, w, mult, out);
    Ok(())
}

/// Sums rows of `width` values into groups: row `r` of `x` (one per entry of
/// `group`) adds into row `group[r]` of `out`, which is overwritten (a group
/// no row names sums to 0). `out` holds `out.len() / width` groups. Order
/// free: any permutation of the rows gives the same sums.
pub fn pool_sum(
    level: Level,
    x: &[u8],
    width: usize,
    group: &[u8],
    out: &mut [i32],
) -> Result<(), ShapeError> {
    pool_check(x, width, group, out.len())?;
    bound(group.len(), 0)?;
    kernels::pool_sum(level, x, width, group, out);
    Ok(())
}

/// [`pool_sum`] with the maximum in place of the sum (an empty group is 0).
pub fn pool_max(
    level: Level,
    x: &[u8],
    width: usize,
    group: &[u8],
    out: &mut [u8],
) -> Result<(), ShapeError> {
    pool_check(x, width, group, out.len())?;
    kernels::pool_max(level, x, width, group, out);
    Ok(())
}

/// Exact integer affine LayerNorm on `u8` activations in place, producing `u7`
/// (`0..=127`) outputs with Q8 `gamma` and `beta` (`256 = 1.0`) and Q16
/// variance epsilon `eps_q16`:
/// `mean_q8 = (sum_j x[j] * 256) / d`, `var_q16 = (sum_j (x[j]*256 - mean_q8)^2) / d`,
/// `std_q8 = isqrt(var_q16 + eps_q16).max(1)`, `norm_q8 = ((x[j]*256 - mean_q8) * 256) / std_q8`,
/// `x[j] = clamp((norm_q8 * gamma[j] + beta[j] * 256 + 32768) >> 16, 0, 127)`.
/// Every level gives the scalar bits; accepts 1 to 65,535 elements.
pub fn layernorm_u7(
    level: Level,
    x: &mut [u8],
    gamma: &[i32],
    beta: &[i32],
    eps_q16: u64,
) -> Result<(), ShapeError> {
    if x.is_empty() || x.len() > usize::from(u16::MAX) {
        return Err(ShapeError::Count(x.len()));
    }
    len("gamma", Some(x.len()), gamma.len())?;
    len("beta", Some(x.len()), beta.len())?;
    kernels::layernorm_u7(level, x, gamma, beta, eps_q16);
    Ok(())
}

/// The index of the largest value, the lowest index among equals; 1 to
/// 65,535 values.
pub fn argmax(level: Level, x: &[i32]) -> Result<u16, ShapeError> {
    let _ = level;
    if x.is_empty() || x.len() > usize::from(u16::MAX) {
        return Err(ShapeError::Count(x.len()));
    }
    Ok(scalar::argmax(x))
}

fn pool_check(x: &[u8], width: usize, group: &[u8], out: usize) -> Result<(), ShapeError> {
    len("x", group.len().checked_mul(width), x.len())?;
    let groups = out.checked_div(width).unwrap_or(0);
    len("out", groups.checked_mul(width), out)?;
    match group.iter().position(|g| usize::from(*g) >= groups) {
        Some(row) if width > 0 => Err(ShapeError::Group {
            row,
            group: group[row],
        }),
        _ => Ok(()),
    }
}
