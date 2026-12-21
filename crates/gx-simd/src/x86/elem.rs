//! AVX2 and AVX-512 integer element-wise kernels (`pool_max`, `layernorm_u7`),
//! bit-exact with [`crate::scalar`].

use core::arch::x86_64::*;

use crate::{AttnShape, Level, Tier, scalar};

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

/// `attn_qk_scores` at `level`; the caller checked every slice length and bound.
pub(crate) fn attn_qk_scores(level: Level, q: &[u8], k: &[i8], shape: AttnShape, out: &mut [i32]) {
    let AttnShape {
        m,
        d,
        d_head,
        head_off,
    } = shape;
    if m == 0 || d_head == 0 {
        out.fill(0);
        return;
    }
    match level.tier() {
        Tier::Scalar => scalar::attn_qk_scores(q, k, m, d, d_head, head_off, out),
        // SAFETY: as in `pool_max`: the Level's tier was detected on this CPU.
        Tier::Avx2 => unsafe { attn_qk_scores2(q, k, m, d, d_head, head_off, out) },
        // SAFETY: as in `pool_max`: the Level's tier was detected on this CPU.
        Tier::Avx512Vnni => unsafe { attn_qk_scores512(q, k, m, d, d_head, head_off, out) },
    }
}

/// `attn_wv_u8` at `level`; the caller checked every slice length.
pub(crate) fn attn_wv_u8(
    level: Level,
    weights: &[i32],
    v: &[u8],
    shape: AttnShape,
    out: &mut [u8],
) {
    let AttnShape {
        m,
        d,
        d_head,
        head_off,
    } = shape;
    if d_head == 0 {
        return;
    }
    if m == 0 {
        out.fill(0);
        return;
    }
    match level.tier() {
        Tier::Scalar => scalar::attn_wv_u8(weights, v, m, d, d_head, head_off, out),
        // SAFETY: as in `pool_max`: the Level's tier was detected on this CPU.
        Tier::Avx2 => unsafe { attn_wv_u8_2(weights, v, m, d, d_head, head_off, out) },
        // SAFETY: as in `pool_max`: the Level's tier was detected on this CPU.
        Tier::Avx512Vnni => unsafe { attn_wv_u8_512(weights, v, m, d, d_head, head_off, out) },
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

#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx512vnni")]
fn attn_qk_scores512(
    q: &[u8],
    k: &[i8],
    m: usize,
    d: usize,
    d_head: usize,
    head_off: usize,
    out: &mut [i32],
) {
    if d_head == 32 {
        let (qp, kp) = (q.as_ptr(), k.as_ptr());
        let zero = _mm512_setzero_si512();
        for i in 0..m {
            // SAFETY: `i < m` and `head_off + 32 <= d` with `q.len() == m * d`. AVX-512F/VNNI held.
            let qv = unsafe { _mm256_loadu_si256(qp.add(i * d + head_off).cast()) };
            let qq = _mm512_broadcast_i64x4(qv);
            let row = &mut out[i * m..(i + 1) * m];
            let mut j = 0;
            while j + 2 <= m {
                // SAFETY: `j + 1 < m` and `head_off + 32 <= d` with `k.len() == m * d`. AVX-512F/VNNI held.
                let (kj0, kj1) = unsafe {
                    (
                        _mm256_loadu_si256(kp.add(j * d + head_off).cast()),
                        _mm256_loadu_si256(kp.add((j + 1) * d + head_off).cast()),
                    )
                };
                let kk = _mm512_inserti64x4::<1>(_mm512_castsi256_si512(kj0), kj1);
                let p = _mm512_dpbusd_epi32(zero, qq, kk);
                let lo = _mm512_castsi512_si256(p);
                let hi = _mm512_extracti64x4_epi64::<1>(p);
                let s1 = _mm256_hadd_epi32(lo, hi);
                let s2 = _mm256_hadd_epi32(s1, s1);
                let s3 = _mm_add_epi32(
                    _mm256_castsi256_si128(s2),
                    _mm256_extracti128_si256::<1>(s2),
                );
                row[j] = _mm_cvtsi128_si32(s3);
                row[j + 1] = _mm_extract_epi32::<1>(s3);
                j += 2;
            }
            if j < m {
                // SAFETY: `j < m` and `head_off + 32 <= d` with `k.len() == m * d`. AVX-512VL/VNNI held.
                let kj = unsafe { _mm256_loadu_si256(kp.add(j * d + head_off).cast()) };
                let p = _mm256_dpbusd_epi32(_mm256_setzero_si256(), qv, kj);
                let s = _mm_add_epi32(_mm256_castsi256_si128(p), _mm256_extracti128_si256::<1>(p));
                let s = _mm_add_epi32(s, _mm_shuffle_epi32::<0b0100_1110>(s));
                let s = _mm_add_epi32(s, _mm_shuffle_epi32::<0b1011_0001>(s));
                row[j] = _mm_cvtsi128_si32(s);
            }
        }
        return;
    }
    for i in 0..m {
        let qi = &q[i * d + head_off..i * d + head_off + d_head];
        let row = &mut out[i * m..(i + 1) * m];
        for (j, dst) in row.iter_mut().enumerate() {
            let kj = &k[j * d + head_off..j * d + head_off + d_head];
            *dst = super::dot512(qi, kj);
        }
    }
}

#[target_feature(enable = "avx2")]
fn attn_qk_scores2(
    q: &[u8],
    k: &[i8],
    m: usize,
    d: usize,
    d_head: usize,
    head_off: usize,
    out: &mut [i32],
) {
    if d_head == 32 {
        let (qp, kp, ones) = (q.as_ptr(), k.as_ptr(), _mm256_set1_epi16(1));
        for i in 0..m {
            // SAFETY: `i < m` and `head_off + 32 <= d` with `q.len() == m * d`. AVX2 held.
            let qv = unsafe { _mm256_loadu_si256(qp.add(i * d + head_off).cast()) };
            let row = &mut out[i * m..(i + 1) * m];
            for (j, dst) in row.iter_mut().enumerate() {
                // SAFETY: `j < m` and `head_off + 32 <= d` with `k.len() == m * d`. AVX2 held.
                let kj = unsafe { _mm256_loadu_si256(kp.add(j * d + head_off).cast()) };
                let p = _mm256_madd_epi16(_mm256_maddubs_epi16(qv, kj), ones);
                let s = _mm_add_epi32(_mm256_castsi256_si128(p), _mm256_extracti128_si256::<1>(p));
                let s = _mm_add_epi32(s, _mm_shuffle_epi32::<0b0100_1110>(s));
                let s = _mm_add_epi32(s, _mm_shuffle_epi32::<0b1011_0001>(s));
                *dst = _mm_cvtsi128_si32(s);
            }
        }
        return;
    }
    for i in 0..m {
        let qi = &q[i * d + head_off..i * d + head_off + d_head];
        let row = &mut out[i * m..(i + 1) * m];
        for (j, dst) in row.iter_mut().enumerate() {
            let kj = &k[j * d + head_off..j * d + head_off + d_head];
            *dst = super::dot2(qi, kj);
        }
    }
}

#[target_feature(enable = "avx512f,avx512bw,avx512vl")]
fn attn_wv_u8_512(
    weights: &[i32],
    v: &[u8],
    m: usize,
    d: usize,
    d_head: usize,
    head_off: usize,
    out: &mut [u8],
) {
    let (vp, op) = (v.as_ptr(), out.as_mut_ptr());
    let (zero, half, v127) = (
        _mm512_setzero_si512(),
        _mm512_set1_epi32(32_768),
        _mm512_set1_epi32(127),
    );
    if d_head == 32 {
        let (mut a0, mut a1) = (zero, zero);
        for (j, &wj) in weights.iter().enumerate().take(m) {
            if wj == 0 {
                continue;
            }
            let vw = _mm512_set1_epi32(wj);
            // SAFETY: `j < m` and `head_off + 32 <= d` with `v.len() == m * d`. AVX-512F held.
            let (b0, b1) = unsafe {
                (
                    _mm_loadu_si128(vp.add(j * d + head_off).cast()),
                    _mm_loadu_si128(vp.add(j * d + head_off + 16).cast()),
                )
            };
            a0 = _mm512_add_epi32(a0, _mm512_mullo_epi32(vw, _mm512_cvtepu8_epi32(b0)));
            a1 = _mm512_add_epi32(a1, _mm512_mullo_epi32(vw, _mm512_cvtepu8_epi32(b1)));
        }
        let y0 = _mm512_min_epi32(
            _mm512_max_epi32(_mm512_srai_epi32::<16>(_mm512_add_epi32(a0, half)), zero),
            v127,
        );
        let y1 = _mm512_min_epi32(
            _mm512_max_epi32(_mm512_srai_epi32::<16>(_mm512_add_epi32(a1, half)), zero),
            v127,
        );
        // SAFETY: `out.len() == 32`. AVX-512F held.
        unsafe {
            _mm_storeu_si128(op.cast(), _mm512_cvtepi32_epi8(y0));
            _mm_storeu_si128(op.add(16).cast(), _mm512_cvtepi32_epi8(y1));
        }
        return;
    }
    let mut col = 0;
    while col + 16 <= d_head {
        let mut a = zero;
        for (j, &wj) in weights.iter().enumerate().take(m) {
            if wj == 0 {
                continue;
            }
            let vw = _mm512_set1_epi32(wj);
            // SAFETY: `j < m` and `head_off + col + 16 <= d` with `v.len() == m * d`. AVX-512F held.
            let b = unsafe { _mm_loadu_si128(vp.add(j * d + head_off + col).cast()) };
            a = _mm512_add_epi32(a, _mm512_mullo_epi32(vw, _mm512_cvtepu8_epi32(b)));
        }
        let y = _mm512_min_epi32(
            _mm512_max_epi32(_mm512_srai_epi32::<16>(_mm512_add_epi32(a, half)), zero),
            v127,
        );
        // SAFETY: `col + 16 <= d_head == out.len()`. AVX-512F held.
        unsafe { _mm_storeu_si128(op.add(col).cast(), _mm512_cvtepi32_epi8(y)) };
        col += 16;
    }
    if col < d_head {
        scalar::attn_wv_u8(
            weights,
            v,
            m,
            d,
            d_head - col,
            head_off + col,
            &mut out[col..],
        );
    }
}

#[target_feature(enable = "avx2")]
fn attn_wv_u8_2(
    weights: &[i32],
    v: &[u8],
    m: usize,
    d: usize,
    d_head: usize,
    head_off: usize,
    out: &mut [u8],
) {
    scalar::attn_wv_u8(weights, v, m, d, d_head, head_off, out);
}
