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
#[inline]
fn weight_u32(q: i64, shift: u8) -> u32 {
    let t = (q << 8) >> shift;
    if t >= (17 << 8) {
        return 0;
    }
    EXP2[(t & 255) as usize] >> (t >> 8)
}

#[inline]
fn weight(q: i64, shift: u8) -> i64 {
    i64::from(weight_u32(q, shift))
}

/// Breaks ties inside the single split bucket when `1 < rem < bucket_count`.
#[inline(never)]
fn finish_split_bucket<const N: usize>(
    rems: &[u32],
    out: &mut [i32],
    sh: u32,
    b_split: u32,
    total_m1: u64,
    rem: usize,
) {
    let mut keys = [0u64; N];
    let mut k = 0usize;
    for (i, &r) in rems.iter().enumerate() {
        if r > 0 {
            let b = r >> sh;
            if b > b_split {
                out[i] += 1;
            } else if b == b_split {
                keys[k] = ((total_m1 - u64::from(r)) << 16) | (i as u64);
                k += 1;
            }
        }
    }
    let (top, nth, _) = keys[..k].select_nth_unstable(rem - 1);
    for &key in top.iter() {
        out[(key & 0xFFFF) as usize] += 1;
    }
    out[(*nth & 0xFFFF) as usize] += 1;
}

/// Distributes the remaining `need` units across the largest remainders using
/// the 64-bucket histogram `hist`.
#[inline(always)]
fn distribute_remainders<const N: usize>(
    rems: &[u32],
    hist: &[u16; 64],
    out: &mut [i32],
    sh: u32,
    total_m1: u64,
    need: usize,
) {
    // `sum_{r > 0} r == need * total` with each `r < total` implies `n_pos > need`,
    // so zero-remainder entries can never win and the split bucket always exists.
    let mut above = 0usize;
    let mut b_split = 0u32;
    let mut b_count = 0usize;
    for b in (0..64).rev() {
        let c = usize::from(hist[b]);
        if above + c >= need {
            b_split = b as u32;
            b_count = c;
            break;
        }
        above += c;
    }
    let rem = need - above;
    if rem == b_count {
        for (i, &r) in rems.iter().enumerate() {
            if r > 0 && (r >> sh) >= b_split {
                out[i] += 1;
            }
        }
        return;
    }
    if rem == 1 {
        let mut best_key = u64::MAX;
        for (i, &r) in rems.iter().enumerate() {
            if r > 0 {
                let b = r >> sh;
                if b > b_split {
                    out[i] += 1;
                } else if b == b_split {
                    let key = ((total_m1 - u64::from(r)) << 16) | (i as u64);
                    if key < best_key {
                        best_key = key;
                    }
                }
            }
        }
        out[(best_key & 0xFFFF) as usize] += 1;
        return;
    }
    finish_split_bucket::<N>(rems, out, sh, b_split, total_m1, rem);
}

/// Fast stack-allocated path for `x.len() <= N`: computes weights directly into
/// `out`, uses a single Q63 reciprocal multiplication per call instead of
/// `2 * n` divisions, and partitions positive remainders with a 64-bucket
/// radix histogram so only the single split bucket (if any) needs selection.
#[inline]
fn softmax_stack<const N: usize>(x: &[i32], max: i32, shift: u8, out: &mut [i32]) {
    let n = x.len();
    let mut total = 0u64;
    for (dst, &v) in out[..n].iter_mut().zip(x) {
        let w = weight_u32(i64::from(max) - i64::from(v), shift);
        *dst = w as i32;
        total += u64::from(w);
    }
    let pot = POT as u64;
    // `total` is in `65_536 ..= 512 * 65_536`, `num <= 2^32`, so a Q63
    // reciprocal gives `q` within 1 of exact `num / total`.
    let inv = (1u64 << 63) / total;
    let total_m1 = total - 1;
    // `total >= 65_536`, so `bits = 64 - leading_zeros` is in `17..=26` and
    // `sh = bits - 6` maps every `r < total` into `0..64`.
    let sh = (64 - total.leading_zeros()) - 6;
    let mut hist = [0u16; 64];
    let mut rems = [0u32; N];
    let mut given = 0u64;
    for i in 0..n {
        let w = out[i] as u64;
        if w == 0 {
            continue;
        }
        let num = w * pot;
        let mut q = ((u128::from(num) * u128::from(inv)) >> 63) as u64;
        let mut r = num - q * total;
        if r >= total {
            q += 1;
            r -= total;
        }
        out[i] = q as i32;
        given += q;
        if r > 0 {
            rems[i] = r as u32;
            hist[(r >> sh) as usize] += 1;
        }
    }
    let need = (pot - given) as usize;
    if need > 0 {
        distribute_remainders::<N>(&rems[..n], &hist, out, sh, total_m1, need);
    }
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
    match x.len() {
        0..=64 => {
            softmax_stack::<64>(x, max, shift, out);
            return Ok(());
        }
        65..=128 => {
            softmax_stack::<128>(x, max, shift, out);
            return Ok(());
        }
        129..=256 => {
            softmax_stack::<256>(x, max, shift, out);
            return Ok(());
        }
        257..=512 => {
            softmax_stack::<512>(x, max, shift, out);
            return Ok(());
        }
        _ => {}
    }
    let w = |v: i32| weight(i64::from(max) - i64::from(v), shift);
    let total: i64 = x.iter().map(|&v| w(v)).sum();
    let pot = i64::from(POT);
    let mut given = 0;
    for (o, &v) in out.iter_mut().zip(x) {
        *o = (w(v) * pot / total) as i32;
        given += i64::from(*o);
    }
    let need = (pot - given) as usize;
    if need == 0 {
        return Ok(());
    }
    // No allocation: binary search for the largest threshold `lo` in `0..total`
    // with at least `need` remainders `>= lo`.
    let (mut lo, mut hi) = (0i64, total);
    while lo + 1 < hi {
        let mid = lo + (hi - lo) / 2;
        let ge = x.iter().filter(|&&v| w(v) * pot % total >= mid).count();
        if ge >= need {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let mut gt = 0usize;
    for (o, &v) in out.iter_mut().zip(x) {
        if w(v) * pot % total > lo {
            *o += 1;
            gt += 1;
        }
    }
    let mut ties = need - gt;
    for (o, &v) in out.iter_mut().zip(x) {
        if ties == 0 {
            break;
        }
        if w(v) * pot % total == lo {
            *o += 1;
            ties -= 1;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference_softmax_q16(x: &[i32], shift: u8, out: &mut [i32]) {
        let Some(&max) = x.iter().max() else {
            return;
        };
        let w = |v: i32| weight(i64::from(max) - i64::from(v), shift);
        let total: i64 = x.iter().map(|&v| w(v)).sum();
        let pot = i64::from(POT);
        let mut given = 0;
        for (o, &v) in out.iter_mut().zip(x) {
            *o = (w(v) * pot / total) as i32;
            given += i64::from(*o);
        }
        let mut last: Option<(i64, usize)> = None;
        for _ in given..pot {
            let after =
                |r: i64, i: usize| last.is_none_or(|(lr, li)| r < lr || (r == lr && i > li));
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
    }

    #[test]
    fn softmax_q16_matches_reference_exactly() {
        let cases: &[(&[i32], u8)] = &[
            (&[], 16),
            (&[0], 16),
            (&[0, 0, 0], 16),
            (&[0, 0, 0, 0, 0, 0, 0], 16),
            (&[100, 100, 50, 50, 0, -100, -1000000], 8),
            (&[i32::MAX, i32::MIN, 0, i32::MAX - 1], 24),
            (&[1, 2, 3, 2, 1, 3, 2, 1, 0, -1, -2], 0),
        ];
        for &(x, shift) in cases {
            let mut got = vec![0i32; x.len()];
            let mut want = vec![0i32; x.len()];
            softmax_q16(x, shift, &mut got).unwrap();
            reference_softmax_q16(x, shift, &mut want);
            assert_eq!(got, want, "mismatch for shift={shift} len={}", x.len());
        }
        // Exercise both the stack selection path (<= 512) and the binary-search
        // fallback (> 512), including tie-breaking by lowest index.
        for &n in &[17usize, 64, 512, 513, 1024] {
            let mut s = 0x9e37_79b9_7f4a_7c15u64 ^ (n as u64);
            let mut x = Vec::with_capacity(n);
            for i in 0..n {
                s = s.wrapping_mul(6364136223846793005).wrapping_add(1);
                // Mix repeated values (ties) and varied values.
                let v = if i % 3 == 0 {
                    ((s >> 48) as i32) & 0x7f
                } else {
                    ((s >> 32) as i32) >> 12
                };
                x.push(v);
            }
            let mut got = vec![0i32; n];
            let mut want = vec![0i32; n];
            softmax_q16(&x, 16, &mut got).unwrap();
            reference_softmax_q16(&x, 16, &mut want);
            assert_eq!(got, want, "mismatch at n={n}");
            assert_eq!(
                got.iter().map(|&v| i64::from(v)).sum::<i64>(),
                i64::from(POT)
            );
        }
    }
}
