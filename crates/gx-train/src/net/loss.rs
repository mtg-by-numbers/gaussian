//! The two heads' losses and their gradients in the logits.

use super::zero;
use crate::Error;
use crate::layer;
use gx_simd::Level;
use gx_simd::f32 as k;

/// Value head loss into pre-sized slices `p` and `dz` (using `zeros` scratch
/// when `t` is empty).
pub(super) fn value_head_slice(
    lv: Level,
    z: &[f32],
    t: &[f32],
    weight: f32,
    p: &mut [f32],
    dz: &mut [f32],
    zeros: &mut Vec<f32>,
) -> Result<f32, Error> {
    let n = z.len();
    if !t.is_empty() && t.len() != n {
        return Err(Error::Input("a target of another length than its head"));
    }
    let loss = if t.is_empty() {
        zeros.resize(n, 0.0);
        zeros[..n].fill(0.0);
        layer::softmax_xent(lv, z, &zeros[..n], p, dz)?
    } else {
        layer::softmax_value_loss(lv, z, t, p, dz)?
    };
    k::scale(lv, weight, dz);
    Ok(loss * weight)
}

/// Value head loss (`softmax_value_loss` when `t` is non-empty, else zero-target
/// `softmax_xent` to populate `p` with zero gradient), times `weight`.
pub(super) fn value_head(
    lv: Level,
    z: &[f32],
    t: &[f32],
    weight: f32,
    p: &mut Vec<f32>,
    dz: &mut Vec<f32>,
    zeros: &mut Vec<f32>,
) -> Result<f32, Error> {
    let n = z.len();
    value_head_slice(lv, z, t, weight, zero(p, n), zero(dz, n), zeros)
}

/// Masked policy head loss into pre-sized slices `p` and `dz`.
pub(super) fn head_slice(
    lv: Level,
    z: &[f32],
    (t, mask): (&[f32], &[bool]),
    weight: f32,
    p: &mut [f32],
    dz: &mut [f32],
    zeros: &mut Vec<f32>,
) -> Result<f32, Error> {
    let n = z.len();
    if !t.is_empty() && t.len() != n {
        return Err(Error::Input("a target of another length than its head"));
    }
    if !mask.is_empty() && mask.len() != n {
        return Err(Error::Input("a mask of another length than its head"));
    }
    let t = if t.is_empty() {
        zeros.resize(n, 0.0);
        zeros[..n].fill(0.0);
        &zeros[..n]
    } else {
        t
    };
    let loss = layer::softmax_xent_masked(lv, z, t, mask, p, dz)?;
    k::scale(lv, weight, dz);
    Ok(loss * weight)
}

/// Softmax cross-entropy of `z` against `t` (zeros when `t` is empty) over
/// `mask`'s active rows (empty = all rows), times `weight`: the shares into
/// `p`, the weighted gradient into `dz`.
pub(super) fn head(
    lv: Level,
    z: &[f32],
    (t, mask): (&[f32], &[bool]),
    weight: f32,
    p: &mut Vec<f32>,
    dz: &mut Vec<f32>,
    zeros: &mut Vec<f32>,
) -> Result<f32, Error> {
    let n = z.len();
    head_slice(lv, z, (t, mask), weight, zero(p, n), zero(dz, n), zeros)
}
