//! AVX2 and AVX-512 integer element-wise kernels (`pool_max`, `layernorm_u7`),
//! bit-exact with [`crate::scalar`].

use core::arch::x86_64::*;

use crate::{Level, Tier, scalar};

/// `pool_max` at `level`; the caller checked every slice length and group id.
pub(crate) fn pool_max(level: Level, x: &[u8], width: usize, group: &[u8], out: &mut [u8]) {
    match level.tier() {
        Tier::Scalar => scalar::pool_max(x, width, group, out),
        // SAFETY: a Level of tier Avx2 comes only from detection (or a cap of
        // it), which saw AVX2 on this CPU.
        Tier::Avx2 => unsafe { pool_max2(x, width, group, out) },
        // SAFETY: a Level of tier Avx512Vnni comes only from detection, which
        // saw AVX-512 F, BW, VL and VNNI on this CPU.
        Tier::Avx512Vnni => unsafe { pool_max512(x, width, group, out) },
    }
}

/// `layernorm_u7` at `level`; the caller checked every slice length.
pub(crate) fn layernorm_u7(level: Level, x: &mut [u8], gamma: &[i32], beta: &[i32], eps_q16: u64) {
    match level.tier() {
        Tier::Scalar => scalar::layernorm_u7(x, gamma, beta, eps_q16),
        // SAFETY: as in `pool_max`: the Level's tier was detected on this CPU.
        Tier::Avx2 => unsafe { layernorm_u7_2(x, gamma, beta, eps_q16) },
        // SAFETY: as in `pool_max`: the Level's tier was detected on this CPU.
        Tier::Avx512Vnni => unsafe { layernorm_u7_512(x, gamma, beta, eps_q16) },
    }
}

#[target_feature(enable = "avx512f,avx512bw,avx512vl")]
fn pool_max512(x: &[u8], width: usize, group: &[u8], out: &mut [u8]) {
    if width == 0 || out.is_empty() {
        return;
    }
    if group.is_empty() {
        out.fill(0);
        return;
    }
    let rows = group.len();
    if out.len() == width {
        let (xp, op) = (x.as_ptr(), out.as_mut_ptr());
        let mut col = 0;
        while col + 64 <= width {
            // SAFETY: `col + 64 <= width`, `rows * width == x.len()`, `out.len() == width`. AVX-512F/BW held.
            unsafe {
                let mut acc = _mm512_loadu_si512(xp.add(col).cast());
                for r in 1..rows {
                    acc = _mm512_max_epu8(acc, _mm512_loadu_si512(xp.add(r * width + col).cast()));
                }
                _mm512_storeu_si512(op.add(col).cast(), acc);
            }
            col += 64;
        }
        if col < width {
            let mask = u64::MAX >> (64 - (width - col));
            // SAFETY: `width - col` is in `1..64`; `mask` bounds lanes inside each row and `out`. AVX-512BW held.
            unsafe {
                let mut acc = _mm512_maskz_loadu_epi8(mask, xp.add(col).cast());
                for r in 1..rows {
                    let v = _mm512_maskz_loadu_epi8(mask, xp.add(r * width + col).cast());
                    acc = _mm512_max_epu8(acc, v);
                }
                _mm512_mask_storeu_epi8(op.add(col).cast(), mask, acc);
            }
        }
        return;
    }
    out.fill(0);
    for (row, &g) in x.chunks_exact(width).zip(group) {
        let o = &mut out[usize::from(g) * width..][..width];
        let (rp, op) = (row.as_ptr(), o.as_mut_ptr());
        let mut col = 0;
        while col + 64 <= width {
            // SAFETY: `col + 64 <= width == row.len() == o.len()`. AVX-512F/BW held.
            unsafe {
                let a = _mm512_loadu_si512(op.add(col).cast());
                let b = _mm512_loadu_si512(rp.add(col).cast());
                _mm512_storeu_si512(op.add(col).cast(), _mm512_max_epu8(a, b));
            }
            col += 64;
        }
        if col < width {
            let mask = u64::MAX >> (64 - (width - col));
            // SAFETY: `width - col` is in `1..64`; `mask` bounds lanes inside `o[col..]` and `row[col..]`. AVX-512BW held.
            unsafe {
                let a = _mm512_maskz_loadu_epi8(mask, op.add(col).cast());
                let b = _mm512_maskz_loadu_epi8(mask, rp.add(col).cast());
                _mm512_mask_storeu_epi8(op.add(col).cast(), mask, _mm512_max_epu8(a, b));
            }
        }
    }
}

#[target_feature(enable = "avx2")]
fn pool_max2(x: &[u8], width: usize, group: &[u8], out: &mut [u8]) {
    if width == 0 || out.is_empty() {
        return;
    }
    if group.is_empty() {
        out.fill(0);
        return;
    }
    let rows = group.len();
    if out.len() == width {
        let (xp, op) = (x.as_ptr(), out.as_mut_ptr());
        let mut col = 0;
        while col + 32 <= width {
            // SAFETY: `col + 32 <= width`, `rows * width == x.len()`, `out.len() == width`. AVX2 held.
            unsafe {
                let mut acc = _mm256_loadu_si256(xp.add(col).cast());
                for r in 1..rows {
                    acc = _mm256_max_epu8(acc, _mm256_loadu_si256(xp.add(r * width + col).cast()));
                }
                _mm256_storeu_si256(op.add(col).cast(), acc);
            }
            col += 32;
        }
        for c in col..width {
            out[c] = (0..rows).fold(0u8, |m, r| m.max(x[r * width + c]));
        }
        return;
    }
    out.fill(0);
    for (row, &g) in x.chunks_exact(width).zip(group) {
        let o = &mut out[usize::from(g) * width..][..width];
        let (rp, op) = (row.as_ptr(), o.as_mut_ptr());
        let mut col = 0;
        while col + 32 <= width {
            // SAFETY: `col + 32 <= width == row.len() == o.len()`. AVX2 held.
            unsafe {
                let a = _mm256_loadu_si256(op.add(col).cast());
                let b = _mm256_loadu_si256(rp.add(col).cast());
                _mm256_storeu_si256(op.add(col).cast(), _mm256_max_epu8(a, b));
            }
            col += 32;
        }
        for c in col..width {
            o[c] = o[c].max(row[c]);
        }
    }
}

#[target_feature(enable = "avx2")]
fn layernorm_u7_2(x: &mut [u8], gamma: &[i32], beta: &[i32], eps_q16: u64) {
    scalar::layernorm_u7(x, gamma, beta, eps_q16);
}

#[target_feature(enable = "avx512f,avx512bw,avx512vl")]
fn layernorm_u7_512(x: &mut [u8], gamma: &[i32], beta: &[i32], eps_q16: u64) {
    let (d, xp, zero) = (x.len(), x.as_ptr(), _mm512_setzero_si512());
    let (mut vsum, mut i) = (zero, 0);
    while i + 64 <= d {
        // SAFETY: `i + 64 <= d == x.len()`. AVX-512F/BW held.
        let v = unsafe { _mm512_loadu_si512(xp.add(i).cast()) };
        vsum = _mm512_add_epi64(vsum, _mm512_sad_epu8(v, zero));
        i += 64;
    }
    if i < d {
        let mask = u64::MAX >> (64 - (d - i));
        // SAFETY: `d - i` is in `1..64`; `mask` bounds lanes inside `x[i..]`. AVX-512BW held.
        let v = unsafe { _mm512_maskz_loadu_epi8(mask, xp.add(i).cast()) };
        vsum = _mm512_add_epi64(vsum, _mm512_sad_epu8(v, zero));
    }
    let sum = _mm512_reduce_add_epi64(vsum);
    let mean_q8 = if d.is_power_of_two() && d <= 256 {
        sum << (8 - d.trailing_zeros())
    } else {
        (sum << 8) / (d as i64)
    };
    let (vmean, mut vsq, mut i) = (_mm512_set1_epi64(mean_q8), zero, 0);
    while i + 8 <= d {
        // SAFETY: `i + 8 <= d == x.len()`; `_mm_loadl_epi64` reads 8 bytes. AVX-512F held.
        let b = unsafe { _mm_loadl_epi64(xp.add(i).cast()) };
        let diff = _mm512_sub_epi64(_mm512_slli_epi64::<8>(_mm512_cvtepu8_epi64(b)), vmean);
        vsq = _mm512_add_epi64(vsq, _mm512_mul_epi32(diff, diff));
        i += 8;
    }
    let mut sq_sum = _mm512_reduce_add_epi64(vsq);
    for &v in &x[i..] {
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
        scalar::layernorm_u7_norm1(x, gamma, beta, mean_q8);
        return;
    }
    let inv = u32::MAX / (std_q8 as u32);
    let (vinv, vstd) = (
        _mm512_set1_epi64(i64::from(inv)),
        _mm512_set1_epi64(std_q8 as i64),
    );
    let (vone, vhalf, v127) = (
        _mm512_set1_epi64(1),
        _mm512_set1_epi64(32_768),
        _mm512_set1_epi64(127),
    );
    let (xmp, gp, bp, mut i) = (x.as_mut_ptr(), gamma.as_ptr(), beta.as_ptr(), 0);
    while i + 8 <= d {
        // SAFETY: `i + 8 <= d == x.len() == gamma.len() == beta.len()`.
        // `_mm_loadl_epi64`/`_mm_storel_epi64` touch 8 bytes; `_mm256_loadu_si256` reads 8 `i32`s. AVX-512F held.
        unsafe {
            let b = _mm_loadl_epi64(xmp.add(i).cast());
            let xv = _mm512_slli_epi64::<8>(_mm512_cvtepu8_epi64(b));
            let num = _mm512_slli_epi64::<8>(_mm512_sub_epi64(xv, vmean));
            let neg = _mm512_cmplt_epi64_mask(num, zero);
            let mag = _mm512_abs_epi64(num);
            let mut q = _mm512_srli_epi64::<32>(_mm512_mul_epu32(mag, vinv));
            let rem = _mm512_sub_epi64(mag, _mm512_mul_epu32(q, vstd));
            q = _mm512_mask_add_epi64(q, _mm512_cmpge_epu64_mask(rem, vstd), q, vone);
            let norm = _mm512_mask_sub_epi64(q, neg, zero, q);
            let vg = _mm512_cvtepi32_epi64(_mm256_loadu_si256(gp.add(i).cast()));
            let vb =
                _mm512_slli_epi64::<8>(_mm512_cvtepi32_epi64(_mm256_loadu_si256(bp.add(i).cast())));
            let y = _mm512_add_epi64(_mm512_add_epi64(_mm512_mul_epi32(norm, vg), vb), vhalf);
            let out = _mm512_min_epi64(_mm512_max_epi64(_mm512_srai_epi64::<16>(y), zero), v127);
            _mm_storel_epi64(xmp.add(i).cast(), _mm512_cvtepi64_epi8(out));
        }
        i += 8;
    }
    if i < d {
        scalar::layernorm_u7_tail(&mut x[i..], &gamma[i..], &beta[i..], mean_q8, std_q8, inv);
    }
}
