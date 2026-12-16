//! AVX-512 element-wise and reduction `f32` / QAT kernels, bit-exact with
//! [`crate::f32::spec`].

use core::arch::x86_64::*;

use crate::f32::RequantOut;

/// Register-accumulating exact-order sum across `srcs` into `dst`.
///
/// Reduces in groups of 8 source slices at a time using 8 ZMM accumulators
/// (128 floats = 512 bytes per step) so at most 9 streams (8 read + 1 write)
/// compete for L1D, L1 DTLB, and hardware stream prefetchers while keeping
/// strict left-to-right IEEE-754 summation order.
#[target_feature(enable = "avx512f")]
pub(super) fn sum_slices512(dst: &mut [f32], srcs: &[&[f32]], accum: bool) {
    let n = dst.len();
    if srcs.is_empty() {
        if !accum {
            dst.fill(0.0);
        }
        return;
    }
    let dp = dst.as_mut_ptr();
    for (g_idx, group) in srcs.chunks(8).enumerate() {
        let load_dst = accum || g_idx > 0;
        let mut i = 0;
        while i + 128 <= n {
            // SAFETY: `i + 128 <= n == dst.len()` and every `s.len() == n`.
            unsafe {
                let [
                    mut v0,
                    mut v1,
                    mut v2,
                    mut v3,
                    mut v4,
                    mut v5,
                    mut v6,
                    mut v7,
                ] = if load_dst {
                    [
                        _mm512_loadu_ps(dp.add(i)),
                        _mm512_loadu_ps(dp.add(i + 16)),
                        _mm512_loadu_ps(dp.add(i + 32)),
                        _mm512_loadu_ps(dp.add(i + 48)),
                        _mm512_loadu_ps(dp.add(i + 64)),
                        _mm512_loadu_ps(dp.add(i + 80)),
                        _mm512_loadu_ps(dp.add(i + 96)),
                        _mm512_loadu_ps(dp.add(i + 112)),
                    ]
                } else {
                    [_mm512_setzero_ps(); 8]
                };
                for s in group {
                    let sp = s.as_ptr().add(i);
                    v0 = _mm512_add_ps(v0, _mm512_loadu_ps(sp));
                    v1 = _mm512_add_ps(v1, _mm512_loadu_ps(sp.add(16)));
                    v2 = _mm512_add_ps(v2, _mm512_loadu_ps(sp.add(32)));
                    v3 = _mm512_add_ps(v3, _mm512_loadu_ps(sp.add(48)));
                    v4 = _mm512_add_ps(v4, _mm512_loadu_ps(sp.add(64)));
                    v5 = _mm512_add_ps(v5, _mm512_loadu_ps(sp.add(80)));
                    v6 = _mm512_add_ps(v6, _mm512_loadu_ps(sp.add(96)));
                    v7 = _mm512_add_ps(v7, _mm512_loadu_ps(sp.add(112)));
                }
                _mm512_storeu_ps(dp.add(i), v0);
                _mm512_storeu_ps(dp.add(i + 16), v1);
                _mm512_storeu_ps(dp.add(i + 32), v2);
                _mm512_storeu_ps(dp.add(i + 48), v3);
                _mm512_storeu_ps(dp.add(i + 64), v4);
                _mm512_storeu_ps(dp.add(i + 80), v5);
                _mm512_storeu_ps(dp.add(i + 96), v6);
                _mm512_storeu_ps(dp.add(i + 112), v7);
            }
            i += 128;
        }
        while i < n {
            let rem = (n - i).min(16);
            let mask = u32::MAX.checked_shr(32 - rem as u32).unwrap_or(0) as u16;
            // SAFETY: `mask` bounds `0..rem` within `dst[i..]` and `s[i..]`.
            unsafe {
                let mut v = if load_dst {
                    _mm512_maskz_loadu_ps(mask, dp.add(i))
                } else {
                    _mm512_setzero_ps()
                };
                for s in group {
                    v = _mm512_add_ps(v, _mm512_maskz_loadu_ps(mask, s.as_ptr().add(i)));
                }
                _mm512_mask_storeu_ps(dp.add(i), mask, v);
            }
            i += rem;
        }
    }
}

/// `out[i] = f32::from(src[i] & 0x7f) / 127.0` on AVX-512 (IEEE-754 bit-exact).
#[target_feature(enable = "avx512f,avx512bw,avx512vl")]
pub(super) fn expand_u7_512(src: &[u8], out: &mut [f32]) {
    let n = src.len();
    let mask7f = _mm512_set1_epi32(0x7f);
    let c127 = _mm512_set1_ps(127.0);
    let sp = src.as_ptr();
    let op = out.as_mut_ptr();
    let mut i = 0;
    while i + 16 <= n {
        // SAFETY: `i + 16 <= n == src.len() == out.len()`. AVX-512F/BW/VL held.
        unsafe {
            let b = _mm_loadu_si128(sp.add(i).cast());
            let iv = _mm512_and_si512(_mm512_cvtepu8_epi32(b), mask7f);
            let fv = _mm512_div_ps(_mm512_cvtepi32_ps(iv), c127);
            _mm512_storeu_ps(op.add(i), fv);
        }
        i += 16;
    }
    if i < n {
        let rem = n - i;
        let mask16 = ((1u32 << rem) - 1) as u16;
        // SAFETY: `mask16` bounds `0..rem` within `src[i..]` and `out[i..]`.
        unsafe {
            let b = _mm_maskz_loadu_epi8(mask16, sp.add(i).cast());
            let iv = _mm512_and_si512(_mm512_cvtepu8_epi32(b), mask7f);
            let fv = _mm512_div_ps(_mm512_cvtepi32_ps(iv), c127);
            _mm512_mask_storeu_ps(op.add(i), mask16, fv);
        }
    }
}

struct RequantConsts {
    vmult: __m512i,
    vhalf: __m512i,
    vshift: __m128i,
    zero64: __m512i,
    c127_64: __m512i,
    check_top: bool,
    top64: __m512i,
    c127_f: __m512,
    one8: __m128i,
}

#[target_feature(enable = "avx512f,avx512bw,avx512vl")]
#[inline]
fn requant_16(a: __m512i, c: &RequantConsts) -> (__m128i, __m512, __m512, __m128i) {
    let a_lo = _mm512_cvtepi32_epi64(_mm512_castsi512_si256(a));
    let a_hi = _mm512_cvtepi32_epi64(_mm512_extracti64x4_epi64::<1>(a));
    let p_lo = _mm512_mul_epi32(a_lo, c.vmult);
    let p_hi = _mm512_mul_epi32(a_hi, c.vmult);
    let r_lo = _mm512_sra_epi64(_mm512_add_epi64(p_lo, c.vhalf), c.vshift);
    let r_hi = _mm512_sra_epi64(_mm512_add_epi64(p_hi, c.vhalf), c.vshift);
    let c_lo = _mm512_min_epi64(_mm512_max_epi64(r_lo, c.zero64), c.c127_64);
    let c_hi = _mm512_min_epi64(_mm512_max_epi64(r_hi, c.zero64), c.c127_64);
    let u_lo = _mm512_cvtepi64_epi32(c_lo);
    let u_hi = _mm512_cvtepi64_epi32(c_hi);
    let u32v = _mm512_inserti64x4::<1>(_mm512_castsi256_si512(u_lo), u_hi);
    let u8v = _mm512_cvtepi32_epi8(u32v);
    let uf = _mm512_cvtepi32_ps(u32v);
    let yv = _mm512_div_ps(uf, c.c127_f);

    let mut k_lo = _mm512_cmpgt_epi64_mask(p_lo, c.zero64);
    let mut k_hi = _mm512_cmpgt_epi64_mask(p_hi, c.zero64);
    if c.check_top {
        k_lo &= _mm512_cmplt_epi64_mask(p_lo, c.top64);
        k_hi &= _mm512_cmplt_epi64_mask(p_hi, c.top64);
    }
    let k = u16::from(k_lo) | (u16::from(k_hi) << 8);
    let mv = _mm_maskz_mov_epi8(k, c.one8);
    (u8v, uf, yv, mv)
}

/// Fused QAT `requant` + clamp mask + `u7 / 127.0` + optional `u7 as f32` output on AVX-512.
///
/// Writes:
/// - `out.out_u8[i] = clamp((acc[i] * mult + 2^(shift - 1)) >> shift, 0, 127) as u8`
/// - `out.y[i] = f32::from(out.out_u8[i]) / 127.0`
/// - `out.mask[i] = 0 < acc[i] * mult < (127 << shift)`
/// - `out.ints[i] = f32::from(out.out_u8[i])` when `out.ints` is `Some`.
#[target_feature(enable = "avx512f,avx512bw,avx512vl")]
pub(super) fn requant_act_512(acc: &[i32], mult: i32, shift: u8, out: RequantOut<'_>) {
    let n = acc.len();
    let check_top = shift <= 56;
    let c = RequantConsts {
        vmult: _mm512_set1_epi64(i64::from(mult)),
        vhalf: _mm512_set1_epi64(1i64 << (shift - 1)),
        vshift: _mm_cvtsi32_si128(i32::from(shift)),
        zero64: _mm512_setzero_si512(),
        c127_64: _mm512_set1_epi64(127),
        check_top,
        top64: _mm512_set1_epi64(if check_top { 127i64 << shift } else { i64::MAX }),
        c127_f: _mm512_set1_ps(127.0),
        one8: _mm_set1_epi8(1),
    };

    let ap = acc.as_ptr();
    let up = out.out_u8.as_mut_ptr();
    let yp = out.y.as_mut_ptr();
    let mp = out.mask.as_mut_ptr().cast::<u8>();
    let ip = out.ints.map(|s| s.as_mut_ptr());

    let mut i = 0;
    while i + 16 <= n {
        // SAFETY: `i + 16 <= n` bounds `acc`, `out_u8`, `y`, `mask`, and `ints`.
        // `mv` comes from `_mm_maskz_mov_epi8(k, one8)` so every byte is `0` or `1`,
        // which are valid `bool` bit patterns.
        unsafe {
            let a = _mm512_loadu_si512(ap.add(i).cast());
            let (u8v, uf, yv, mv) = requant_16(a, &c);
            _mm_storeu_si128(up.add(i).cast(), u8v);
            if let Some(ip) = ip {
                _mm512_storeu_ps(ip.add(i), uf);
            }
            _mm512_storeu_ps(yp.add(i), yv);
            _mm_storeu_si128(mp.add(i).cast(), mv);
        }
        i += 16;
    }
    if i < n {
        let rem = n - i;
        let mask16 = ((1u32 << rem) - 1) as u16;
        // SAFETY: `mask16` bounds `0..rem` within every slice at offset `i`, and
        // `mv` writes strictly `0u8` or `1u8` (valid `bool` bit patterns).
        unsafe {
            let a = _mm512_maskz_loadu_epi32(mask16, ap.add(i));
            let (u8v, uf, yv, mv) = requant_16(a, &c);
            _mm_mask_storeu_epi8(up.add(i).cast(), mask16, u8v);
            if let Some(ip) = ip {
                _mm512_mask_storeu_ps(ip.add(i), mask16, uf);
            }
            _mm512_mask_storeu_ps(yp.add(i), mask16, yv);
            _mm_mask_storeu_epi8(mp.add(i).cast(), mask16, mv);
        }
    }
}

/// Vectorised QAT weight quantisation + dequantisation on AVX-512:
/// `q[i] = (f64::from(src[i]) / scale).round().clamp(-127.0, 127.0) as i8`
/// (exact round-half-away-from-zero) and `deq[i] = (f64::from(q[i]) * scale) as f32`.
#[target_feature(enable = "avx512f,avx512bw,avx512vl")]
pub(super) fn quantize_i8_deq_512(src: &[f32], scale: f64, q_out: &mut [i8], deq_out: &mut [f32]) {
    let n = src.len();
    let vscale = _mm512_set1_pd(scale);
    let sign_bits = _mm512_set1_epi64(i64::MIN);
    let half = _mm512_set1_pd(0.5);
    let one = _mm512_set1_pd(1.0);
    let c127 = _mm512_set1_pd(127.0);

    let sp = src.as_ptr();
    let qp = q_out.as_mut_ptr();
    let dp = deq_out.as_mut_ptr();
    let mut i = 0;
    while i + 8 <= n {
        // SAFETY: `i + 8 <= n == src.len() == q_out.len() == deq_out.len()`.
        unsafe {
            let fv = _mm256_loadu_ps(sp.add(i));
            let dv = _mm512_cvtps_pd(fv);
            let qd = _mm512_div_pd(dv, vscale);
            let qd_i = _mm512_castpd_si512(qd);
            let ax = _mm512_castsi512_pd(_mm512_andnot_si512(sign_bits, qd_i));
            // Round toward zero (floor on non-negative `ax`), then add 1 iff frac >= 0.5.
            let tr = _mm512_roundscale_pd::<0x0B>(ax);
            let frac = _mm512_sub_pd(ax, tr);
            let ge_half = _mm512_cmp_pd_mask::<_CMP_GE_OQ>(frac, half);
            let r_abs = _mm512_min_pd(_mm512_mask_add_pd(tr, ge_half, tr, one), c127);
            let r_signed = _mm512_castsi512_pd(_mm512_or_si512(
                _mm512_castpd_si512(r_abs),
                _mm512_and_si512(qd_i, sign_bits),
            ));
            let iv = _mm512_cvttpd_epi32(r_signed);
            let bv = _mm256_cvtepi32_epi8(iv);
            _mm_storel_epi64(qp.add(i).cast(), bv);
            let deq = _mm512_cvtpd_ps(_mm512_mul_pd(_mm512_cvtepi32_pd(iv), vscale));
            _mm256_storeu_ps(dp.add(i), deq);
        }
        i += 8;
    }
    if i < n {
        crate::f32::spec::quantize_i8_deq(&src[i..], scale, &mut q_out[i..], &mut deq_out[i..]);
    }
}
