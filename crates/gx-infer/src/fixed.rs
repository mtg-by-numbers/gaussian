//! `gx-infer::fixed`: the integer softmax a net's value head and a policy
//! prior share, [`softmax_q16`], and its `exp2` table, [`EXP2`].
//!
//! Design: [blog 24](../../../docs/blog/24-one-interface-for-nets.md)
//! ("The rules a model keeps inside a search"); module map row in
//! [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Integers only, so every machine gives the same bits. A logit `x` counts
//! `2^shift` steps per doubling: cell `i` weighs `2^((x[i] - max) / 2^shift)`,
//! read from [`EXP2`] at 1/256 of a doubling, and the weights share [`POT`]
//! out by largest remainder, ties to the lowest index.

use crate::model::POT;
use gx_simd::ShapeError;

/// `2^(-2^-(b+1))` in Q62 for `b` in `0..8`: the square root of one half,
/// then each the square root of the one before, by integer square root.
const ROOTS: [u128; 8] = {
    let mut r = [0u128; 8];
    r[0] = (1u128 << 123).isqrt();
    let mut b = 1;
    while b < 8 {
        r[b] = (r[b - 1] << 62).isqrt();
        b += 1;
    }
    r
};

/// `EXP2[j] = round(65,536 * 2^(-j / 256))`: entry 0 is 65,536, entry 128
/// 46,341. Built at compile time from [`ROOTS`]: bit `7 - b` of `j`
/// multiplies by root `b`, in Q62 with halves up.
pub const EXP2: [u32; 256] = {
    let mut t = [0u32; 256];
    let mut j = 0;
    while j < 256 {
        let mut p = 1u128 << 62;
        let mut b = 0;
        while b < 8 {
            if j & (1 << (7 - b)) != 0 {
                p = (p * ROOTS[b] + (1 << 61)) >> 62;
            }
            b += 1;
        }
        t[j] = ((p * 65_536 + (1 << 61)) >> 62) as u32;
        j += 1;
    }
    t
};

/// The weight of a logit `q` steps under the largest: `EXP2` at the
/// fraction, shifted down by whole doublings (0 past 16).
fn weight(q: i64, shift: u8) -> i64 {
    let t = (q << 8) >> shift;
    let whole = t >> 8;
    if whole > 16 {
        return 0;
    }
    i64::from(EXP2[(t & 255) as usize] >> whole)
}

/// Shares of [`POT`] in proportion to `2^((x[i] - max) / 2^shift)`: each the
/// floor of its exact share, then one more to each of the cells with the
/// largest remainders (ties to the lowest index) until they sum to [`POT`].
/// `shift` is 0 to 24; `out` is as long as `x`. Nothing for no cells.
pub fn softmax_q16(x: &[i32], shift: u8, out: &mut [i32]) -> Result<(), ShapeError> {
    if shift > 24 {
        return Err(ShapeError::Shift(shift));
    }
    if out.len() != x.len() {
        return Err(ShapeError::Len {
            what: "out",
            want: x.len(),
            got: out.len(),
        });
    }
    let Some(&max) = x.iter().max() else {
        return Ok(());
    };
    let w = |v: i32| weight(i64::from(max) - i64::from(v), shift);
    let total: i64 = x.iter().map(|&v| w(v)).sum();
    let pot = i64::from(POT);
    let mut given = 0;
    for (o, &v) in out.iter_mut().zip(x) {
        *o = (w(v) * pot / total) as i32;
        given += i64::from(*o);
    }
    // The next cell by (remainder descending, index ascending) after the
    // one last given: no marks, so no memory.
    let mut last: Option<(i64, usize)> = None;
    for _ in given..pot {
        let after = |r: i64, i: usize| last.is_none_or(|(lr, li)| r < lr || (r == lr && i > li));
        let mut best: Option<(i64, usize)> = None;
        for (i, &v) in x.iter().enumerate() {
            let r = w(v) * pot % total;
            if after(r, i) && best.is_none_or(|(br, _)| r > br) {
                best = Some((r, i));
            }
        }
        let Some((r, i)) = best else { break };
        out[i] += 1;
        last = Some((r, i));
    }
    Ok(())
}
