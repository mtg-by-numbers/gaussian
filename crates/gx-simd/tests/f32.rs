//! The `f32` kernels: every level returns the bits of a naive restatement of
//! the canonical order (16 lanes, the fold, strided sums in index order) on
//! seeded cases; each result is within its stated bound of the `f64` value;
//! `exp` and `ln` within 1 ulp over a sweep of their domains and exact at the
//! edges; masks, NaN and each refusal as documented.

gx_alloc::install!();

use gx_simd::f32::{
    self as k, axpy, clamp, dot, finite, gate, gemm, gemm_nn, gemm_tn, relu, scale, sum, sum_rows,
};
use gx_simd::{Dims, Level, ShapeError};

const U: f64 = 1.0 / (1u64 << 24) as f64;

/// splitmix64.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    /// Mostly `[-1, 1)` at a random scale `2^-12..2^12`; sometimes a signed
    /// zero or a subnormal. Never infinite or NaN.
    fn val(&mut self) -> f32 {
        let z = self.next();
        let m = (z >> 40) as f32 / (1u32 << 23) as f32 - 1.0;
        match z % 64 {
            0 => 0.0,
            1 => -0.0,
            2 => m * f32::MIN_POSITIVE / 64.0,
            _ => m * f32::from_bits(((115 + (z >> 8) % 25) as u32) << 23),
        }
    }
    fn vals(&mut self, n: usize) -> Vec<f32> {
        (0..n).map(|_| self.val()).collect()
    }
}

fn levels() -> Vec<Level> {
    Level::detect().available().collect()
}

fn err<T>(what: &'static str, want: usize, got: usize) -> Result<T, ShapeError> {
    Err(ShapeError::Len { what, want, got })
}

fn bits(x: &[f32]) -> Vec<u32> {
    x.iter().map(|v| v.to_bits()).collect()
}

/// The specification restated as plainly as possible.
fn ref_dot(a: &[f32], b: &[f32]) -> f32 {
    let mut l = [0.0f32; 16];
    for i in 0..a.len() {
        l[i % 16] += a[i] * b[i];
    }
    for w in [8, 4, 2, 1] {
        for j in 0..w {
            l[j] += l[j + w];
        }
    }
    l[0]
}

/// `g(L) * size`, the bound on a sum of `L` roundings, plus half of `2^-149`
/// a rounding for a product that falls below the normals.
fn within(got: f32, exact: f64, rounds: usize, size: f64, what: &str) {
    let l = rounds as f64 * U;
    let tol = l / (1.0 - l) * size + rounds as f64 * 2f64.powi(-150);
    let err = (f64::from(got) - exact).abs();
    assert!(
        err <= tol,
        "{what}: {got} vs {exact}, error {err:e} over {tol:e}"
    );
}

#[test]
fn dot_and_sum_equal_the_order_and_the_bound() {
    let mut r = Rng(0xf32_0001);
    for case in 0..400 {
        let n = if case < 40 { case } else { r.below(3_000) };
        let (a, b) = (r.vals(n), r.vals(n));
        let want = ref_dot(&a, &b);
        let ones = vec![1.0f32; n];
        let exact: f64 = a
            .iter()
            .zip(&b)
            .map(|(x, y)| f64::from(*x) * f64::from(*y))
            .sum();
        let size: f64 = a
            .iter()
            .zip(&b)
            .map(|(x, y)| (f64::from(*x) * f64::from(*y)).abs())
            .sum();
        within(want, exact, n.div_ceil(16) + 5, size, "dot");
        for l in levels() {
            assert_eq!(
                dot(l, &a, &b).unwrap().to_bits(),
                want.to_bits(),
                "dot n={n} at {}",
                l.name()
            );
            let s = ref_dot(&a, &ones);
            assert_eq!(
                sum(l, &a).to_bits(),
                s.to_bits(),
                "sum n={n} at {}",
                l.name()
            );
        }
    }
}

#[test]
fn gemm_equals_dots_plus_bias() {
    let mut r = Rng(0xf32_0002);
    for case in 0..150 {
        let d = Dims {
            m: 1 + r.below(9),
            k: if case < 20 { case } else { r.below(300) },
            n: r.below(40),
        };
        let (x, w, b) = (r.vals(d.m * d.k), r.vals(d.n * d.k), r.vals(d.n));
        let bias = (case % 3 != 0).then_some(&b[..]);
        let mut want = vec![0.0f32; d.m * d.n];
        for i in 0..d.m {
            for j in 0..d.n {
                let (xr, wr) = (&x[i * d.k..][..d.k], &w[j * d.k..][..d.k]);
                let v = ref_dot(xr, wr);
                want[i * d.n + j] = bias.map_or(v, |b| v + b[j]);
                let exact: f64 = xr
                    .iter()
                    .zip(wr)
                    .map(|(p, q)| f64::from(*p) * f64::from(*q))
                    .sum();
                let size: f64 = xr
                    .iter()
                    .zip(wr)
                    .map(|(p, q)| (f64::from(*p) * f64::from(*q)).abs())
                    .sum();
                let bj = bias.map_or(0.0, |b| f64::from(b[j]));
                within(
                    want[i * d.n + j],
                    exact + bj,
                    d.k.div_ceil(16) + 6,
                    size + bj.abs(),
                    "gemm",
                );
            }
        }
        for l in levels() {
            let mut out = vec![f32::NAN; d.m * d.n];
            gemm(l, &x, &w, bias, d, &mut out).unwrap();
            assert_eq!(bits(&out), bits(&want), "gemm {d:?} at {}", l.name());
        }
    }
}

/// `out[i][c] += a(i, t) * b[t][c]` for `t` in order, the naive way.
fn ref_strided(a: impl Fn(usize, usize) -> f32, b: &[f32], d: Dims, out: &mut [f32]) {
    for i in 0..d.m {
        for t in 0..d.k {
            for c in 0..d.n {
                out[i * d.n + c] += a(i, t) * b[t * d.n + c];
            }
        }
    }
}

#[test]
fn gemm_nn_and_tn_add_in_index_order_within_the_bound() {
    let mut r = Rng(0xf32_0003);
    for case in 0..150 {
        let d = Dims {
            m: 1 + r.below(12),
            k: if case < 12 { case } else { r.below(200) },
            n: r.below(70),
        };
        let (a, b, o) = (r.vals(d.m * d.k), r.vals(d.k * d.n), r.vals(d.m * d.n));
        let mut nn = o.clone();
        ref_strided(|i, t| a[i * d.k + t], &b, d, &mut nn);
        let mut tn = o.clone();
        ref_strided(|i, s| a[s * d.m + i], &b, d, &mut tn);
        for i in 0..d.m {
            for c in 0..d.n {
                let terms = (0..d.k).map(|t| f64::from(a[i * d.k + t]) * f64::from(b[t * d.n + c]));
                let o0 = f64::from(o[i * d.n + c]);
                let size = o0.abs() + terms.clone().map(f64::abs).sum::<f64>();
                within(
                    nn[i * d.n + c],
                    o0 + terms.sum::<f64>(),
                    d.k + 1,
                    size,
                    "gemm_nn",
                );
            }
        }
        for l in levels() {
            let mut got = o.clone();
            gemm_nn(l, &a, &b, d, &mut got).unwrap();
            assert_eq!(bits(&got), bits(&nn), "gemm_nn {d:?} at {}", l.name());
            let mut got = o.clone();
            gemm_tn(l, &a, &b, d, &mut got).unwrap();
            assert_eq!(bits(&got), bits(&tn), "gemm_tn {d:?} at {}", l.name());
        }
    }
}

#[test]
fn element_wise_kernels_round_once_or_twice() {
    let mut r = Rng(0xf32_0004);
    for _ in 0..100 {
        let n = r.below(200);
        let (x, y0, a) = (r.vals(n), r.vals(n), r.val());
        let width = 1 + r.below(20);
        let height = r.below(30);
        let rows = r.vals(width * height);
        for l in levels() {
            let mut y = y0.clone();
            axpy(l, a, &x, &mut y).unwrap();
            let mut s = x.clone();
            scale(l, a, &mut s);
            for i in 0..n {
                let (ax, yi) = (f64::from(a) * f64::from(x[i]), f64::from(y0[i]));
                within(y[i], yi + ax, 2, yi.abs() + ax.abs(), "axpy");
                assert_eq!(y[i].to_bits(), (y0[i] + a * x[i]).to_bits());
                assert_eq!(
                    s[i].to_bits(),
                    (ax as f32).to_bits(),
                    "scale is the rounded product"
                );
            }
            let mut out = vec![0.0f32; width];
            sum_rows(l, &rows, width, &mut out).unwrap();
            let mut want = vec![0.0f32; width];
            ref_strided(
                |_, t| if t < rows.len() / width { 1.0 } else { 0.0 },
                &rows,
                Dims {
                    m: 1,
                    k: rows.len() / width,
                    n: width,
                },
                &mut want,
            );
            assert_eq!(bits(&out), bits(&want), "sum_rows at {}", l.name());
        }
    }
}

#[test]
fn clamp_relu_and_gate_masks() {
    let x = [
        -2.0,
        -0.0,
        0.0,
        0.5,
        1.0,
        3.0,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
    ];
    for l in levels() {
        let (mut o, mut m) = ([9.0f32; 9], [true; 9]);
        clamp(l, &x, 0.0, 1.0, &mut o, &mut m).unwrap();
        assert_eq!(&bits(&o)[..6], &bits(&[0.0, -0.0, 0.0, 0.5, 1.0, 1.0]));
        assert!(o[6].is_nan());
        assert_eq!(&o[7..], &[1.0, 0.0]);
        assert_eq!(
            m,
            [false, false, false, true, false, false, false, false, false]
        );
        relu(l, &x, &mut o, &mut m).unwrap();
        assert_eq!(&o[..6], &[0.0, -0.0, 0.0, 0.5, 1.0, 3.0]);
        assert_eq!(&o[7..], &[f32::INFINITY, 0.0]);
        assert_eq!(
            m,
            [false, false, false, true, true, true, false, false, false]
        );
        let dy = [f32::NAN, 1.0, 2.0, 3.0, 4.0, f32::INFINITY, 5.0, 6.0, 7.0];
        gate(l, &dy, &m, &mut o).unwrap();
        assert_eq!(
            bits(&o),
            bits(&[0.0, 0.0, 0.0, 3.0, 4.0, f32::INFINITY, 0.0, 0.0, 0.0])
        );
        for (lo, hi) in [(1.0, 0.0), (f32::NAN, 1.0), (0.0, f32::NAN)] {
            assert_eq!(
                clamp(l, &x, lo, hi, &mut o, &mut m),
                Err(ShapeError::Bounds)
            );
        }
    }
}

/// `|y - r|` in units of the last place of `r` (`2^-149` below the normals).
fn ulps(y: f32, r: f64) -> f64 {
    let e = ((r.abs().to_bits() >> 52) & 0x7ff) as i32 - 1023;
    (f64::from(y) - r).abs() / 2f64.powi((e - 23).max(-149))
}

#[test]
fn exp_and_ln_within_one_ulp_over_their_domains() {
    let mut worst = (0.0f64, 0.0f64);
    // Every 4,099th f32 in [-104, 89] (results normal, subnormal or zero) and
    // every 4,099th positive finite f32 for `ln`.
    let mut at = 0u32;
    while let Some(b) = at.checked_add(4_099) {
        at = b;
        let x = f32::from_bits(b);
        if (-104.0..=88.72).contains(&x) {
            worst.0 = worst.0.max(ulps(k::exp(x), f64::from(x).exp()));
        }
        if x > 0.0 && x.is_finite() {
            worst.1 = worst.1.max(ulps(k::ln(x), f64::from(x).ln()));
        }
    }
    eprintln!("exp {:.3} ulp, ln {:.3} ulp", worst.0, worst.1);
    assert!(worst.0 < 1.0 && worst.1 < 1.0, "{worst:?}");
    let x: Vec<f32> = (0..1_000).map(|i| -104.0 + i as f32 * 0.193).collect();
    let pos: Vec<f32> = x.iter().map(|v| v.abs() + f32::from_bits(1)).collect();
    for l in levels() {
        let (mut e, mut g) = (vec![0.0f32; x.len()], vec![0.0f32; x.len()]);
        k::exp_all(l, &x, &mut e).unwrap();
        k::ln_all(l, &pos, &mut g).unwrap();
        assert_eq!(
            bits(&e),
            x.iter().map(|v| k::exp(*v).to_bits()).collect::<Vec<_>>()
        );
        assert_eq!(
            bits(&g),
            pos.iter().map(|v| k::ln(*v).to_bits()).collect::<Vec<_>>()
        );
    }
}

#[test]
fn exp_and_ln_edges() {
    assert_eq!(k::exp(0.0), 1.0);
    assert_eq!(k::exp(-0.0), 1.0);
    assert_eq!(k::exp(1.0), core::f32::consts::E);
    assert_eq!(k::exp(88.73), f32::INFINITY);
    assert_eq!(k::exp(f32::INFINITY), f32::INFINITY);
    assert_eq!(k::exp(f32::MAX), f32::INFINITY);
    assert_eq!(k::exp(-103.98).to_bits(), 0);
    assert_eq!(k::exp(f32::NEG_INFINITY).to_bits(), 0);
    assert_eq!(k::exp(-103.0).to_bits(), 1, "rounds to the least subnormal");
    assert!(k::exp(f32::NAN).is_nan());
    assert_eq!(k::ln(1.0).to_bits(), 0);
    assert_eq!(k::ln(core::f32::consts::E), 1.0);
    assert_eq!(k::ln(0.0), f32::NEG_INFINITY);
    assert_eq!(k::ln(-0.0), f32::NEG_INFINITY);
    assert_eq!(k::ln(f32::INFINITY), f32::INFINITY);
    assert_eq!(
        k::ln(f32::from_bits(1)),
        (-149.0 * core::f64::consts::LN_2) as f32
    );
    assert_eq!(k::ln(f32::MAX), (f64::from(f32::MAX)).ln() as f32);
    for x in [-1.0, -f32::MIN_POSITIVE, f32::NEG_INFINITY, f32::NAN] {
        assert!(k::ln(x).is_nan(), "ln({x})");
    }
}

#[test]
fn non_finite_inputs_and_refusals() {
    let l = Level::detect();
    let mut o = [0.0f32; 4];
    assert!(dot(l, &[1.0, f32::NAN], &[1.0, 1.0]).unwrap().is_nan());
    assert_eq!(
        dot(l, &[1.0, f32::INFINITY], &[1.0, 1.0]),
        Ok(f32::INFINITY)
    );
    assert_eq!(finite(&[0.0, 1.0, -3.5]), Ok(()));
    assert_eq!(
        finite(&[0.0, 1.0, f32::INFINITY, f32::NAN]),
        Err(ShapeError::NonFinite { index: 2 })
    );
    assert_eq!(dot(l, &[1.0; 3], &[1.0; 4]), err("b", 3, 4));
    let d = Dims { m: 2, k: 3, n: 2 };
    assert_eq!(
        gemm(l, &[0.0; 6], &[0.0; 5], None, d, &mut o),
        err("w", 6, 5)
    );
    assert_eq!(
        gemm(l, &[0.0; 6], &[0.0; 6], Some(&[0.0; 3]), d, &mut o),
        err("bias", 2, 3)
    );
    assert_eq!(
        gemm(l, &[0.0; 6], &[0.0; 6], None, d, &mut o[..3]),
        err("out", 4, 3)
    );
    assert_eq!(gemm_nn(l, &[0.0; 5], &[0.0; 6], d, &mut o), err("a", 6, 5));
    assert_eq!(gemm_tn(l, &[0.0; 6], &[0.0; 7], d, &mut o), err("b", 6, 7));
    assert_eq!(axpy(l, 1.0, &[0.0; 3], &mut o), err("y", 3, 4));
    assert_eq!(sum_rows(l, &[0.0; 7], 2, &mut o[..2]), err("x", 6, 7));
    assert_eq!(gate(l, &[0.0; 4], &[true; 3], &mut o), err("mask", 4, 3));
    assert_eq!(k::exp_all(l, &[0.0; 3], &mut o), err("out", 3, 4));
    assert_eq!(
        gemm(l, &[], &[], None, Dims { m: 0, k: 0, n: 0 }, &mut []),
        Ok(())
    );
    let mut z = [7.0f32; 2];
    gemm(
        l,
        &[],
        &[],
        Some(&[2.5, -0.0]),
        Dims { m: 1, k: 0, n: 2 },
        &mut z,
    )
    .unwrap();
    assert_eq!(
        bits(&z),
        bits(&[2.5, 0.0]),
        "k = 0: the empty dot +0 plus the bias"
    );
}

#[test]
fn to_u7_and_adam_step_equal_scalar_at_every_level() {
    let mut vals = vec![
        -10.0f32,
        -0.0,
        0.0,
        0.5 / 127.0,
        1.5 / 127.0,
        2.5 / 127.0,
        126.5 / 127.0,
        1.0,
        1.5,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NAN,
    ];
    for i in 0..150 {
        vals.push((i as f32 - 5.0) / 127.0);
    }
    let mut want_u8 = vec![0u8; vals.len()];
    let mut want_f32 = vec![0.0f32; vals.len()];
    k::to_u7(Level::SCALAR, &vals, &mut want_u8).unwrap();
    k::to_u7_f32(Level::SCALAR, &vals, &mut want_f32).unwrap();
    for lv in Level::detect().available() {
        let mut got_u8 = vec![0u8; vals.len()];
        let mut got_f32 = vec![0.0f32; vals.len()];
        k::to_u7(lv, &vals, &mut got_u8).unwrap();
        k::to_u7_f32(lv, &vals, &mut got_f32).unwrap();
        assert_eq!(got_u8, want_u8, "to_u7 {}", lv.name());
        assert_eq!(bits(&got_f32), bits(&want_f32), "to_u7_f32 {}", lv.name());
    }
    let n = 131;
    let mut r = Rng(777);
    let p0 = r.vals(n);
    let g0 = r.vals(n);
    let m0 = r.vals(n);
    let v0: Vec<f32> = (0..n).map(|_| r.val().abs()).collect();
    for wd in [0.0f32, 0.02] {
        let cfg = k::AdamCfg {
            lr: 1e-3,
            b1: 0.9,
            b2: 0.999,
            c1: 0.1,
            c2: 0.001,
            eps: 1e-8,
            wd,
        };
        let (mut pw, mut mw, mut vw) = (p0.clone(), m0.clone(), v0.clone());
        k::adam_step(Level::SCALAR, &mut pw, &g0, &mut mw, &mut vw, cfg).unwrap();
        for lv in Level::detect().available() {
            let (mut p, mut m, mut v) = (p0.clone(), m0.clone(), v0.clone());
            k::adam_step(lv, &mut p, &g0, &mut m, &mut v, cfg).unwrap();
            assert_eq!(bits(&p), bits(&pw), "adam p wd={wd} {}", lv.name());
            assert_eq!(bits(&m), bits(&mw), "adam m wd={wd} {}", lv.name());
            assert_eq!(bits(&v), bits(&vw), "adam v wd={wd} {}", lv.name());
        }
    }
}

#[test]
fn large_gemm_shapes_equal_scalar_at_every_level() {
    let mut r = Rng(12345);
    for (m, k_dim, n) in [
        (17, 48, 64),
        (13, 256, 128),
        (23, 466, 128),
        (11, 128, 1),
        (140, 48, 64),
        (180, 48, 64),
        (56, 464, 128),
        (16, 416, 128),
        (15, 112, 135),
        (14, 48, 6),
    ] {
        let x = r.vals(m * k_dim);
        let w = r.vals(n * k_dim);
        let b = r.vals(n);
        let dy = r.vals(m * n);
        let d = Dims { m, k: k_dim, n };
        let mut out_s = vec![0.0f32; m * n];
        gemm(Level::SCALAR, &x, &w, Some(&b), d, &mut out_s).unwrap();
        let mut dx_s = r.vals(m * k_dim);
        let dx_init = dx_s.clone();
        gemm_nn(
            Level::SCALAR,
            &dy,
            &w,
            Dims { m, k: n, n: k_dim },
            &mut dx_s,
        )
        .unwrap();
        let mut dw_s = r.vals(n * k_dim);
        let dw_init = dw_s.clone();
        gemm_tn(
            Level::SCALAR,
            &dy,
            &x,
            Dims { m: n, k: m, n: k_dim },
            &mut dw_s,
        )
        .unwrap();
        for lv in Level::detect().available() {
            let mut out = vec![0.0f32; m * n];
            gemm(lv, &x, &w, Some(&b), d, &mut out).unwrap();
            assert_eq!(bits(&out), bits(&out_s), "gemm {d:?} {}", lv.name());
            let mut dx = dx_init.clone();
            gemm_nn(lv, &dy, &w, Dims { m, k: n, n: k_dim }, &mut dx).unwrap();
            assert_eq!(bits(&dx), bits(&dx_s), "gemm_nn {d:?} {}", lv.name());
            let mut dw = dw_init.clone();
            gemm_tn(lv, &dy, &x, Dims { m: n, k: m, n: k_dim }, &mut dw).unwrap();
            assert_eq!(bits(&dw), bits(&dw_s), "gemm_tn {d:?} {}", lv.name());
            // Overwrite variants match zeroed + accumulate bit for bit.
            let mut dx0 = vec![0.0f32; m * k_dim];
            gemm_nn(Level::SCALAR, &dy, &w, Dims { m, k: n, n: k_dim }, &mut dx0).unwrap();
            let mut dx_set = vec![99.0f32; m * k_dim];
            k::gemm_nn_set(lv, &dy, &w, Dims { m, k: n, n: k_dim }, &mut dx_set).unwrap();
            assert_eq!(bits(&dx_set), bits(&dx0), "gemm_nn_set {d:?} {}", lv.name());
            let mut dw0 = vec![0.0f32; n * k_dim];
            gemm_tn(Level::SCALAR, &dy, &x, Dims { m: n, k: m, n: k_dim }, &mut dw0).unwrap();
            let mut dw_set = vec![99.0f32; n * k_dim];
            k::gemm_tn_set(lv, &dy, &x, Dims { m: n, k: m, n: k_dim }, &mut dw_set).unwrap();
            assert_eq!(bits(&dw_set), bits(&dw0), "gemm_tn_set {d:?} {}", lv.name());
        }
    }
    let slices: Vec<Vec<f32>> = (0..33).map(|_| r.vals(293)).collect();
    let refs: Vec<&[f32]> = slices.iter().map(|v| v.as_slice()).collect();
    let init = r.vals(293);
    for accum in [false, true] {
        let mut want = init.clone();
        k::sum_slices(Level::SCALAR, &mut want, &refs, accum).unwrap();
        for lv in Level::detect().available() {
            let mut got = init.clone();
            k::sum_slices(lv, &mut got, &refs, accum).unwrap();
            assert_eq!(bits(&got), bits(&want), "sum_slices accum={accum} {}", lv.name());
        }
    }
    // Empty `srcs` edge case (both accum=false zeroing and accum=true no-op).
    let empty: [&[f32]; 0] = [];
    for accum in [false, true] {
        let mut want = init.clone();
        k::sum_slices(Level::SCALAR, &mut want, &empty, accum).unwrap();
        for lv in Level::detect().available() {
            let mut got = init.clone();
            k::sum_slices(lv, &mut got, &empty, accum).unwrap();
            assert_eq!(bits(&got), bits(&want), "sum_slices empty accum={accum} {}", lv.name());
        }
    }
}

#[test]
fn qat_elem_kernels_equal_scalar_at_every_level() {
    // 1. expand_u7 over all 256 byte values + odd tail.
    let raw: Vec<u8> = (0u8..=255).chain([0, 1, 63, 127, 128, 255]).collect();
    let mut want_exp = vec![0.0f32; raw.len()];
    k::expand_u7(Level::SCALAR, &raw, &mut want_exp).unwrap();
    for lv in Level::detect().available() {
        let mut got = vec![0.0f32; raw.len()];
        k::expand_u7(lv, &raw, &mut got).unwrap();
        assert_eq!(bits(&got), bits(&want_exp), "expand_u7 {}", lv.name());
    }

    // 2. requant_act across normal and high shifts (<=56 and >56), with & without ints.
    let mut r = Rng(0x9a7_1234);
    let mut acc: Vec<i32> = (0..149).map(|_| (r.next() as i32) >> 10).collect();
    acc.extend_from_slice(&[0, 1, -1, 127, -127, i32::MAX, i32::MIN, 13653, 13654]);
    for (mult, shift) in [(19498, 21), (30939, 22), (1, 1), (17, 56), (17, 57), (5, 62)] {
        for want_ints in [false, true] {
            let n = acc.len();
            let (mut wu, mut wy, mut wm) = (vec![0u8; n], vec![0.0f32; n], vec![false; n]);
            let mut wi = vec![0.0f32; n];
            k::requant_act(
                Level::SCALAR,
                &acc,
                mult,
                shift,
                k::RequantOut {
                    out_u8: &mut wu,
                    y: &mut wy,
                    mask: &mut wm,
                    ints: want_ints.then_some(wi.as_mut_slice()),
                },
            )
            .unwrap();
            for lv in Level::detect().available() {
                let (mut gu, mut gy, mut gm) = (vec![0u8; n], vec![0.0f32; n], vec![false; n]);
                let mut gi = vec![0.0f32; n];
                k::requant_act(
                    lv,
                    &acc,
                    mult,
                    shift,
                    k::RequantOut {
                        out_u8: &mut gu,
                        y: &mut gy,
                        mask: &mut gm,
                        ints: want_ints.then_some(gi.as_mut_slice()),
                    },
                )
                .unwrap();
                assert_eq!(gu, wu, "requant_act u8 m={mult} s={shift} {}", lv.name());
                assert_eq!(bits(&gy), bits(&wy), "requant_act y m={mult} s={shift} {}", lv.name());
                assert_eq!(gm, wm, "requant_act mask m={mult} s={shift} {}", lv.name());
                if want_ints {
                    assert_eq!(
                        bits(&gi),
                        bits(&wi),
                        "requant_act ints m={mult} s={shift} {}",
                        lv.name()
                    );
                }
            }
        }
    }

    // 3. quantize_i8_deq including exact half-way ties and clamp boundaries.
    let scale = 9.297e-3f64;
    let mut w: Vec<f32> = (0..137).map(|_| r.val() * 0.5).collect();
    for x in [
        0.0f64,
        -0.0,
        0.5 * scale,
        -0.5 * scale,
        1.5 * scale,
        -1.5 * scale,
        126.5 * scale,
        -126.5 * scale,
        127.0 * scale,
        -127.0 * scale,
        1000.0 * scale,
        -1000.0 * scale,
    ] {
        w.push(x as f32);
    }
    let (mut wq, mut wd) = (vec![0i8; w.len()], vec![0.0f32; w.len()]);
    k::quantize_i8_deq(Level::SCALAR, &w, scale, &mut wq, &mut wd).unwrap();
    for lv in Level::detect().available() {
        let (mut gq, mut gd) = (vec![0i8; w.len()], vec![0.0f32; w.len()]);
        k::quantize_i8_deq(lv, &w, scale, &mut gq, &mut gd).unwrap();
        assert_eq!(gq, wq, "quantize_i8_deq q {}", lv.name());
        assert_eq!(bits(&gd), bits(&wd), "quantize_i8_deq deq {}", lv.name());
    }
}
