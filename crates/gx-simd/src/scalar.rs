//! The scalar kernels: the specification every other level equals bit for
//! bit. Callers have checked every shape and bound (`kernels`), so no sum
//! here leaves `i32`.

use crate::{Block, Dims, TILE};

/// `gemm` over the packed layout, a tile of 16 outputs at a time.
pub(crate) fn gemm(x: &[u8], w: &[Block], bias: &[i32], d: Dims, out: &mut [i32]) {
    let groups = d.k / 4;
    if d.n == 0 {
        return;
    }
    for (xr, or) in x
        .chunks_exact(d.k.max(1))
        .zip(out.chunks_exact_mut(d.n))
        .take(d.m)
    {
        for (t, (ot, bt)) in or.chunks_mut(TILE).zip(bias.chunks(TILE)).enumerate() {
            let mut acc = [0i32; TILE];
            acc[..bt.len()].copy_from_slice(bt);
            let tile = &w[t * groups..(t + 1) * groups];
            for (blk, a) in tile.iter().zip(xr.as_chunks::<4>().0) {
                for (s, wc) in acc.iter_mut().zip(blk.0.as_chunks::<4>().0) {
                    *s += dot4(a, wc);
                }
            }
            ot.copy_from_slice(&acc[..ot.len()]);
        }
    }
    if d.k == 0 {
        for or in out.chunks_exact_mut(d.n) {
            or.copy_from_slice(bias);
        }
    }
}

fn dot4(a: &[u8], w: &[i8]) -> i32 {
    a.iter()
        .zip(w)
        .map(|(a, w)| i32::from(*a) * i32::from(*w))
        .sum()
}

/// The `or` of every byte (inlined into each level's own code).
#[inline(always)]
pub(crate) fn or_bytes(x: &[u8]) -> u8 {
    x.iter().fold(0, |a, b| a | b)
}

pub(crate) fn dot(a: &[u8], w: &[i8]) -> i32 {
    dot4(a, w)
}

#[inline(always)]
pub(crate) fn requant(acc: &[i32], mult: i32, shift: u8, out: &mut [u8]) {
    let half = 1i64 << (shift - 1);
    for (o, a) in out.iter_mut().zip(acc) {
        let v = (i64::from(*a) * i64::from(mult) + half) >> shift;
        *o = v.clamp(0, 127) as u8;
    }
}

#[inline(always)]
pub(crate) fn requant_i8(acc: &[i32], mult: i32, shift: u8, out: &mut [i8]) {
    let half = 1i64 << (shift - 1);
    for (o, a) in out.iter_mut().zip(acc) {
        let v = (i64::from(*a) * i64::from(mult) + half) >> shift;
        *o = v.clamp(-127, 127) as i8;
    }
}

pub(crate) fn attn_qk_scores(
    q: &[u8],
    k: &[i8],
    m: usize,
    d: usize,
    d_head: usize,
    head_off: usize,
    out: &mut [i32],
) {
    for i in 0..m {
        let qi = &q[i * d + head_off..i * d + head_off + d_head];
        let row = &mut out[i * m..(i + 1) * m];
        for (j, dst) in row.iter_mut().enumerate() {
            let kj = &k[j * d + head_off..j * d + head_off + d_head];
            *dst = dot4(qi, kj);
        }
    }
}

pub(crate) fn attn_wv_u8(
    weights: &[i32],
    v: &[u8],
    m: usize,
    d: usize,
    d_head: usize,
    head_off: usize,
    out: &mut [u8],
) {
    if d_head == 0 {
        return;
    }
    let mut acc = [0i32; 256];
    let mut col = 0;
    while col < d_head {
        let chunk = (d_head - col).min(acc.len());
        let a = &mut acc[..chunk];
        a.fill(0);
        for (j, &wj) in weights.iter().enumerate().take(m) {
            if wj == 0 {
                continue;
            }
            let vr = &v[j * d + head_off + col..j * d + head_off + col + chunk];
            for (s, &x) in a.iter_mut().zip(vr) {
                *s = s.wrapping_add(wj.wrapping_mul(i32::from(x)));
            }
        }
        for (dst, &s) in out[col..col + chunk].iter_mut().zip(a.iter()) {
            *dst = ((s.wrapping_add(32_768)) >> 16).clamp(0, 127) as u8;
        }
        col += chunk;
    }
}

#[inline(always)]
pub(crate) fn narrow(x: &[i32], shift: u8, out: &mut [u8]) {
    for (o, v) in out.iter_mut().zip(x) {
        *o = (*v >> shift).clamp(0, 127) as u8;
    }
}

#[inline(always)]
pub(crate) fn add_row(w: &[i8], mult: i32, out: &mut [i32]) {
    for (s, v) in out.iter_mut().zip(w) {
        *s += mult * i32::from(*v);
    }
}

#[inline(always)]
pub(crate) fn pool_sum(x: &[u8], width: usize, group: &[u8], out: &mut [i32]) {
    out.fill(0);
    if width == 0 {
        return;
    }
    for (row, g) in x.chunks_exact(width).zip(group) {
        let o = &mut out[usize::from(*g) * width..][..width];
        for (s, v) in o.iter_mut().zip(row) {
            *s += i32::from(*v);
        }
    }
}

#[inline(always)]
pub(crate) fn pool_max(x: &[u8], width: usize, group: &[u8], out: &mut [u8]) {
    out.fill(0);
    if width == 0 {
        return;
    }
    for (row, g) in x.chunks_exact(width).zip(group) {
        let o = &mut out[usize::from(*g) * width..][..width];
        for (s, v) in o.iter_mut().zip(row) {
            *s = (*s).max(*v);
        }
    }
}

#[inline(always)]
pub(crate) fn layernorm_u7_norm1(x: &mut [u8], gamma: &[i32], beta: &[i32], mean_q8: i64) {
    for (dst, (&g, &b)) in x.iter_mut().zip(gamma.iter().zip(beta)) {
        let norm_q8 = ((i64::from(*dst) << 8) - mean_q8) << 8;
        let y_q16 = norm_q8 * i64::from(g) + (i64::from(b) << 8);
        *dst = ((y_q16 + 32_768) >> 16).clamp(0, 127) as u8;
    }
}

#[inline(always)]
pub(crate) fn layernorm_u7_tail(
    x: &mut [u8],
    gamma: &[i32],
    beta: &[i32],
    mean_q8: i64,
    std_q8: u64,
    inv: u32,
) {
    let inv64 = u64::from(inv);
    for (dst, (&g, &b)) in x.iter_mut().zip(gamma.iter().zip(beta)) {
        let num = ((i64::from(*dst) << 8) - mean_q8) << 8;
        let mag = num.unsigned_abs();
        let mut q = (mag * inv64) >> 32;
        q += u64::from(mag - q * std_q8 >= std_q8);
        let norm_q8 = if num < 0 { -(q as i64) } else { q as i64 };
        let y_q16 = norm_q8 * i64::from(g) + (i64::from(b) << 8);
        *dst = ((y_q16 + 32_768) >> 16).clamp(0, 127) as u8;
    }
}

#[inline(always)]
pub(crate) fn layernorm_u7(x: &mut [u8], gamma: &[i32], beta: &[i32], eps_q16: u64) {
    let d = x.len();
    let sum: i64 = x.iter().map(|&v| i64::from(v)).sum();
    let mean_q8 = if d.is_power_of_two() && d <= 256 {
        sum << (8 - d.trailing_zeros())
    } else {
        (sum << 8) / (d as i64)
    };
    let mut sq_sum: i64 = 0;
    for &v in x.iter() {
        let diff = (i64::from(v) << 8) - mean_q8;
        sq_sum += diff * diff;
    }
    let var_q16 = if d.is_power_of_two() {
        (sq_sum as u64) >> d.trailing_zeros()
    } else {
        (sq_sum as u64) / (d as u64)
    };
    let std_q8 = var_q16.saturating_add(eps_q16).isqrt().max(1);
    if std_q8 == 1 {
        layernorm_u7_norm1(x, gamma, beta, mean_q8);
        return;
    }
    // `|num| <= 65280 * 256 < 2^24` and `2 <= std_q8 <= u32::MAX`: a 32-bit
    // reciprocal `(mag * (u32::MAX / std_q8)) >> 32` is within 1 of `mag / std_q8`.
    let inv = u32::MAX / (std_q8 as u32);
    layernorm_u7_tail(x, gamma, beta, mean_q8, std_q8, inv);
}

pub(crate) fn argmax(x: &[i32]) -> u16 {
    let mut best = 0;
    for (i, v) in x.iter().enumerate() {
        if *v > x[best] {
            best = i;
        }
    }
    best as u16
}

/// The dispatch where no SIMD kernel exists: every level runs the scalar code.
#[cfg(not(target_arch = "x86_64"))]
pub(crate) mod portable {
    use crate::{AttnShape, Block, Dims, Level};

    pub(crate) fn gemm(_: Level, x: &[u8], w: &[Block], bias: &[i32], d: Dims, out: &mut [i32]) {
        super::gemm(x, w, bias, d, out);
    }

    pub(crate) fn or_bytes(_: Level, x: &[u8]) -> u8 {
        super::or_bytes(x)
    }

    pub(crate) fn dot(_: Level, a: &[u8], w: &[i8]) -> i32 {
        super::dot(a, w)
    }

    pub(crate) fn requant(_: Level, acc: &[i32], mult: i32, shift: u8, out: &mut [u8]) {
        super::requant(acc, mult, shift, out);
    }

    pub(crate) fn requant_i8(_: Level, acc: &[i32], mult: i32, shift: u8, out: &mut [i8]) {
        super::requant_i8(acc, mult, shift, out);
    }

    pub(crate) fn attn_qk_scores(_: Level, q: &[u8], k: &[i8], shape: AttnShape, out: &mut [i32]) {
        super::attn_qk_scores(q, k, shape.m, shape.d, shape.d_head, shape.head_off, out);
    }

    pub(crate) fn attn_wv_u8(
        _: Level,
        weights: &[i32],
        v: &[u8],
        shape: AttnShape,
        out: &mut [u8],
    ) {
        super::attn_wv_u8(
            weights,
            v,
            shape.m,
            shape.d,
            shape.d_head,
            shape.head_off,
            out,
        );
    }

    pub(crate) fn narrow(_: Level, x: &[i32], shift: u8, out: &mut [u8]) {
        super::narrow(x, shift, out);
    }

    pub(crate) fn pool_sum(_: Level, x: &[u8], width: usize, group: &[u8], out: &mut [i32]) {
        super::pool_sum(x, width, group, out);
    }

    pub(crate) fn pool_max(_: Level, x: &[u8], width: usize, group: &[u8], out: &mut [u8]) {
        super::pool_max(x, width, group, out);
    }

    pub(crate) fn layernorm_u7(_: Level, x: &mut [u8], gamma: &[i32], beta: &[i32], eps_q16: u64) {
        super::layernorm_u7(x, gamma, beta, eps_q16);
    }

    pub(crate) fn add_row(_: Level, w: &[i8], mult: i32, out: &mut [i32]) {
        super::add_row(w, mult, out);
    }
}
