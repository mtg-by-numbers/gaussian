//! The element-wise kernels: `requant`, `narrow`, `pool_sum`, `pool_max` and
//! `argmax`. They run the scalar code on every level: a few instructions an
//! element, beside a gemm's `k` multiply-adds an output.

use crate::gemm::{bound, len};
use crate::{Level, ShapeError, scalar};

/// `out[i] = clamp((acc[i] * mult + 2^(shift - 1)) >> shift, 0, 127)`, in
/// `i64` with an arithmetic shift: the product scaled by `2^-shift`, rounded
/// to the nearest integer with halves up. `shift` is 1 to 62. The same code
/// on every level.
pub fn requant(
    level: Level,
    acc: &[i32],
    mult: i32,
    shift: u8,
    out: &mut [u8],
) -> Result<(), ShapeError> {
    let _ = level;
    if !(1..=62).contains(&shift) {
        return Err(ShapeError::Shift(shift));
    }
    len("out", Some(acc.len()), out.len())?;
    scalar::requant(acc, mult, shift, out);
    Ok(())
}

/// `out[i] = clamp(x[i] >> shift, 0, 127)` with an arithmetic shift (rounds
/// down); `shift` is 0 to 31. The same code on every level.
pub fn narrow(level: Level, x: &[i32], shift: u8, out: &mut [u8]) -> Result<(), ShapeError> {
    let _ = level;
    if shift > 31 {
        return Err(ShapeError::Shift(shift));
    }
    len("out", Some(x.len()), out.len())?;
    scalar::narrow(x, shift, out);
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
    let _ = level;
    pool_check(x, width, group, out.len())?;
    bound(group.len(), 0)?;
    scalar::pool_sum(x, width, group, out);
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
    let _ = level;
    pool_check(x, width, group, out.len())?;
    scalar::pool_max(x, width, group, out);
    Ok(())
}

/// The index of the largest value, the lowest index among equals; 1 to
/// 65,535 values. The same code on every level.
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
