//! AVX-512 `f32` GEMM and element-wise kernels, bit-exact with
//! [`crate::f32::spec`]: separate `vmulps` and `vaddps` (no FMA contraction)
//! and identical reduction/accumulation order.
//!
//! Register-blocking keeps weight/output tiles in ZMM registers across rows
//! and columns so every cached operand is reused 4x-8x instead of streaming
//! weights from L2 per row.

use core::arch::x86_64::*;

use crate::Dims;

/// Extracts the upper 256 bits (`lanes 8..16`) of a `__m512` using AVX-512F/VL.
#[inline]
#[target_feature(enable = "avx512f,avx512vl")]
fn hi256(v: __m512) -> __m256 {
    _mm256_castpd_ps(_mm512_extractf64x4_pd::<1>(_mm512_castps_pd(v)))
}

/// Folds one 16-lane accumulator in `spec::fold`'s exact 8 -> 4 -> 2 -> 1 order.
#[inline]
#[target_feature(enable = "avx512f,avx512vl")]
fn fold512(v: __m512) -> f32 {
    let a8 = _mm256_add_ps(_mm512_castps512_ps256(v), hi256(v));
    let lo128 = _mm256_castps256_ps128(a8);
    let hi128 = _mm256_extractf128_ps::<1>(a8);
    let a4 = _mm_add_ps(lo128, hi128);
    let a2 = _mm_add_ps(a4, _mm_movehl_ps(a4, a4));
    let a1 = _mm_add_ss(a2, _mm_shuffle_ps::<0x55>(a2, a2));
    _mm_cvtss_f32(a1)
}

/// Folds four 16-lane accumulators into one 4-lane vector in `spec::fold`'s
/// exact order: lane `i` equals `fold512(v[i])`.
#[inline]
#[target_feature(enable = "avx512f,avx512vl")]
fn fold512x4(v: [__m512; 4]) -> __m128 {
    let a4 = |x: __m512| {
        let a8 = _mm256_add_ps(_mm512_castps512_ps256(x), hi256(x));
        _mm_add_ps(_mm256_castps256_ps128(a8), _mm256_extractf128_ps::<1>(a8))
    };
    let (r0, r1, r2, r3) = (a4(v[0]), a4(v[1]), a4(v[2]), a4(v[3]));
    let t0 = _mm_unpacklo_ps(r0, r1);
    let t1 = _mm_unpacklo_ps(r2, r3);
    let t2 = _mm_unpackhi_ps(r0, r1);
    let t3 = _mm_unpackhi_ps(r2, r3);
    let c0 = _mm_movelh_ps(t0, t1);
    let c1 = _mm_movehl_ps(t1, t0);
    let c2 = _mm_movelh_ps(t2, t3);
    let c3 = _mm_movehl_ps(t3, t2);
    _mm_add_ps(_mm_add_ps(c0, c2), _mm_add_ps(c1, c3))
}

/// Folds, adds optional bias, and stores one `MR x NR` tile for [`mk_gemm512`].
#[inline]
#[target_feature(enable = "avx512f,avx512vl")]
fn gemm512_store<const MR: usize, const NR: usize>(
    acc: &[[__m512; NR]; MR],
    bias: Option<&[f32]>,
    d: Dims,
    r0: usize,
    j0: usize,
    out: &mut [f32],
) {
    if NR == 4 {
        let bv = bias.map(|b| {
            // SAFETY: `j0 + 4 <= d.n == b.len()`.
            unsafe { _mm_loadu_ps(b.as_ptr().add(j0)) }
        });
        for (r, ar) in acc.iter().enumerate() {
            let mut v = fold512x4([ar[0], ar[1], ar[2], ar[3]]);
            if let Some(b) = bv {
                v = _mm_add_ps(v, b);
            }
            // SAFETY: `r0 + MR <= d.m`, `j0 + 4 <= d.n`, `out.len() == d.m * d.n`.
            unsafe { _mm_storeu_ps(out.as_mut_ptr().add((r0 + r) * d.n + j0), v) };
        }
    } else {
        let b0 = bias.map(|b| b[j0]);
        for (r, ar) in acc.iter().enumerate() {
            let mut v = fold512(ar[0]);
            if let Some(b) = b0 {
                v += b;
            }
            out[(r0 + r) * d.n + j0] = v;
        }
    }
}

/// Forward `f32` GEMM micro-kernel: `MR` input rows by `NR` (1 or 4) weight
/// rows, `MR * NR` ZMM accumulators, unfused `mul` + `add`.
#[inline(never)]
#[target_feature(enable = "avx512f,avx512vl")]
fn mk_gemm512<const MR: usize, const NR: usize>(
    x: &[f32],
    w: &[f32],
    bias: Option<&[f32]>,
    d: Dims,
    r0: usize,
    j0: usize,
    out: &mut [f32],
) {
    let chunks = d.k / 16;
    let rem = d.k % 16;
    let mut acc = [[_mm512_setzero_ps(); NR]; MR];
    // SAFETY: caller guarantees `r0 + MR <= d.m`, `j0 + NR <= d.n`,
    // `x.len() == d.m * d.k`, and `w.len() == d.n * d.k`.
    let x_ptrs: [*const f32; MR] =
        core::array::from_fn(|r| unsafe { x.as_ptr().add((r0 + r) * d.k) });
    // SAFETY: same as above.
    let w_ptrs: [*const f32; NR] =
        core::array::from_fn(|g| unsafe { w.as_ptr().add((j0 + g) * d.k) });
    for c in 0..chunks {
        let off = c * 16;
        let mut wv = [_mm512_setzero_ps(); NR];
        for (v, &wp) in wv.iter_mut().zip(&w_ptrs) {
            // SAFETY: `off + 16 <= d.k`, so `wp.add(off)` reads 16 floats inside `w`.
            *v = unsafe { _mm512_loadu_ps(wp.add(off)) };
        }
        for (ar, &xp) in acc.iter_mut().zip(&x_ptrs) {
            // SAFETY: `off + 16 <= d.k`, so `xp.add(off)` reads 16 floats inside `x`.
            let xv = unsafe { _mm512_loadu_ps(xp.add(off)) };
            for (s, v) in ar.iter_mut().zip(&wv) {
                *s = _mm512_add_ps(*s, _mm512_mul_ps(xv, *v));
            }
        }
    }
    if rem > 0 {
        let off = chunks * 16;
        let mask = ((1u32 << rem) - 1) as u16;
        let mut wv = [_mm512_setzero_ps(); NR];
        for (v, &wp) in wv.iter_mut().zip(&w_ptrs) {
            // SAFETY: `mask` enables `0..rem`, and `off + rem == d.k`.
            *v = unsafe { _mm512_maskz_loadu_ps(mask, wp.add(off)) };
        }
        for (ar, &xp) in acc.iter_mut().zip(&x_ptrs) {
            // SAFETY: `mask` enables `0..rem`, and `off + rem == d.k`.
            let xv = unsafe { _mm512_maskz_loadu_ps(mask, xp.add(off)) };
            for (s, v) in ar.iter_mut().zip(&wv) {
                *s = _mm512_add_ps(*s, _mm512_mul_ps(xv, *v));
            }
        }
    }
    gemm512_store(&acc, bias, d, r0, j0, out);
}

/// Walks all `d.m` rows in blocks of 6 for `NR` output columns at `j0`.
#[inline]
#[target_feature(enable = "avx512f,avx512vl")]
fn drive_gemm512<const NR: usize>(
    x: &[f32],
    w: &[f32],
    bias: Option<&[f32]>,
    d: Dims,
    j0: usize,
    out: &mut [f32],
) {
    let mut r0 = 0;
    while r0 + 6 <= d.m {
        mk_gemm512::<6, NR>(x, w, bias, d, r0, j0, out);
        r0 += 6;
    }
    match d.m - r0 {
        0 => {}
        1 => mk_gemm512::<1, NR>(x, w, bias, d, r0, j0, out),
        2 => mk_gemm512::<2, NR>(x, w, bias, d, r0, j0, out),
        3 => mk_gemm512::<3, NR>(x, w, bias, d, r0, j0, out),
        4 => mk_gemm512::<4, NR>(x, w, bias, d, r0, j0, out),
        5 => mk_gemm512::<5, NR>(x, w, bias, d, r0, j0, out),
        _ => unreachable!(),
    }
}

/// Forward `f32` GEMM on AVX-512: column-outer (`NR = 4`, remainder `1`),
/// row-inner (`MR = 6`) so 4 weight rows stay in L1D across every input row.
#[target_feature(enable = "avx512f,avx512vl")]
pub(super) fn gemm512(x: &[f32], w: &[f32], bias: Option<&[f32]>, d: Dims, out: &mut [f32]) {
    if d.m == 0 || d.n == 0 {
        return;
    }
    if d.k == 0 {
        if let Some(b) = bias {
            for row in out.chunks_exact_mut(d.n) {
                for (o, &bv) in row.iter_mut().zip(b) {
                    *o = 0.0 + bv;
                }
            }
        } else {
            out.fill(0.0);
        }
        return;
    }
    let mut j0 = 0;
    while j0 + 4 <= d.n {
        drive_gemm512::<4>(x, w, bias, d, j0, out);
        j0 += 4;
    }
    while j0 < d.n {
        drive_gemm512::<1>(x, w, bias, d, j0, out);
        j0 += 1;
    }
}

/// Loads an `MR x NW` tile from `out` into ZMM accumulators for [`mk_rank_k512`].
#[inline]
#[target_feature(enable = "avx512f")]
fn load_rank_k_acc<const MR: usize, const NW: usize>(
    out: &[f32],
    d: Dims,
    r0: usize,
    c0: usize,
    mask: u16,
) -> [[__m512; NW]; MR] {
    let mut acc = [[_mm512_setzero_ps(); NW]; MR];
    let op = out.as_ptr();
    for (r, ar) in acc.iter_mut().enumerate() {
        let base = (r0 + r) * d.n + c0;
        for (w, s) in ar.iter_mut().enumerate() {
            // SAFETY: caller guarantees `r0 + MR <= d.m`, `out.len() == d.m * d.n`,
            // and `c0 + 16*NW <= d.n` when `NW > 1` or `mask` bounds `c0..d.n` when `NW == 1`.
            *s = unsafe {
                if NW == 1 {
                    _mm512_maskz_loadu_ps(mask, op.add(base))
                } else {
                    _mm512_loadu_ps(op.add(base + w * 16))
                }
            };
        }
    }
    acc
}

/// Stores an `MR x NW` accumulator tile back into `out` for [`mk_rank_k512`].
#[inline]
#[target_feature(enable = "avx512f")]
fn store_rank_k_acc<const MR: usize, const NW: usize>(
    acc: &[[__m512; NW]; MR],
    d: Dims,
    r0: usize,
    c0: usize,
    mask: u16,
    out: &mut [f32],
) {
    let op = out.as_mut_ptr();
    for (r, ar) in acc.iter().enumerate() {
        let base = (r0 + r) * d.n + c0;
        for (w, s) in ar.iter().enumerate() {
            // SAFETY: same bounds as initial `out` load; `out` is uniquely borrowed.
            unsafe {
                if NW == 1 {
                    _mm512_mask_storeu_ps(op.add(base), mask, *s);
                } else {
                    _mm512_storeu_ps(op.add(base + w * 16), *s);
                }
            }
        }
    }
}

/// Rank-k micro-kernel for `gemm_nn` (`TRANS_A = false`) and `gemm_tn`
/// (`TRANS_A = true`), either accumulating (`ACCUM = true`) or overwriting
/// from `+0.0` (`ACCUM = false`): `MR` rows by `NW` ZMM columns (16..64
/// floats), walking `t = 0..d.k` in strict ascending order with unfused
/// `mul` + `add`.
#[inline(never)]
#[target_feature(enable = "avx512f")]
fn mk_rank_k512<const MR: usize, const NW: usize, const TRANS_A: bool, const ACCUM: bool>(
    a: &[f32],
    b: &[f32],
    d: Dims,
    r0: usize,
    c0: usize,
    mask: u16,
    out: &mut [f32],
) {
    let mut acc = if ACCUM {
        load_rank_k_acc::<MR, NW>(out, d, r0, c0, mask)
    } else {
        [[_mm512_setzero_ps(); NW]; MR]
    };
    // SAFETY: `c0 <= d.n`, `b.len() == d.k * d.n`, so `b_ptr` starts at row 0 col `c0`.
    let mut b_ptr = unsafe { b.as_ptr().add(c0) };
    let mut a_t_ptr = if TRANS_A {
        // SAFETY: `r0 < d.m <= d.k * d.m == a.len()` (caller returns early on `d.k == 0`).
        unsafe { a.as_ptr().add(r0) }
    } else {
        a.as_ptr()
    };
    let a_ptrs: [*const f32; MR] = core::array::from_fn(|r| {
        if TRANS_A {
            a.as_ptr()
        } else {
            // SAFETY: `r0 + MR <= d.m` and `a.len() == d.m * d.k`.
            unsafe { a.as_ptr().add((r0 + r) * d.k) }
        }
    });
    for t in 0..d.k {
        let mut bv = [_mm512_setzero_ps(); NW];
        for (w, v) in bv.iter_mut().enumerate() {
            // SAFETY: `t < d.k` and column bounds match initial `out` load.
            *v = unsafe {
                if NW == 1 {
                    _mm512_maskz_loadu_ps(mask, b_ptr)
                } else {
                    _mm512_loadu_ps(b_ptr.add(w * 16))
                }
            };
        }
        for (r, ar) in acc.iter_mut().enumerate() {
            // SAFETY: `t < d.k`, `r < MR`, and `a` bounds checked by caller.
            let av_scalar = unsafe {
                if TRANS_A {
                    *a_t_ptr.add(r)
                } else {
                    *a_ptrs[r].add(t)
                }
            };
            let av = _mm512_set1_ps(av_scalar);
            for (s, v) in ar.iter_mut().zip(&bv) {
                *s = _mm512_add_ps(*s, _mm512_mul_ps(av, *v));
            }
        }
        b_ptr = b_ptr.wrapping_add(d.n);
        if TRANS_A {
            a_t_ptr = a_t_ptr.wrapping_add(d.m);
        }
    }
    store_rank_k_acc(&acc, d, r0, c0, mask, out);
}

/// Walks all `d.m` rows in blocks of 6 for `NW`-ZMM column strip `c0`.
#[inline]
#[target_feature(enable = "avx512f")]
fn drive_rank_k512<const NW: usize, const TRANS_A: bool, const ACCUM: bool>(
    a: &[f32],
    b: &[f32],
    d: Dims,
    c0: usize,
    mask: u16,
    out: &mut [f32],
) {
    let mut r0 = 0;
    while r0 + 6 <= d.m {
        mk_rank_k512::<6, NW, TRANS_A, ACCUM>(a, b, d, r0, c0, mask, out);
        r0 += 6;
    }
    match d.m - r0 {
        0 => {}
        1 => mk_rank_k512::<1, NW, TRANS_A, ACCUM>(a, b, d, r0, c0, mask, out),
        2 => mk_rank_k512::<2, NW, TRANS_A, ACCUM>(a, b, d, r0, c0, mask, out),
        3 => mk_rank_k512::<3, NW, TRANS_A, ACCUM>(a, b, d, r0, c0, mask, out),
        4 => mk_rank_k512::<4, NW, TRANS_A, ACCUM>(a, b, d, r0, c0, mask, out),
        5 => mk_rank_k512::<5, NW, TRANS_A, ACCUM>(a, b, d, r0, c0, mask, out),
        _ => unreachable!(),
    }
}

#[target_feature(enable = "avx512f")]
fn rank_k_gemm512<const TRANS_A: bool, const ACCUM: bool>(
    a: &[f32],
    b: &[f32],
    d: Dims,
    out: &mut [f32],
) {
    if d.m == 0 || d.n == 0 {
        return;
    }
    if d.k == 0 {
        if !ACCUM {
            out.fill(0.0);
        }
        return;
    }
    let mut c0 = 0;
    while c0 + 64 <= d.n {
        drive_rank_k512::<4, TRANS_A, ACCUM>(a, b, d, c0, 0xFFFF, out);
        c0 += 64;
    }
    while c0 + 32 <= d.n {
        drive_rank_k512::<2, TRANS_A, ACCUM>(a, b, d, c0, 0xFFFF, out);
        c0 += 32;
    }
    while c0 < d.n {
        let rem = (d.n - c0).min(16);
        let mask = u32::MAX.checked_shr(32 - rem as u32).unwrap_or(0) as u16;
        drive_rank_k512::<1, TRANS_A, ACCUM>(a, b, d, c0, mask, out);
        c0 += rem;
    }
}

/// `gemm_nn` on AVX-512: bit-exact with `spec::gemm_nn`.
#[target_feature(enable = "avx512f")]
pub(super) fn gemm_nn512(a: &[f32], b: &[f32], d: Dims, out: &mut [f32]) {
    rank_k_gemm512::<false, true>(a, b, d, out);
}

/// `gemm_nn_set` on AVX-512: bit-exact overwrite version of `gemm_nn`.
#[target_feature(enable = "avx512f")]
pub(super) fn gemm_nn_set512(a: &[f32], b: &[f32], d: Dims, out: &mut [f32]) {
    rank_k_gemm512::<false, false>(a, b, d, out);
}

/// `gemm_tn` on AVX-512: bit-exact with `spec::gemm_tn`.
#[target_feature(enable = "avx512f")]
pub(super) fn gemm_tn512(a: &[f32], b: &[f32], d: Dims, out: &mut [f32]) {
    rank_k_gemm512::<true, true>(a, b, d, out);
}

/// `gemm_tn_set` on AVX-512: bit-exact overwrite version of `gemm_tn`.
#[target_feature(enable = "avx512f")]
pub(super) fn gemm_tn_set512(a: &[f32], b: &[f32], d: Dims, out: &mut [f32]) {
    rank_k_gemm512::<true, false>(a, b, d, out);
}

/// Register-accumulating exact-order sum across `srcs` into `dst` (4 ZMMs = 64
/// floats per strip: zero intermediate stores, zero `1.0 *` multiplies).
#[target_feature(enable = "avx512f")]
pub(super) fn sum_slices512(dst: &mut [f32], srcs: &[&[f32]], accum: bool) {
    let n = dst.len();
    let dp = dst.as_mut_ptr();
    let mut i = 0;
    while i + 64 <= n {
        // SAFETY: `i + 64 <= n == dst.len()` and every `s.len() == n`.
        unsafe {
            let mut v0 = if accum {
                _mm512_loadu_ps(dp.add(i))
            } else {
                _mm512_setzero_ps()
            };
            let mut v1 = if accum {
                _mm512_loadu_ps(dp.add(i + 16))
            } else {
                _mm512_setzero_ps()
            };
            let mut v2 = if accum {
                _mm512_loadu_ps(dp.add(i + 32))
            } else {
                _mm512_setzero_ps()
            };
            let mut v3 = if accum {
                _mm512_loadu_ps(dp.add(i + 48))
            } else {
                _mm512_setzero_ps()
            };
            for s in srcs {
                let sp = s.as_ptr().add(i);
                v0 = _mm512_add_ps(v0, _mm512_loadu_ps(sp));
                v1 = _mm512_add_ps(v1, _mm512_loadu_ps(sp.add(16)));
                v2 = _mm512_add_ps(v2, _mm512_loadu_ps(sp.add(32)));
                v3 = _mm512_add_ps(v3, _mm512_loadu_ps(sp.add(48)));
            }
            _mm512_storeu_ps(dp.add(i), v0);
            _mm512_storeu_ps(dp.add(i + 16), v1);
            _mm512_storeu_ps(dp.add(i + 32), v2);
            _mm512_storeu_ps(dp.add(i + 48), v3);
        }
        i += 64;
    }
    while i < n {
        let rem = (n - i).min(16);
        let mask = u32::MAX.checked_shr(32 - rem as u32).unwrap_or(0) as u16;
        // SAFETY: `mask` bounds `0..rem` within `dst[i..]` and `s[i..]`.
        unsafe {
            let mut v = if accum {
                _mm512_maskz_loadu_ps(mask, dp.add(i))
            } else {
                _mm512_setzero_ps()
            };
            for s in srcs {
                v = _mm512_add_ps(v, _mm512_maskz_loadu_ps(mask, s.as_ptr().add(i)));
            }
            _mm512_mask_storeu_ps(dp.add(i), mask, v);
        }
        i += rem;
    }
}

/// `out[i] = (x[i] * 127.0).round_ties_even().clamp(0.0, 127.0) as u8` on AVX-512.
#[target_feature(enable = "avx512f,avx512bw,avx512vl")]
pub(super) fn to_u7_512(x: &[f32], out: &mut [u8]) {
    let n = x.len();
    let c127 = _mm512_set1_ps(127.0);
    let zero = _mm512_setzero_ps();
    let xp = x.as_ptr();
    let op = out.as_mut_ptr();
    let mut i = 0;
    while i + 16 <= n {
        // SAFETY: `i + 16 <= n == x.len() == out.len()`. AVX-512F/BW/VL held.
        unsafe {
            let v = _mm512_loadu_ps(xp.add(i));
            let r = _mm512_roundscale_ps::<0x08>(_mm512_mul_ps(v, c127));
            let c = _mm512_min_ps(_mm512_max_ps(r, zero), c127);
            let iv = _mm512_cvttps_epi32(c);
            let bv = _mm512_cvtepi32_epi8(iv);
            _mm_storeu_si128(op.add(i).cast(), bv);
        }
        i += 16;
    }
    if i < n {
        let rem = n - i;
        let mask16 = ((1u32 << rem) - 1) as u16;
        // SAFETY: `mask16` bounds `0..rem` within `x[i..]` and `out[i..]`.
        unsafe {
            let v = _mm512_maskz_loadu_ps(mask16, xp.add(i));
            let r = _mm512_roundscale_ps::<0x08>(_mm512_mul_ps(v, c127));
            let c = _mm512_min_ps(_mm512_max_ps(r, zero), c127);
            let iv = _mm512_cvttps_epi32(c);
            let bv = _mm512_cvtepi32_epi8(iv);
            _mm_mask_storeu_epi8(op.add(i).cast(), mask16, bv);
        }
    }
}

/// `out[i] = f32::from(to_u7(x[i]))` on AVX-512.
#[target_feature(enable = "avx512f")]
pub(super) fn to_u7_f32_512(x: &[f32], out: &mut [f32]) {
    let n = x.len();
    let c127 = _mm512_set1_ps(127.0);
    let zero = _mm512_setzero_ps();
    let xp = x.as_ptr();
    let op = out.as_mut_ptr();
    let mut i = 0;
    while i + 16 <= n {
        // SAFETY: `i + 16 <= n == x.len() == out.len()`. AVX-512F held.
        unsafe {
            let v = _mm512_loadu_ps(xp.add(i));
            let r = _mm512_roundscale_ps::<0x08>(_mm512_mul_ps(v, c127));
            let c = _mm512_min_ps(_mm512_max_ps(r, zero), c127);
            _mm512_storeu_ps(op.add(i), c);
        }
        i += 16;
    }
    if i < n {
        let rem = n - i;
        let mask16 = ((1u32 << rem) - 1) as u16;
        // SAFETY: `mask16` bounds `0..rem` within `x[i..]` and `out[i..]`.
        unsafe {
            let v = _mm512_maskz_loadu_ps(mask16, xp.add(i));
            let r = _mm512_roundscale_ps::<0x08>(_mm512_mul_ps(v, c127));
            let c = _mm512_min_ps(_mm512_max_ps(r, zero), c127);
            _mm512_mask_storeu_ps(op.add(i), mask16, c);
        }
    }
}

/// `to_u7` on AVX2 (uses hardware `vroundps` via SSE4.1/AVX).
#[target_feature(enable = "avx2")]
pub(super) fn to_u7_2(x: &[f32], out: &mut [u8]) {
    let n = x.len();
    let c127 = _mm256_set1_ps(127.0);
    let zero = _mm256_setzero_ps();
    let xp = x.as_ptr();
    let mut i = 0;
    while i + 8 <= n {
        // SAFETY: `i + 8 <= n == x.len() == out.len()`. AVX2 held.
        let iv = unsafe {
            let v = _mm256_loadu_ps(xp.add(i));
            let r = _mm256_round_ps::<0x08>(_mm256_mul_ps(v, c127));
            let c = _mm256_min_ps(_mm256_max_ps(r, zero), c127);
            _mm256_cvttps_epi32(c)
        };
        let lo = _mm256_castsi256_si128(iv);
        let hi = _mm256_extracti128_si256::<1>(iv);
        let p16 = _mm_packus_epi32(lo, hi);
        let p8 = _mm_packus_epi16(p16, p16);
        // SAFETY: `i + 8 <= out.len()`.
        unsafe { _mm_storel_epi64(out.as_mut_ptr().add(i).cast(), p8) };
        i += 8;
    }
    for (o, &v) in out[i..].iter_mut().zip(&x[i..]) {
        *o = (v * 127.0).round_ties_even().clamp(0.0, 127.0) as u8;
    }
}
