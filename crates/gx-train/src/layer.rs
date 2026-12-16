//! The layers of `mlp/1`'s float shadow, forward and backward, each over
//! `gx_simd::f32`'s kernels.
//!
//! Design: the nets plan's trainer section; module map row `gx-train` in
//! [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Activations are in units of the integer net's 127: a `u7` feature `v` is
//! `v / 127`, and a clamped layer cuts to `0..=1` as `requant` cuts to
//! `0..=127`. A backward function **adds** into its parameter gradients, so a
//! shard's samples accumulate in order; an input gradient is added too
//! (`dense_back`, `pool_back`, `spread`) or written (`clamp_back`,
//! `narrow_back`), as each says.

use gx_simd::f32 as k;
use gx_simd::{Dims, Level, ShapeError};

/// A dense layer's shape: `m` rows of `k` inputs to `n` outputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    /// Rows.
    pub m: usize,
    /// Inputs a row.
    pub k: usize,
    /// Outputs a row.
    pub n: usize,
}

/// `y[r][j] = dot(x[r], w[j]) + b[j]`: `x` is `m` rows of `k`, `w` `n` rows
/// of `k`, `y` `m` rows of `n`, overwritten.
pub fn dense(
    lv: Level,
    w: &[f32],
    b: &[f32],
    x: &[f32],
    s: Shape,
    y: &mut [f32],
) -> Result<(), ShapeError> {
    let d = Dims {
        m: s.m,
        k: s.k,
        n: s.n,
    };
    k::gemm(lv, x, w, Some(b), d, y)
}

/// The dense layer's backward pass for output gradient `dy` (`m` rows of
/// `n`): `dw += dy^T x`, `db += ` the sum of `dy`'s rows, and `dx += dy w`
/// when `dx` is given. `g` is `(dw, db)`.
pub fn dense_back(
    lv: Level,
    w: &[f32],
    x: &[f32],
    dy: &[f32],
    s: Shape,
    g: (&mut [f32], &mut [f32]),
    dx: Option<&mut [f32]>,
) -> Result<(), ShapeError> {
    let (dw, db) = g;
    k::gemm_tn(
        lv,
        dy,
        x,
        Dims {
            m: s.n,
            k: s.m,
            n: s.k,
        },
        dw,
    )?;
    k::sum_rows(lv, dy, s.n, db)?;
    if let Some(dx) = dx {
        k::gemm_nn(
            lv,
            dy,
            w,
            Dims {
                m: s.m,
                k: s.n,
                n: s.k,
            },
            dx,
        )?;
    }
    Ok(())
}

/// Overwrites only parameter gradients `dw = dy^T x` and `db = sum_rows(dy)`
/// (used by super-batched shard backward where `dx = dy w` ran across all
/// shards at once).
pub fn dense_grad_set(
    lv: Level,
    x: &[f32],
    dy: &[f32],
    s: Shape,
    g: (&mut [f32], &mut [f32]),
) -> Result<(), ShapeError> {
    let (dw, db) = g;
    let d = Dims {
        m: s.n,
        k: s.m,
        n: s.k,
    };
    k::gemm_tn_set(lv, dy, x, d, dw)?;
    db.fill(0.0);
    k::sum_rows(lv, dy, s.n, db)
}

/// Computes only the input gradient `dx = dy w` (when `set`) or `dx += dy w`.
pub fn dense_dx(
    lv: Level,
    w: &[f32],
    dy: &[f32],
    s: Shape,
    dx: &mut [f32],
    set: bool,
) -> Result<(), ShapeError> {
    let d = Dims {
        m: s.m,
        k: s.n,
        n: s.k,
    };
    if set {
        k::gemm_nn_set(lv, dy, w, d, dx)
    } else {
        k::gemm_nn(lv, dy, w, d, dx)
    }
}

/// Overwrite variant of [`dense_back`]: writes `dw = dy^T x` and `db = sum_rows(dy)`
/// without prior zeroing, and either overwrites (`dx_set`) or adds into `dx`.
pub fn dense_back_set(
    lv: Level,
    w: &[f32],
    x: &[f32],
    dy: &[f32],
    s: Shape,
    g: (&mut [f32], &mut [f32]),
    dx: Option<(&mut [f32], bool)>,
) -> Result<(), ShapeError> {
    dense_grad_set(lv, x, dy, s, g)?;
    if let Some((dx, set)) = dx {
        dense_dx(lv, w, dy, s, dx, set)?;
    }
    Ok(())
}

/// A clamped ReLU: `y = x` cut to `0..=hi`, `mask` where the gradient passes
/// (`0 < x < hi`).
pub fn clamp(
    lv: Level,
    x: &[f32],
    hi: f32,
    y: &mut [f32],
    mask: &mut [bool],
) -> Result<(), ShapeError> {
    k::clamp(lv, x, 0.0, hi, y, mask)
}

/// [`clamp`]'s backward pass: `dx = dy` where `mask`, else 0 (written).
pub fn clamp_back(lv: Level, dy: &[f32], mask: &[bool], dx: &mut [f32]) -> Result<(), ShapeError> {
    k::gate(lv, dy, mask, dx)
}

/// `2^-shift`, exact.
fn down(shift: u8) -> f32 {
    f32::from_bits((127 - u32::from(shift.min(126))) << 23)
}

/// The float `narrow`: `y = x * 2^-shift` cut to `0..=1`, as
/// `gx_simd::narrow` shifts a sum and cuts it to `0..=127`. Computed as `x`
/// cut to `0..=2^shift`, then scaled (a power of two: exact).
pub fn narrow(
    lv: Level,
    x: &[f32],
    shift: u8,
    y: &mut [f32],
    mask: &mut [bool],
) -> Result<(), ShapeError> {
    k::clamp(lv, x, 0.0, 1.0 / down(shift), y, mask)?;
    k::scale(lv, down(shift), y);
    Ok(())
}

/// [`narrow`]'s backward pass: `dx = dy * 2^-shift` where `mask`, else 0
/// (written).
pub fn narrow_back(
    lv: Level,
    dy: &[f32],
    shift: u8,
    mask: &[bool],
    dx: &mut [f32],
) -> Result<(), ShapeError> {
    k::gate(lv, dy, mask, dx)?;
    k::scale(lv, down(shift), dx);
    Ok(())
}

/// Group pooling: `pools[g] += x[i]` for each row `i` of `width` with
/// `groups[i] == g`, rows in order. `pools` holds the groups' rows; a group
/// past it is refused.
pub fn pool(
    lv: Level,
    x: &[f32],
    width: usize,
    groups: &[u8],
    pools: &mut [f32],
) -> Result<(), ShapeError> {
    for (row, (i, &g)) in x.chunks_exact(width.max(1)).zip(groups.iter().enumerate()) {
        let at = usize::from(g) * width;
        let dst = pools
            .get_mut(at..at + width)
            .ok_or(ShapeError::Group { row: i, group: g })?;
        k::axpy(lv, 1.0, row, dst)?;
    }
    Ok(())
}

/// [`pool`]'s backward pass: `dx[i] += dpools[groups[i]]`.
pub fn pool_back(
    lv: Level,
    dpools: &[f32],
    width: usize,
    groups: &[u8],
    dx: &mut [f32],
) -> Result<(), ShapeError> {
    for (row, (i, &g)) in dx
        .chunks_exact_mut(width.max(1))
        .zip(groups.iter().enumerate())
    {
        let at = usize::from(g) * width;
        let src = dpools
            .get(at..at + width)
            .ok_or(ShapeError::Group { row: i, group: g })?;
        k::axpy(lv, 1.0, src, row)?;
    }
    Ok(())
}

/// The context sum: `out` = the sum of `x`'s rows of `width` (written; the
/// rows in order).
pub fn context(lv: Level, x: &[f32], width: usize, out: &mut [f32]) -> Result<(), ShapeError> {
    out.fill(0.0);
    k::sum_rows(lv, x, width, out)
}

/// [`context`]'s backward pass: `dx[r] += dout` for every row `r`.
pub fn spread(lv: Level, dout: &[f32], dx: &mut [f32]) -> Result<(), ShapeError> {
    for row in dx.chunks_exact_mut(dout.len().max(1)) {
        k::axpy(lv, 1.0, dout, row)?;
    }
    Ok(())
}

/// Softmax cross-entropy: `p = softmax(z)` and the loss `-sum t[i] ln p[i]`
/// (returned), with its gradient `dz[i] = p[i] T - t[i]`, `T` the sum of `t`
/// (`t` need not sum to 1; all zero gives loss 0 and no gradient). The
/// largest `z` is taken off first, and `ln p[i]` is `(z[i] - max) - ln S`,
/// `S` the sum of the exponentials, so no probability's logarithm is taken.
pub fn softmax_xent(
    lv: Level,
    z: &[f32],
    t: &[f32],
    p: &mut [f32],
    dz: &mut [f32],
) -> Result<f32, ShapeError> {
    let n = z.len();
    for (what, len) in [("t", t.len()), ("p", p.len()), ("dz", dz.len())] {
        if len != n {
            return Err(ShapeError::Len {
                what,
                want: n,
                got: len,
            });
        }
    }
    let Some(max) = z.iter().copied().reduce(f32::max) else {
        return Ok(0.0);
    };
    dz.iter_mut().zip(z).for_each(|(d, &v)| *d = v - max);
    k::exp_all(lv, dz, p)?;
    let s = k::sum(lv, p);
    let total = k::sum(lv, t);
    let loss = total * k::ln(s) - k::dot(lv, t, dz)?;
    for ((d, p), &t) in dz.iter_mut().zip(p.iter_mut()).zip(t) {
        *p /= s;
        *d = *p * total - t;
    }
    Ok(loss)
}

/// Softmax value loss of `z` against `t` (non-negative, sum `T <= 1`):
/// cross-entropy `-sum t[i] ln p[i]` plus, when `T < 1 - 1e-4` (an explicit
/// no-winner capped outcome, pure or mixed with root), the squared-error
/// (Brier) penalty `(1 - T) * sum p[i]^2` against the all-zero outcome, with
/// exact gradient `dz[i] = (p[i] * T - t[i]) + 2 * (1 - T) * p[i] * (p[i] - sum p[k]^2)`.
/// Unit-sum targets (`T >= 1 - 1e-4`) match [`softmax_xent`] bit for bit.
pub fn softmax_value_loss(
    lv: Level,
    z: &[f32],
    t: &[f32],
    p: &mut [f32],
    dz: &mut [f32],
) -> Result<f32, ShapeError> {
    let mut loss = softmax_xent(lv, z, t, p, dz)?;
    let total = k::sum(lv, t);
    if !z.is_empty() && total < 1.0 - 1e-4 {
        let w0 = (1.0 - total).max(0.0);
        let brier = k::dot(lv, p, p)?;
        for (d, &pi) in dz.iter_mut().zip(p.iter()) {
            *d += 2.0 * w0 * pi * (pi - brier);
        }
        loss += w0 * brier;
    }
    Ok(loss)
}

/// Masked softmax cross-entropy: [`softmax_xent`] over rows where `mask[i]` is
/// `true`. Masked rows get `p[i] = 0`, `dz[i] = 0`, and are excluded from the
/// normaliser and loss. Empty or all-`true` `mask` calls [`softmax_xent`] bit
/// for bit; all-`false` returns `0.0` with zeroed `p` and `dz`.
pub fn softmax_xent_masked(
    lv: Level,
    z: &[f32],
    t: &[f32],
    mask: &[bool],
    p: &mut [f32],
    dz: &mut [f32],
) -> Result<f32, ShapeError> {
    if mask.is_empty() {
        return softmax_xent(lv, z, t, p, dz);
    }
    let n = z.len();
    for (what, len) in [
        ("t", t.len()),
        ("mask", mask.len()),
        ("p", p.len()),
        ("dz", dz.len()),
    ] {
        if len != n {
            return Err(ShapeError::Len {
                what,
                want: n,
                got: len,
            });
        }
    }
    if mask.iter().all(|&m| m) {
        return softmax_xent(lv, z, t, p, dz);
    }
    let Some(max) = z
        .iter()
        .zip(mask)
        .filter_map(|(&v, &m)| m.then_some(v))
        .reduce(f32::max)
    else {
        p.fill(0.0);
        dz.fill(0.0);
        return Ok(0.0);
    };
    k::gate(lv, t, mask, p)?;
    let total = k::sum(lv, p);
    for ((d, &v), &m) in dz.iter_mut().zip(z).zip(mask) {
        *d = if m { v - max } else { 0.0 };
    }
    let dot = k::dot(lv, p, dz)?;
    k::exp_all(lv, dz, p)?;
    k::gate(lv, p, mask, dz)?;
    p.copy_from_slice(dz);
    let s = k::sum(lv, p);
    let loss = total * k::ln(s) - dot;
    for (((d, pr), &ti), &m) in dz.iter_mut().zip(p.iter_mut()).zip(t).zip(mask) {
        (*pr, *d) = if m {
            (*pr / s, (*pr / s) * total - ti)
        } else {
            (0.0, 0.0)
        };
    }
    Ok(loss)
}
