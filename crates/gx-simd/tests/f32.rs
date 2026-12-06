//! The `f32` kernels: every level returns the bits of a naive restatement of
//! the canonical order (16 lanes, the fold, strided sums in index order) on
//! seeded cases; each result is within its stated bound of the `f64` value;
//! masks, NaN and each refusal as documented.

gx_alloc::install!();

use gx_simd::f32::{
    axpy, clamp, dot, finite, gate, gemm, gemm_nn, gemm_tn, relu, scale, sum, sum_rows,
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
