//! `gx-infer::fixed`: the integer softmax a net's value head and a policy
//! prior share, [`softmax_q16`], and its `exp2` table, [`EXP2`].
//!
//! Design: [the net contract](../../../docs/search-bot.md#nets-the-model-contract)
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
///
/// Branchless: `EXP2[j] <= 65_536 = 1 << 16`, so clamping the shift count to
/// `31` zeroes every entry once `t >> 8 >= 17`.
#[inline]
fn weight_u32(q: i64, shift: u8) -> u32 {
    let t = ((q as u64) << 8) >> shift;
    let whole = (t >> 8).min(31) as u32;
    EXP2[(t & 255) as usize] >> whole
}

#[inline]
fn weight(q: i64, shift: u8) -> i64 {
    i64::from(weight_u32(q, shift))
}

const HIST_BITS: u32 = 7;
const HIST_LEN: usize = 1 << HIST_BITS;

/// Selects the top `rem` indices inside `b_split` when remainders in that
/// bucket are not all equal, using a stack buffer sized to `K >= b_count`.
fn select_split<const K: usize>(
    tail: &[i32],
    first_i: usize,
    out: &mut [i32],
    lo: i32,
    hi: i32,
    rem: usize,
    b_count: usize,
) {
    let mut keys = [0u64; K];
    let mut k = 0usize;
    for (off, &r) in tail.iter().enumerate() {
        if r >= lo && r < hi {
            let i = first_i + off;
            keys[k] = (u64::from((i32::MAX - r) as u32) << 16) | (i as u64);
            k += 1;
            if k == b_count {
                break;
            }
        }
    }
    let (top, nth, _) = keys[..k].select_nth_unstable(rem - 1);
    for &key in top.iter() {
        out[(key & 0xFFFF) as usize] += 1;
    }
    out[(*nth & 0xFFFF) as usize] += 1;
}

/// Breaks ties inside the single split bucket when `1 < rem < b_count - 1`.
#[inline(never)]
fn finish_split_bucket(
    rems: &[i32],
    out: &mut [i32],
    lo: i32,
    hi: i32,
    rem: usize,
    b_count: usize,
) {
    let mut first_r = 0i32;
    let mut first_i = 0usize;
    let mut all_same = true;
    for (i, &r) in rems.iter().enumerate() {
        out[i] += i32::from(r >= hi);
        if r >= lo && r < hi {
            if first_r == 0 {
                first_r = r;
                first_i = i;
            } else if r != first_r {
                all_same = false;
            }
        }
    }
    if all_same {
        // Identical remainders break ties to the lowest index, which is the
        // natural scan order.
        let mut left = rem;
        for (i, &r) in rems.iter().enumerate().skip(first_i) {
            if r == first_r {
                out[i] += 1;
                left -= 1;
                if left == 0 {
                    break;
                }
            }
        }
        return;
    }
    match b_count {
        0..=16 => select_split::<16>(&rems[first_i..], first_i, out, lo, hi, rem, b_count),
        17..=64 => select_split::<64>(&rems[first_i..], first_i, out, lo, hi, rem, b_count),
        _ => select_split::<512>(&rems[first_i..], first_i, out, lo, hi, rem, b_count),
    }
}

/// Distributes the remaining `need` units across the largest remainders using
/// the 128-bucket histogram `hist`.
#[inline]
fn distribute_remainders(
    rems: &[i32],
    hist: &[u16; HIST_LEN],
    out: &mut [i32],
    sh: u32,
    need: usize,
) {
    // `sum_{r > 0} r == need * total` with each `r < total` implies `n_pos > need`,
    // so zero-remainder entries can never win and the split bucket always exists.
    let mut above = 0usize;
    let mut b_split = 0u32;
    let mut b_count = 0usize;
    for b in (0..HIST_LEN).rev() {
        let c = usize::from(hist[b]);
        if above + c >= need {
            b_split = b as u32;
            b_count = c;
            break;
        }
        above += c;
    }
    let rem = need - above;
    let lo = ((b_split << sh) as i32).max(1);
    if rem == b_count {
        for (o, &r) in out.iter_mut().zip(rems) {
            *o += i32::from(r >= lo);
        }
        return;
    }
    let hi = ((b_split + 1) << sh) as i32;
    if rem == 1 {
        let mut best_r = 0i32;
        let mut best_i = 0usize;
        for (i, &r) in rems.iter().enumerate() {
            out[i] += i32::from(r >= hi);
            if r >= lo && r < hi && r > best_r {
                best_r = r;
                best_i = i;
            }
        }
        out[best_i] += 1;
        return;
    }
    if rem == b_count - 1 {
        // Only the single smallest remainder (highest index on ties) in
        // `b_split` misses out; give +1 to every `r >= lo` then subtract it.
        let mut worst_r = i32::MAX;
        let mut worst_i = 0usize;
        for (i, &r) in rems.iter().enumerate() {
            out[i] += i32::from(r >= lo);
            if r >= lo && r < hi && r <= worst_r {
                worst_r = r;
                worst_i = i;
            }
        }
        out[worst_i] -= 1;
        return;
    }
    finish_split_bucket(rems, out, lo, hi, rem, b_count);
}

/// Fast path for `1 <= x.len() <= 512` using caller-supplied `rems` scratch
/// (length `>= x.len()`): computes weights directly into `out`, uses a single
/// 64-bit Q47 reciprocal multiplication per call (no `u128`, branchless loop),
/// and partitions positive remainders with a 128-bucket radix histogram.
fn softmax_core(x: &[i32], max: i32, shift: u8, out: &mut [i32], rems: &mut [i32]) {
    let n = x.len();
    let mut total = 0u64;
    for (dst, &v) in out[..n].iter_mut().zip(x) {
        let w = weight_u32(i64::from(max) - i64::from(v), shift);
        *dst = w as i32;
        total += u64::from(w);
    }
    let pot = POT as u64;
    // `total` is in `65_536 ..= 512 * 65_536`, `w <= 65_536`, so
    // `inv = floor(2^47 / total) <= 2^31`, `w * inv <= 2^47` fits in `u64`,
    // and `(w * inv) >> 31` is within 1 of exact `(w << 16) / total`.
    let inv = (1u64 << 47) / total;
    // `total >= 65_536`, so `bits = 64 - leading_zeros` is in `17..=26` and
    // `sh = bits - HIST_BITS` maps every `r < total` into `0..HIST_LEN`.
    let sh = (64 - total.leading_zeros()) - HIST_BITS;
    let mut hist = [0u16; HIST_LEN];
    let mut given = 0u64;
    let rems = &mut rems[..n];
    for i in 0..n {
        let w = out[i] as u64;
        let num = w << 16;
        let mut q = (w * inv) >> 31;
        let mut r = num - q * total;
        let over = u64::from(r >= total);
        q += over;
        r -= over * total;
        out[i] = q as i32;
        given += q;
        rems[i] = r as i32;
        hist[(r >> sh) as usize] += u16::from(r != 0);
    }
    let need = (pot - given) as usize;
    if need > 0 {
        distribute_remainders(rems, &hist, &mut out[..n], sh, need);
    }
}

/// Like [`softmax_q16`], reusing caller-provided `rems` scratch (`len >= x.len()`)
/// when `x.len() <= 512` to avoid stack zero-initialization on hot call sites.
pub(crate) fn softmax_q16_with_scratch(
    x: &[i32],
    shift: u8,
    out: &mut [i32],
    rems: &mut [i32],
) -> Result<(), ShapeError> {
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
    if x.len() <= 512 && rems.len() >= x.len() {
        softmax_core(x, max, shift, out, rems);
        return Ok(());
    }
    softmax_q16_large(x, max, shift, out);
    Ok(())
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
            let mut rems = [0i32; 64];
            softmax_core(x, max, shift, out, &mut rems);
            return Ok(());
        }
        65..=128 => {
            let mut rems = [0i32; 128];
            softmax_core(x, max, shift, out, &mut rems);
            return Ok(());
        }
        129..=256 => {
            let mut rems = [0i32; 256];
            softmax_core(x, max, shift, out, &mut rems);
            return Ok(());
        }
        257..=512 => {
            let mut rems = [0i32; 512];
            softmax_core(x, max, shift, out, &mut rems);
            return Ok(());
        }
        _ => {}
    }
    softmax_q16_large(x, max, shift, out);
    Ok(())
}

/// Allocation-free fallback for `x.len() > 512`.
#[inline(never)]
fn softmax_q16_large(x: &[i32], max: i32, shift: u8, out: &mut [i32]) {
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
        return;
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
            let mut got_scratch = vec![0i32; n];
            let mut dirty_rems = vec![0x5555_5555i32; n];
            let mut want = vec![0i32; n];
            softmax_q16(&x, 16, &mut got).unwrap();
            softmax_q16_with_scratch(&x, 16, &mut got_scratch, &mut dirty_rems).unwrap();
            reference_softmax_q16(&x, 16, &mut want);
            assert_eq!(got, want, "mismatch at n={n}");
            assert_eq!(got_scratch, want, "scratch mismatch at n={n}");
            assert_eq!(
                got.iter().map(|&v| i64::from(v)).sum::<i64>(),
                i64::from(POT)
            );
        }
        // Stress all tie-break and split-bucket shapes across shifts and sizes,
        // including heavy tie clusters (all_same), near-full buckets (rem == b_count - 1),
        // and distinct clusters (select_split).
        for &(n, shift) in &[(7usize, 0u8), (33, 8), (129, 12), (197, 12), (256, 16)] {
            for mode in 0..4u32 {
                let mut s = 0x517c_c1b7_2722_0a95u64 ^ ((n as u64) << 8) ^ u64::from(mode);
                let mut x = Vec::with_capacity(n);
                for i in 0..n {
                    s = s.wrapping_mul(6364136223846793005).wrapping_add(1);
                    let v = match mode {
                        0 => ((s >> 56) as i32) & 3,         // heavy ties
                        1 => (i as i32) & 7,                 // periodic ties
                        2 => ((s >> 40) as i32) & 0x3ff,     // dense cluster
                        _ => (((s >> 32) as i32) >> 14) * 3, // wide spread with zeros
                    };
                    x.push(v);
                }
                let mut got = vec![0i32; n];
                let mut dirty_rems = vec![-1i32; n];
                let mut want = vec![0i32; n];
                softmax_q16_with_scratch(&x, shift, &mut got, &mut dirty_rems).unwrap();
                reference_softmax_q16(&x, shift, &mut want);
                assert_eq!(got, want, "mismatch n={n} shift={shift} mode={mode}");
            }
        }
    }
}
