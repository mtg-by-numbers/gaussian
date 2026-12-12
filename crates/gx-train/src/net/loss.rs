//! The two heads' losses and their gradients in the logits.

use super::zero;
use crate::Error;
use crate::layer;
use gx_simd::Level;
use gx_simd::f32 as k;

/// Value head loss (`softmax_value_loss` when `t` is non-empty, else zero-target
/// `softmax_xent` to populate `p` with zero gradient), times `weight`.
pub(super) fn value_head(
    lv: Level,
    z: &[f32],
    t: &[f32],
    weight: f32,
    p: &mut Vec<f32>,
    dz: &mut Vec<f32>,
) -> Result<f32, Error> {
    let n = z.len();
    if !t.is_empty() && t.len() != n {
        return Err(Error::Input("a target of another length than its head"));
    }
    let loss = if t.is_empty() {
        let zeros = vec![0.0; n];
        layer::softmax_xent(lv, z, &zeros, zero(p, n), zero(dz, n))?
    } else {
        layer::softmax_value_loss(lv, z, t, zero(p, n), zero(dz, n))?
    };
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
) -> Result<f32, Error> {
    let n = z.len();
    if !t.is_empty() && t.len() != n {
        return Err(Error::Input("a target of another length than its head"));
    }
    if !mask.is_empty() && mask.len() != n {
        return Err(Error::Input("a mask of another length than its head"));
    }
    let zeros = vec![0.0; if t.is_empty() { n } else { 0 }];
    let t = if t.is_empty() { &zeros[..] } else { t };
    let loss = layer::softmax_xent_masked(lv, z, t, mask, zero(p, n), zero(dz, n))?;
    k::scale(lv, weight, dz);
    Ok(loss * weight)
}
