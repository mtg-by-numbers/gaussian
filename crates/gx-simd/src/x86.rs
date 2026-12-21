//! The x86-64 kernels: `gemm` and `dot` for AVX2 and AVX-512 VNNI, equal to
//! the scalar specification bit for bit (the crate doc's exactness argument).
//!
//! The only module of the crate that holds `unsafe`, of two kinds, each block
//! with its `// SAFETY:` note: the call from plain code into a
//! `#[target_feature]` function, made only under a [`Level`] of that tier (a
//! `Level` is built only by detection, so the CPU has the instructions), and
//! the raw loads and stores of `std::arch`, each from a reference or a slice
//! whose length bounds every lane it touches.
//!
//! **`gemm`.** Output tiles are walked in column blocks of up to four tiles
//! (64 outputs), outermost, so a block's packed weights stay in L1 while every
//! row block reuses them; rows go in blocks of up to eight. The micro-kernel
//! is generic over its rows `MR` and tiles `NT`, so the accumulators live in
//! registers (16 on AVX-512, 8 on AVX2) and a remainder of rows or tiles takes
//! a smaller kernel instead of a scalar tail; a partial last tile is a masked
//! load and store. AVX-512 VNNI: per 4 inputs, `NT` aligned loads, `MR`
//! broadcasts, `MR * NT` `vpdpbusd` (64 multiply-adds each). AVX2: each tile
//! is two 8-lane halves, `vpmaddubsw` then `vpmaddwd` by ones then `vpaddd`
//! (32 multiply-adds); a pair of products is at most 32,512 in size, so the
//! 16-bit step never saturates.

mod elem;
mod f32;
mod f32_elem;

pub(crate) use elem::{attn_qk_scores, attn_wv_u8, layernorm_u7, pool_max};

use core::arch::x86_64::*;

use crate::{Block, Dims, Level, TILE, Tier, scalar};

/// `gemm` at `level`; the caller checked every length and bound.
pub(crate) fn gemm(level: Level, x: &[u8], w: &[Block], bias: &[i32], d: Dims, out: &mut [i32]) {
    if d.k == 0 || d.n == 0 || d.m == 0 {
        return scalar::gemm(x, w, bias, d, out);
    }
    match level.tier() {
        Tier::Scalar => scalar::gemm(x, w, bias, d, out),
        // SAFETY: a Level of tier Avx2 comes only from detection (or a cap of
        // it), which saw AVX2 on this CPU.
        Tier::Avx2 => unsafe { gemm2(x, w, bias, d, out) },
        // SAFETY: a Level of tier Avx512Vnni comes only from detection, which
        // saw AVX-512 F, BW, VL and VNNI on this CPU.
        Tier::Avx512Vnni => unsafe { gemm512(x, w, bias, d, out) },
    }
}

/// The `or` of every byte of `x`, vectorised at `level`.
pub(crate) fn or_bytes(level: Level, x: &[u8]) -> u8 {
    match level.tier() {
        Tier::Scalar => scalar::or_bytes(x),
        // SAFETY: as in `gemm`: the Level's tier was detected on this CPU.
        Tier::Avx2 => unsafe { or2(x) },
        // SAFETY: as in `gemm`: the Level's tier was detected on this CPU.
        Tier::Avx512Vnni => unsafe { or512(x) },
    }
}

#[target_feature(enable = "avx2")]
fn or2(x: &[u8]) -> u8 {
    scalar::or_bytes(x)
}

#[target_feature(enable = "avx512f,avx512bw")]
fn or512(x: &[u8]) -> u8 {
    scalar::or_bytes(x)
}

/// `dot` at `level`; the caller checked the lengths and the bound.
pub(crate) fn dot(level: Level, a: &[u8], w: &[i8]) -> i32 {
    match level.tier() {
        Tier::Scalar => scalar::dot(a, w),
        // SAFETY: as in `gemm`: the Level's tier was detected on this CPU.
        Tier::Avx2 => unsafe { dot2(a, w) },
        // SAFETY: as in `gemm`: the Level's tier was detected on this CPU.
        Tier::Avx512Vnni => unsafe { dot512(a, w) },
    }
}

/// Calls `$f::<MR, NT>` for the runtime `$mr` (1 to 8) and `$nt` (1 to 4, or
/// 1 to 8 for up to two rows); any other shape is a bug, never a silent fallthrough.
macro_rules! by_nt {
    ($f:ident, $m:literal, $nt:expr, ($($a:expr),*)) => {
        match $nt {
            1 => $f::<$m, 1>($($a),*),
            2 => $f::<$m, 2>($($a),*),
            3 => $f::<$m, 3>($($a),*),
            4 => $f::<$m, 4>($($a),*),
            t => unreachable!("{t} tiles: more than two rows take 1 to 4"),
        }
    };
}
/// One or two rows take up to 8 tiles in one pass (up to 16 accumulators on AVX-512).
macro_rules! by_nt_wide {
    ($f:ident, $m:literal, $nt:expr, ($($a:expr),*)) => {
        match $nt {
            1 => $f::<$m, 1>($($a),*),
            2 => $f::<$m, 2>($($a),*),
            3 => $f::<$m, 3>($($a),*),
            4 => $f::<$m, 4>($($a),*),
            5 => $f::<$m, 5>($($a),*),
            6 => $f::<$m, 6>($($a),*),
            7 => $f::<$m, 7>($($a),*),
            8 => $f::<$m, 8>($($a),*),
            t => unreachable!("{t} tiles: up to two rows take 1 to 8"),
        }
    };
}
macro_rules! by_shape {
    ($f:ident, $mr:expr, $nt:expr, $a:tt) => {
        match $mr {
            1 => by_nt_wide!($f, 1, $nt, $a),
            2 => by_nt_wide!($f, 2, $nt, $a),
            3 => by_nt!($f, 3, $nt, $a),
            4 => by_nt!($f, 4, $nt, $a),
            5 => by_nt!($f, 5, $nt, $a),
            6 => by_nt!($f, 6, $nt, $a),
            7 => by_nt!($f, 7, $nt, $a),
            8 => by_nt!($f, 8, $nt, $a),
            r => unreachable!("{r} rows: a block takes 1 to 8"),
        }
    };
}

/// The blocking both levels share: column blocks of up to 4 tiles outermost
/// (`wide` tiles, at most 8, for up to two rows), then row blocks of up to
/// `acc / tn` rows (`tn` rounded up to a power of two; at most 8 rows).
macro_rules! drive {
    ($f:ident, $acc:expr, $wide:expr, $x:expr, $w:expr, $bias:expr, $d:expr, $out:expr) => {{
        let nt = $d.n.div_ceil(TILE);
        let mut t0 = 0;
        while t0 < nt {
            let tn = (nt - t0).min(if $d.m <= 2 { $wide } else { 4 });
            // `acc / tn` without a divide (tn is 1 to 8).
            let most = ($acc >> (tn > 1) as u32 >> (tn > 2) as u32 >> (tn > 4) as u32).clamp(1, 8);
            let mut r0 = 0;
            while r0 < $d.m {
                let mr = ($d.m - r0).min(most);
                by_shape!($f, mr, tn, ($x, $w, $bias, $d, r0, t0, &mut *$out));
                r0 += mr;
            }
            t0 += tn;
        }
    }};
}

/// The rows `r0..r0 + MR` of `x`, each as `k / 4` groups of four.
#[inline(always)]
fn rows<const MR: usize>(x: &[u8], k: usize, r0: usize) -> [&[[u8; 4]]; MR] {
    let mut xs: [&[[u8; 4]]; MR] = [&[]; MR];
    for (r, s) in xs.iter_mut().enumerate() {
        *s = &x[(r0 + r) * k..][..k].as_chunks::<4>().0[..k / 4];
    }
    xs
}

/// The tiles `t0..t0 + NT` of the packed weights.
#[inline(always)]
fn tiles<const NT: usize>(w: &[Block], groups: usize, t0: usize) -> [&[Block]; NT] {
    let mut ws: [&[Block]; NT] = [&[]; NT];
    for (t, s) in ws.iter_mut().enumerate() {
        *s = &w[(t0 + t) * groups..][..groups];
    }
    ws
}

/// The output columns of tile `t`: `16t` to `16t + 16`, cut at `n`.
#[inline(always)]
fn cols(t: usize, n: usize) -> core::ops::Range<usize> {
    t * TILE..((t + 1) * TILE).min(n)
}

#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx512vnni")]
fn gemm512(x: &[u8], w: &[Block], bias: &[i32], d: Dims, out: &mut [i32]) {
    drive!(mk512, 16, 8, x, w, bias, d, out);
}

/// One AVX-512 micro-kernel: `MR` rows by `NT` tiles, `MR * NT` accumulators.
/// Never inlined: inlined, the setup of all 64 shapes was hoisted into every
/// call (about 600 instructions a call).
#[inline(never)]
#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx512vnni")]
fn mk512<const MR: usize, const NT: usize>(
    x: &[u8],
    w: &[Block],
    bias: &[i32],
    d: Dims,
    r0: usize,
    t0: usize,
    out: &mut [i32],
) {
    let groups = d.k / 4;
    let xs = rows::<MR>(x, d.k, r0);
    let ws = tiles::<NT>(w, groups, t0);
    let mut acc = [[_mm512_setzero_si512(); NT]; MR];
    for t in 0..NT {
        let b = load_i32x16(&bias[cols(t0 + t, d.n)]);
        for ar in acc.iter_mut() {
            ar[t] = b;
        }
    }
    // `vpdpbusd` adds into its accumulator, a 4 to 5-cycle chain at 2 a cycle:
    // fewer than 8 accumulator tiles split `k` over `u` sets, summed at the end.
    let u = (8 / (MR * NT)).clamp(1, 4);
    let mut more = [[[_mm512_setzero_si512(); NT]; MR]; 3];
    let step = |acc: &mut [[__m512i; NT]; MR], i: usize| {
        let mut wv = [_mm512_setzero_si512(); NT];
        for (v, wt) in wv.iter_mut().zip(&ws) {
            *v = load_block(&wt[i]);
        }
        for (ar, xr) in acc.iter_mut().zip(&xs) {
            let a = _mm512_set1_epi32(i32::from_le_bytes(xr[i]));
            for (s, v) in ar.iter_mut().zip(&wv) {
                *s = _mm512_dpbusd_epi32(*s, a, *v);
            }
        }
    };
    let mut i = 0;
    while i + u <= groups {
        step(&mut acc, i);
        for (j, set) in more.iter_mut().enumerate().take(u - 1) {
            step(set, i + 1 + j);
        }
        i += u;
    }
    for i in i..groups {
        step(&mut acc, i);
    }
    for set in more.iter().take(u - 1) {
        for (ar, mr) in acc.iter_mut().zip(set) {
            for (s, m) in ar.iter_mut().zip(mr) {
                *s = _mm512_add_epi32(*s, *m);
            }
        }
    }
    for (r, ar) in acc.iter().enumerate() {
        let row = &mut out[(r0 + r) * d.n..][..d.n];
        for (t, s) in ar.iter().enumerate() {
            store_i32x16(&mut row[cols(t0 + t, d.n)], *s);
        }
    }
}

#[target_feature(enable = "avx512f")]
fn load_block(b: &Block) -> __m512i {
    // SAFETY: `b` is 64 readable bytes aligned to 64 (`Block` is
    // `repr(align(64))`); the caller holds an AVX-512 level.
    unsafe { _mm512_load_si512(b.0.as_ptr().cast()) }
}

/// Up to 16 `i32`s, the lanes past `s.len()` zero.
#[target_feature(enable = "avx512f")]
fn load_i32x16(s: &[i32]) -> __m512i {
    let k = u32::MAX
        .checked_shr(32 - s.len().min(16) as u32)
        .unwrap_or(0) as u16;
    // SAFETY: the mask enables lanes below `s.len()` only, each inside `s`;
    // masked-off lanes are not read. The caller holds an AVX-512 level.
    unsafe { _mm512_maskz_loadu_epi32(k, s.as_ptr()) }
}

/// The first `s.len()` (at most 16) lanes of `v` into `s`.
#[target_feature(enable = "avx512f")]
fn store_i32x16(s: &mut [i32], v: __m512i) {
    let k = u32::MAX
        .checked_shr(32 - s.len().min(16) as u32)
        .unwrap_or(0) as u16;
    // SAFETY: the mask enables lanes below `s.len()` only, each inside `s`;
    // masked-off lanes are not written. The caller holds an AVX-512 level.
    unsafe { _mm512_mask_storeu_epi32(s.as_mut_ptr(), k, v) }
}

#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx512vnni")]
fn dot512(a: &[u8], w: &[i8]) -> i32 {
    let (ac, at) = a.as_chunks::<64>();
    let (wc, wt) = w.as_chunks::<64>();
    let mut acc = [_mm512_setzero_si512(); 4];
    let ((aq, ar), (wq, wr)) = (ac.as_chunks::<4>(), wc.as_chunks::<4>());
    for (a4, w4) in aq.iter().zip(wq) {
        for ((s, a), w) in acc.iter_mut().zip(a4).zip(w4) {
            *s = _mm512_dpbusd_epi32(*s, load_u8x64(a), load_i8x64(w));
        }
    }
    for ((s, a), w) in acc.iter_mut().zip(ar).zip(wr) {
        *s = _mm512_dpbusd_epi32(*s, load_u8x64(a), load_i8x64(w));
    }
    let k = u64::MAX.checked_shr(64 - at.len() as u32).unwrap_or(0);
    // SAFETY: the mask enables bytes below `at.len()` (= `wt.len()`) only,
    // each inside its slice; masked-off bytes are not read. AVX-512 BW held.
    let (ta, tw) = unsafe {
        (
            _mm512_maskz_loadu_epi8(k, at.as_ptr().cast()),
            _mm512_maskz_loadu_epi8(k, wt.as_ptr()),
        )
    };
    acc[0] = _mm512_dpbusd_epi32(acc[0], ta, tw);
    let s = _mm512_add_epi32(
        _mm512_add_epi32(acc[0], acc[1]),
        _mm512_add_epi32(acc[2], acc[3]),
    );
    _mm512_reduce_add_epi32(s)
}

#[target_feature(enable = "avx512f")]
fn load_u8x64(p: &[u8; 64]) -> __m512i {
    // SAFETY: `p` is 64 readable bytes; the caller holds an AVX-512 level.
    unsafe { _mm512_loadu_si512(p.as_ptr().cast()) }
}

#[target_feature(enable = "avx512f")]
fn load_i8x64(p: &[i8; 64]) -> __m512i {
    // SAFETY: `p` is 64 readable bytes; the caller holds an AVX-512 level.
    unsafe { _mm512_loadu_si512(p.as_ptr().cast()) }
}

#[target_feature(enable = "avx2")]
fn gemm2(x: &[u8], w: &[Block], bias: &[i32], d: Dims, out: &mut [i32]) {
    drive!(mk2, 4, 4, x, w, bias, d, out);
}

/// One AVX2 micro-kernel: `MR` rows by `NT` tiles of two 8-lane halves.
/// Never inlined, as `mk512`.
#[inline(never)]
#[target_feature(enable = "avx2")]
fn mk2<const MR: usize, const NT: usize>(
    x: &[u8],
    w: &[Block],
    bias: &[i32],
    d: Dims,
    r0: usize,
    t0: usize,
    out: &mut [i32],
) {
    let groups = d.k / 4;
    let xs = rows::<MR>(x, d.k, r0);
    let ws = tiles::<NT>(w, groups, t0);
    let ones = _mm256_set1_epi16(1);
    let mut acc = [[[_mm256_setzero_si256(); 2]; NT]; MR];
    for t in 0..NT {
        let b = load_i32x16_2(&bias[cols(t0 + t, d.n)]);
        for ar in acc.iter_mut() {
            ar[t] = b;
        }
    }
    for i in 0..groups {
        let mut wv = [[_mm256_setzero_si256(); 2]; NT];
        for (v, wt) in wv.iter_mut().zip(&ws) {
            *v = load_block2(&wt[i]);
        }
        for (ar, xr) in acc.iter_mut().zip(&xs) {
            let a = _mm256_set1_epi32(i32::from_le_bytes(xr[i]));
            for (s, v) in ar.iter_mut().zip(&wv) {
                for h in 0..2 {
                    let p = _mm256_madd_epi16(_mm256_maddubs_epi16(a, v[h]), ones);
                    s[h] = _mm256_add_epi32(s[h], p);
                }
            }
        }
    }
    for (r, ar) in acc.iter().enumerate() {
        let row = &mut out[(r0 + r) * d.n..][..d.n];
        for (t, s) in ar.iter().enumerate() {
            store_i32x16_2(&mut row[cols(t0 + t, d.n)], *s);
        }
    }
}

#[target_feature(enable = "avx2")]
fn load_block2(b: &Block) -> [__m256i; 2] {
    let p = b.0.as_ptr().cast::<__m256i>();
    // SAFETY: `b` is 64 readable bytes aligned to 64, so both 32-byte halves
    // are readable and 32-aligned; the caller holds an AVX2 level.
    unsafe { [_mm256_load_si256(p), _mm256_load_si256(p.add(1))] }
}

/// The lanes `0..n` of a half: -1 below `n`, else 0.
#[target_feature(enable = "avx2")]
fn mask8(n: usize) -> __m256i {
    _mm256_cmpgt_epi32(
        _mm256_set1_epi32(n.min(8) as i32),
        _mm256_setr_epi32(0, 1, 2, 3, 4, 5, 6, 7),
    )
}

/// Up to 16 `i32`s as two halves, the lanes past `s.len()` zero.
#[target_feature(enable = "avx2")]
fn load_i32x16_2(s: &[i32]) -> [__m256i; 2] {
    let lo = mask8(s.len());
    // SAFETY: `lo` enables lanes below `s.len().min(8)`, each inside `s`;
    // masked-off lanes are not read. The caller holds an AVX2 level.
    let v0 = unsafe { _mm256_maskload_epi32(s.as_ptr(), lo) };
    let v1 = if s.len() > 8 {
        let hi = mask8(s.len() - 8);
        // SAFETY: `s.len() > 8`, so `s.as_ptr().add(8)` is in bounds and `hi`
        // enables lanes `0..(s.len() - 8).min(8)` only, each inside `s`.
        unsafe { _mm256_maskload_epi32(s.as_ptr().add(8), hi) }
    } else {
        _mm256_setzero_si256()
    };
    [v0, v1]
}

/// The first `s.len()` (at most 16) lanes of the two halves into `s`.
#[target_feature(enable = "avx2")]
fn store_i32x16_2(s: &mut [i32], v: [__m256i; 2]) {
    let lo = mask8(s.len());
    let p = s.as_mut_ptr();
    // SAFETY: `lo` enables lanes below `s.len().min(8)`, each inside `s`;
    // masked-off lanes are not written. The caller holds AVX2.
    unsafe { _mm256_maskstore_epi32(p, lo, v[0]) };
    if s.len() > 8 {
        let hi = mask8(s.len() - 8);
        // SAFETY: `s.len() > 8`, so `p.add(8)` is in bounds and `hi` enables
        // lanes `0..(s.len() - 8).min(8)` only, each inside `s`.
        unsafe { _mm256_maskstore_epi32(p.add(8), hi, v[1]) };
    }
}

#[target_feature(enable = "avx2")]
fn dot2(a: &[u8], w: &[i8]) -> i32 {
    let (ac, at) = a.as_chunks::<32>();
    let (wc, wt) = w.as_chunks::<32>();
    let ones = _mm256_set1_epi16(1);
    let mut acc = [_mm256_setzero_si256(); 4];
    let ((aq, ar), (wq, wr)) = (ac.as_chunks::<4>(), wc.as_chunks::<4>());
    let step = |s: __m256i, a: &[u8; 32], w: &[i8; 32]| {
        // SAFETY: `a` and `w` are 32 readable bytes each; AVX2 held.
        let (va, vw) = unsafe {
            (
                _mm256_loadu_si256(a.as_ptr().cast()),
                _mm256_loadu_si256(w.as_ptr().cast()),
            )
        };
        _mm256_add_epi32(s, _mm256_madd_epi16(_mm256_maddubs_epi16(va, vw), ones))
    };
    for (a4, w4) in aq.iter().zip(wq) {
        for ((s, a), w) in acc.iter_mut().zip(a4).zip(w4) {
            *s = step(*s, a, w);
        }
    }
    for ((s, a), w) in acc.iter_mut().zip(ar).zip(wr) {
        *s = step(*s, a, w);
    }
    let (mut ta, mut tw) = ([0u8; 32], [0i8; 32]);
    ta[..at.len()].copy_from_slice(at);
    tw[..wt.len()].copy_from_slice(wt);
    acc[0] = step(acc[0], &ta, &tw);
    let s = _mm256_add_epi32(
        _mm256_add_epi32(acc[0], acc[1]),
        _mm256_add_epi32(acc[2], acc[3]),
    );
    let s = _mm_add_epi32(_mm256_castsi256_si128(s), _mm256_extracti128_si256::<1>(s));
    let s = _mm_add_epi32(s, _mm_shuffle_epi32::<0b0100_1110>(s));
    let s = _mm_add_epi32(s, _mm_shuffle_epi32::<0b1011_0001>(s));
    _mm_cvtsi128_si32(s)
}

/// The `f32` kernels at each tier: the specification (`crate::f32::spec`)
/// compiled inside a `#[target_feature]` function, so the compiler vectorises
/// the same source across lanes for AVX2 or AVX-512 and the bits are the
/// scalar bits (no fusion, no reassociation; `crate::f32`).
macro_rules! f32_tiers {
    ($($f:ident($($a:ident: $t:ty),*) $(-> $r:ty)?;)*) => {
        pub(crate) mod f32k {
            use super::f32 as x86_f32;
            use super::f32_elem as x86_elem;
            use crate::f32::{AdamCfg, RequantOut, spec};
            use crate::{Dims, Level, Tier};

            pub(crate) fn gemm(
                level: Level,
                x: &[f32],
                w: &[f32],
                bias: Option<&[f32]>,
                d: Dims,
                out: &mut [f32],
            ) {
                #[target_feature(enable = "avx2")]
                fn avx2(x: &[f32], w: &[f32], bias: Option<&[f32]>, d: Dims, out: &mut [f32]) {
                    spec::gemm(x, w, bias, d, out);
                }
                match level.tier() {
                    Tier::Scalar => spec::gemm(x, w, bias, d, out),
                    // SAFETY: the Level's tier was detected on this CPU.
                    Tier::Avx2 => unsafe { avx2(x, w, bias, d, out) },
                    // SAFETY: the Level's tier was detected on this CPU (AVX-512F/VL).
                    Tier::Avx512Vnni => unsafe { x86_f32::gemm512(x, w, bias, d, out) },
                }
            }

            pub(crate) fn gemm_nn(level: Level, a: &[f32], b: &[f32], d: Dims, out: &mut [f32]) {
                #[target_feature(enable = "avx2")]
                fn avx2(a: &[f32], b: &[f32], d: Dims, out: &mut [f32]) {
                    spec::gemm_nn(a, b, d, out);
                }
                match level.tier() {
                    Tier::Scalar => spec::gemm_nn(a, b, d, out),
                    // SAFETY: the Level's tier was detected on this CPU.
                    Tier::Avx2 => unsafe { avx2(a, b, d, out) },
                    // SAFETY: the Level's tier was detected on this CPU (AVX-512F).
                    Tier::Avx512Vnni => unsafe { x86_f32::gemm_nn512(a, b, d, out) },
                }
            }

            pub(crate) fn gemm_nn_set(
                level: Level,
                a: &[f32],
                b: &[f32],
                d: Dims,
                out: &mut [f32],
            ) {
                #[target_feature(enable = "avx2")]
                fn avx2(a: &[f32], b: &[f32], d: Dims, out: &mut [f32]) {
                    spec::gemm_nn_set(a, b, d, out);
                }
                match level.tier() {
                    Tier::Scalar => spec::gemm_nn_set(a, b, d, out),
                    // SAFETY: the Level's tier was detected on this CPU.
                    Tier::Avx2 => unsafe { avx2(a, b, d, out) },
                    // SAFETY: the Level's tier was detected on this CPU (AVX-512F).
                    Tier::Avx512Vnni => unsafe { x86_f32::gemm_nn_set512(a, b, d, out) },
                }
            }

            pub(crate) fn gemm_tn(level: Level, a: &[f32], b: &[f32], d: Dims, out: &mut [f32]) {
                #[target_feature(enable = "avx2")]
                fn avx2(a: &[f32], b: &[f32], d: Dims, out: &mut [f32]) {
                    spec::gemm_tn(a, b, d, out);
                }
                match level.tier() {
                    Tier::Scalar => spec::gemm_tn(a, b, d, out),
                    // SAFETY: the Level's tier was detected on this CPU.
                    Tier::Avx2 => unsafe { avx2(a, b, d, out) },
                    // SAFETY: the Level's tier was detected on this CPU (AVX-512F).
                    Tier::Avx512Vnni => unsafe { x86_f32::gemm_tn512(a, b, d, out) },
                }
            }

            pub(crate) fn gemm_tn_set(
                level: Level,
                a: &[f32],
                b: &[f32],
                d: Dims,
                out: &mut [f32],
            ) {
                #[target_feature(enable = "avx2")]
                fn avx2(a: &[f32], b: &[f32], d: Dims, out: &mut [f32]) {
                    spec::gemm_tn_set(a, b, d, out);
                }
                match level.tier() {
                    Tier::Scalar => spec::gemm_tn_set(a, b, d, out),
                    // SAFETY: the Level's tier was detected on this CPU.
                    Tier::Avx2 => unsafe { avx2(a, b, d, out) },
                    // SAFETY: the Level's tier was detected on this CPU (AVX-512F).
                    Tier::Avx512Vnni => unsafe { x86_f32::gemm_tn_set512(a, b, d, out) },
                }
            }

            pub(crate) fn sum_slices(
                level: Level,
                dst: &mut [f32],
                srcs: &[&[f32]],
                accum: bool,
            ) {
                #[target_feature(enable = "avx2")]
                fn avx2(dst: &mut [f32], srcs: &[&[f32]], accum: bool) {
                    spec::sum_slices(dst, srcs, accum);
                }
                match level.tier() {
                    Tier::Scalar => spec::sum_slices(dst, srcs, accum),
                    // SAFETY: the Level's tier was detected on this CPU.
                    Tier::Avx2 => unsafe { avx2(dst, srcs, accum) },
                    // SAFETY: the Level's tier was detected on this CPU (AVX-512F).
                    Tier::Avx512Vnni => unsafe { x86_elem::sum_slices512(dst, srcs, accum) },
                }
            }

            pub(crate) fn to_u7(level: Level, x: &[f32], out: &mut [u8]) {
                match level.tier() {
                    Tier::Scalar => spec::to_u7(x, out),
                    // SAFETY: the Level's tier was detected on this CPU.
                    Tier::Avx2 => unsafe { x86_f32::to_u7_2(x, out) },
                    // SAFETY: the Level's tier was detected on this CPU (AVX-512F/BW/VL).
                    Tier::Avx512Vnni => unsafe { x86_f32::to_u7_512(x, out) },
                }
            }

            pub(crate) fn to_u7_f32(level: Level, x: &[f32], out: &mut [f32]) {
                #[target_feature(enable = "avx2")]
                fn avx2(x: &[f32], out: &mut [f32]) {
                    spec::to_u7_f32(x, out);
                }
                match level.tier() {
                    Tier::Scalar => spec::to_u7_f32(x, out),
                    // SAFETY: the Level's tier was detected on this CPU.
                    Tier::Avx2 => unsafe { avx2(x, out) },
                    // SAFETY: the Level's tier was detected on this CPU (AVX-512F).
                    Tier::Avx512Vnni => unsafe { x86_f32::to_u7_f32_512(x, out) },
                }
            }

            pub(crate) fn expand_u7(level: Level, src: &[u8], out: &mut [f32]) {
                #[target_feature(enable = "avx2")]
                fn avx2(src: &[u8], out: &mut [f32]) {
                    spec::expand_u7(src, out);
                }
                match level.tier() {
                    Tier::Scalar => spec::expand_u7(src, out),
                    // SAFETY: the Level's tier was detected on this CPU.
                    Tier::Avx2 => unsafe { avx2(src, out) },
                    // SAFETY: the Level's tier was detected on this CPU (AVX-512F/BW/VL).
                    Tier::Avx512Vnni => unsafe { x86_elem::expand_u7_512(src, out) },
                }
            }

            pub(crate) fn requant_act(
                level: Level,
                acc: &[i32],
                mult: i32,
                shift: u8,
                out: RequantOut<'_>,
            ) {
                #[target_feature(enable = "avx2")]
                fn avx2(acc: &[i32], mult: i32, shift: u8, out: RequantOut<'_>) {
                    spec::requant_act(acc, mult, shift, out);
                }
                match level.tier() {
                    Tier::Scalar => spec::requant_act(acc, mult, shift, out),
                    // SAFETY: the Level's tier was detected on this CPU.
                    Tier::Avx2 => unsafe { avx2(acc, mult, shift, out) },
                    // SAFETY: the Level's tier was detected on this CPU (AVX-512F/BW/VL).
                    Tier::Avx512Vnni => unsafe {
                        x86_elem::requant_act_512(acc, mult, shift, out)
                    },
                }
            }

            pub(crate) fn quantize_i8_deq(
                level: Level,
                src: &[f32],
                scale: f64,
                q_out: &mut [i8],
                deq_out: &mut [f32],
            ) {
                #[target_feature(enable = "avx2")]
                fn avx2(src: &[f32], scale: f64, q_out: &mut [i8], deq_out: &mut [f32]) {
                    spec::quantize_i8_deq(src, scale, q_out, deq_out);
                }
                match level.tier() {
                    Tier::Scalar => spec::quantize_i8_deq(src, scale, q_out, deq_out),
                    // SAFETY: the Level's tier was detected on this CPU.
                    Tier::Avx2 => unsafe { avx2(src, scale, q_out, deq_out) },
                    // SAFETY: the Level's tier was detected on this CPU (AVX-512F/BW/VL).
                    Tier::Avx512Vnni => unsafe {
                        x86_elem::quantize_i8_deq_512(src, scale, q_out, deq_out)
                    },
                }
            }

            $(
                pub(crate) fn $f(level: Level, $($a: $t),*) $(-> $r)? {
                    #[target_feature(enable = "avx2")]
                    fn avx2($($a: $t),*) $(-> $r)? {
                        spec::$f($($a),*)
                    }
                    #[target_feature(enable = "avx512f")]
                    fn avx512($($a: $t),*) $(-> $r)? {
                        spec::$f($($a),*)
                    }
                    match level.tier() {
                        Tier::Scalar => spec::$f($($a),*),
                        // SAFETY: as in `gemm`: the Level's tier was detected
                        // on this CPU.
                        Tier::Avx2 => unsafe { avx2($($a),*) },
                        // SAFETY: as in `gemm`: the Level's tier was detected
                        // on this CPU (AVX-512 F with BW, VL and VNNI).
                        Tier::Avx512Vnni => unsafe { avx512($($a),*) },
                    }
                }
            )*
        }
    };
}

f32_tiers! {
    dot(a: &[f32], b: &[f32]) -> f32;
    sum(x: &[f32]) -> f32;
    axpy(a: f32, x: &[f32], y: &mut [f32]);
    scale(a: f32, x: &mut [f32]);
    sum_rows(x: &[f32], width: usize, out: &mut [f32]);
    clamp(x: &[f32], lo: f32, hi: f32, out: &mut [f32], mask: &mut [bool]);
    gate(dy: &[f32], mask: &[bool], out: &mut [f32]);
    exp_all(x: &[f32], out: &mut [f32]);
    ln_all(x: &[f32], out: &mut [f32]);
    adam_step(p: &mut [f32], g: &[f32], m: &mut [f32], v: &mut [f32], cfg: AdamCfg);
}

/// The element-wise kernels at each tier: the scalar specification compiled
/// inside a `#[target_feature]` function, so the compiler vectorises the same
/// integer source and every level gives the scalar bits.
macro_rules! elem_tiers {
    ($($f:ident($($a:ident: $t:ty),*);)*) => {
        $(
            pub(crate) fn $f(level: Level, $($a: $t),*) {
                #[target_feature(enable = "avx2")]
                fn avx2($($a: $t),*) {
                    scalar::$f($($a),*);
                }
                #[target_feature(enable = "avx512f,avx512bw,avx512vl")]
                fn avx512($($a: $t),*) {
                    scalar::$f($($a),*);
                }
                match level.tier() {
                    Tier::Scalar => scalar::$f($($a),*),
                    // SAFETY: as in `gemm`: the Level's tier was detected on
                    // this CPU.
                    Tier::Avx2 => unsafe { avx2($($a),*) },
                    // SAFETY: as in `gemm`: the Level's tier was detected on
                    // this CPU (AVX-512 F with BW, VL and VNNI).
                    Tier::Avx512Vnni => unsafe { avx512($($a),*) },
                }
            }
        )*
    };
}

elem_tiers! {
    requant(acc: &[i32], mult: i32, shift: u8, out: &mut [u8]);
    requant_i8(acc: &[i32], mult: i32, shift: u8, out: &mut [i8]);
    narrow(x: &[i32], shift: u8, out: &mut [u8]);
    pool_sum(x: &[u8], width: usize, group: &[u8], out: &mut [i32]);
    add_row(w: &[i8], mult: i32, out: &mut [i32]);
}
