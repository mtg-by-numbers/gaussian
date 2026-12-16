//! Each layer's backward pass against central finite differences of an
//! `f64` model of its forward pass, its forward pass against that model, and
//! the same bits at every level the host has.

gx_alloc::install!();

use gx_simd::Level;
use gx_train::layer::{self, Shape};

/// Draws in `[lo, hi)` from a seeded splitmix64.
struct Rng(u64);

impl Rng {
    fn f(&mut self, lo: f64, hi: f64) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        lo + (hi - lo) * ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    /// `n` values in `[lo, hi)`, each an `f32` (so the `f64` model sees the
    /// trainer's inputs exactly).
    fn v(&mut self, n: usize, lo: f64, hi: f64) -> Vec<f64> {
        (0..n).map(|_| self.f(lo, hi) as f32 as f64).collect()
    }
}

fn f32s(x: &[f64]) -> Vec<f32> {
    x.iter().map(|&v| v as f32).collect()
}

/// Central differences of `f` at `x`, step `1e-6`, in `f64`.
fn fd(f: impl Fn(&[f64]) -> f64, x: &[f64]) -> Vec<f64> {
    let mut y = x.to_vec();
    (0..x.len())
        .map(|i| {
            let h = 1e-6;
            y[i] = x[i] + h;
            let up = f(&y);
            y[i] = x[i] - h;
            let dn = f(&y);
            y[i] = x[i];
            (up - dn) / (2.0 * h)
        })
        .collect()
}

#[track_caller]
fn close(what: &str, got: &[f32], want: &[f64]) {
    assert_eq!(got.len(), want.len(), "{what}: length");
    for (i, (&g, &w)) in got.iter().zip(want).enumerate() {
        let err = (f64::from(g) - w).abs();
        assert!(err <= 1e-4 + 1e-4 * w.abs(), "{what}[{i}]: {g} against {w}");
    }
}

fn bits(x: &[f32]) -> Vec<u32> {
    x.iter().map(|v| v.to_bits()).collect()
}

/// `y = x w^T + b`, in `f64`.
fn dense64(w: &[f64], b: &[f64], x: &[f64], s: Shape) -> Vec<f64> {
    let mut y = vec![0.0; s.m * s.n];
    for r in 0..s.m {
        for j in 0..s.n {
            let dot: f64 = (0..s.k).map(|t| x[r * s.k + t] * w[j * s.k + t]).sum();
            y[r * s.n + j] = dot + b[j];
        }
    }
    y
}

fn weigh(c: &[f64], y: &[f64]) -> f64 {
    c.iter().zip(y).map(|(c, y)| c * y).sum()
}

#[test]
fn dense_gradients_match_finite_differences() {
    let s = Shape { m: 3, k: 37, n: 5 };
    let mut r = Rng(1);
    let (w, b, x, c) = (
        r.v(s.n * s.k, -1.0, 1.0),
        r.v(s.n, -1.0, 1.0),
        r.v(s.m * s.k, 0.0, 1.0),
        r.v(s.m * s.n, -1.0, 1.0),
    );
    let run = |lv: Level| {
        let mut y = vec![0.0; s.m * s.n];
        layer::dense(lv, &f32s(&w), &f32s(&b), &f32s(&x), s, &mut y).expect("dense");
        // The gradients start at one: a backward pass adds.
        let (mut dw, mut db, mut dx) = (vec![1.0; w.len()], vec![1.0; b.len()], vec![1.0; x.len()]);
        layer::dense_back(
            lv,
            &f32s(&w),
            &f32s(&x),
            &f32s(&c),
            s,
            (&mut dw, &mut db),
            Some(&mut dx),
        )
        .expect("back");
        let less = |v: Vec<f32>| v.iter().map(|g| g - 1.0).collect::<Vec<f32>>();
        [y, less(dw), less(db), less(dx)]
    };
    let [y, dw, db, dx] = run(Level::SCALAR);
    close("y", &y, &dense64(&w, &b, &x, s));
    close("dw", &dw, &fd(|w| weigh(&c, &dense64(w, &b, &x, s)), &w));
    close("db", &db, &fd(|b| weigh(&c, &dense64(&w, b, &x, s)), &b));
    close("dx", &dx, &fd(|x| weigh(&c, &dense64(&w, &b, x, s)), &x));
    let (w32, x32, c32) = (f32s(&w), f32s(&x), f32s(&c));
    let (mut dw0, mut db0, mut dx0) = (vec![0.0; w.len()], vec![0.0; b.len()], vec![0.0; x.len()]);
    layer::dense_back(Level::SCALAR, &w32, &x32, &c32, s, (&mut dw0, &mut db0), Some(&mut dx0))
        .expect("back0");
    for lv in Level::detect().available() {
        assert_eq!(
            run(lv).map(|v| bits(&v)),
            [&y, &dw, &db, &dx].map(|v| bits(v)),
            "{}",
            lv.name()
        );
        let (mut dws, mut dbs, mut dxs) =
            (vec![9.0; w.len()], vec![9.0; b.len()], vec![9.0; x.len()]);
        layer::dense_back_set(lv, &w32, &x32, &c32, s, (&mut dws, &mut dbs), Some((&mut dxs, true)))
            .expect("set");
        assert_eq!([&dws, &dbs, &dxs].map(|v| bits(v)), [&dw0, &db0, &dx0].map(|v| bits(v)));
    }
}

/// `n` values in `[lo, hi)` at least `0.01` from each of `kinks`.
fn away(r: &mut Rng, n: usize, lo: f64, hi: f64, kinks: &[f64]) -> Vec<f64> {
    let mut out = Vec::new();
    while out.len() < n {
        let v = r.f(lo, hi) as f32 as f64;
        if kinks.iter().all(|k| (v - k).abs() > 0.01) {
            out.push(v);
        }
    }
    out
}

#[test]
fn clamp_and_narrow_gradients_match_finite_differences() {
    let mut r = Rng(2);
    let n = 40;
    let c = r.v(n, -1.0, 1.0);
    // A clamped ReLU at 1.
    let x = away(&mut r, n, -1.0, 2.0, &[0.0, 1.0]);
    let f = |x: &[f64]| {
        x.iter()
            .zip(&c)
            .map(|(x, c)| x.clamp(0.0, 1.0) * c)
            .sum::<f64>()
    };
    let (mut y, mut m, mut dx) = (vec![0.0; n], vec![false; n], vec![9.0; n]);
    layer::clamp(Level::SCALAR, &f32s(&x), 1.0, &mut y, &mut m).expect("clamp");
    close(
        "clamp",
        &y,
        &x.iter().map(|v| v.clamp(0.0, 1.0)).collect::<Vec<_>>(),
    );
    layer::clamp_back(Level::SCALAR, &f32s(&c), &m, &mut dx).expect("back");
    close("clamp dx", &dx, &fd(f, &x));
    // narrow at shift 2: x / 4 cut to 0..=1.
    let x = away(&mut r, n, -1.0, 6.0, &[0.0, 4.0]);
    let f = |x: &[f64]| {
        x.iter()
            .zip(&c)
            .map(|(x, c)| (x / 4.0).clamp(0.0, 1.0) * c)
            .sum::<f64>()
    };
    let run = |lv: Level| {
        let (mut y, mut m, mut dx) = (vec![0.0; n], vec![false; n], vec![9.0; n]);
        layer::narrow(lv, &f32s(&x), 2, &mut y, &mut m).expect("narrow");
        layer::narrow_back(lv, &f32s(&c), 2, &m, &mut dx).expect("back");
        (y, dx)
    };
    let (y, dx) = run(Level::SCALAR);
    close(
        "narrow",
        &y,
        &x.iter()
            .map(|v| (v / 4.0).clamp(0.0, 1.0))
            .collect::<Vec<_>>(),
    );
    close("narrow dx", &dx, &fd(f, &x));
    for lv in Level::detect().available() {
        let (y2, dx2) = run(lv);
        assert_eq!(
            (bits(&y2), bits(&dx2)),
            (bits(&y), bits(&dx)),
            "{}",
            lv.name()
        );
    }
}

#[test]
fn pool_and_context_gradients_match_finite_differences() {
    let mut r = Rng(3);
    let (w, groups) = (3, [2u8, 0, 2, 1, 0, 2]);
    let x = r.v(groups.len() * w, -1.0, 1.0);
    let c = r.v(3 * w, -1.0, 1.0);
    let pool64 = |x: &[f64]| {
        let mut p = vec![0.0; 3 * w];
        for (i, &g) in groups.iter().enumerate() {
            (0..w).for_each(|j| p[usize::from(g) * w + j] += x[i * w + j]);
        }
        p
    };
    let mut p = vec![0.0; 3 * w];
    layer::pool(Level::SCALAR, &f32s(&x), w, &groups, &mut p).expect("pool");
    close("pool", &p, &pool64(&x));
    let mut dx = vec![0.0; x.len()];
    layer::pool_back(Level::SCALAR, &f32s(&c), w, &groups, &mut dx).expect("back");
    close("pool dx", &dx, &fd(|x| weigh(&c, &pool64(x)), &x));
    assert!(
        layer::pool(Level::SCALAR, &f32s(&x), w, &[3], &mut p).is_err(),
        "a group past the pools"
    );
    // The context: the sum of the rows.
    let sum64 = |x: &[f64]| {
        (0..w)
            .map(|j| (0..6).map(|i| x[i * w + j]).sum())
            .collect::<Vec<f64>>()
    };
    let mut out = vec![5.0; w];
    layer::context(Level::SCALAR, &f32s(&x), w, &mut out).expect("context");
    close("context", &out, &sum64(&x));
    let mut dx = vec![0.0; x.len()];
    layer::spread(Level::SCALAR, &f32s(&c[..w]), &mut dx).expect("spread");
    close("context dx", &dx, &fd(|x| weigh(&c[..w], &sum64(x)), &x));
}

#[test]
fn softmax_cross_entropy_matches_finite_differences() {
    let mut r = Rng(4);
    for n in [1, 2, 4, 7, 19] {
        let z = r.v(n, -4.0, 4.0);
        let t = r.v(n, 0.0, 1.0);
        let loss64 = |z: &[f64]| {
            let s: f64 = z.iter().map(|v| v.exp()).sum();
            -z.iter().zip(&t).map(|(z, t)| t * (z - s.ln())).sum::<f64>()
        };
        let run = |lv: Level| {
            let (mut p, mut dz) = (vec![0.0; n], vec![0.0; n]);
            let l = layer::softmax_xent(lv, &f32s(&z), &f32s(&t), &mut p, &mut dz).expect("xent");
            (l, p, dz)
        };
        let (l, p, dz) = run(Level::SCALAR);
        close("loss", &[l], &[loss64(&z)]);
        let s: f64 = z.iter().map(|v| v.exp()).sum();
        close("p", &p, &z.iter().map(|v| v.exp() / s).collect::<Vec<_>>());
        close("dz", &dz, &fd(loss64, &z));
        for lv in Level::detect().available() {
            let (l2, p2, dz2) = run(lv);
            assert_eq!(
                (l2.to_bits(), bits(&p2), bits(&dz2)),
                (l.to_bits(), bits(&p), bits(&dz)),
                "{}",
                lv.name()
            );
        }
    }
    let (mut p, mut dz) = ([0.0; 2], [0.0; 2]);
    assert!(
        layer::softmax_xent(Level::SCALAR, &[0.0; 2], &[0.0; 3], &mut p, &mut dz).is_err(),
        "a target of another length"
    );
}

#[test]
fn softmax_xent_masked_matches_finite_differences_and_unmasked_bits() {
    let mut r = Rng(14);
    for n in [2, 4, 7, 19] {
        let mut z = r.v(n, -4.0, 4.0);
        let mask: Vec<bool> = (0..n).map(|i| i == 0 || i % 2 == 1).collect();
        let t: Vec<f64> = r.v(n, 0.1, 1.0).iter().zip(&mask).map(|(&v, &m)| if m { v } else { 0.0 }).collect();
        if let Some(off) = mask.iter().position(|&m| !m) {
            z[off] = 1_000.0;
        }
        let (zf, tf) = (f32s(&z), f32s(&t));
        let (mut p0, mut dz0) = (vec![0.0; n], vec![0.0; n]);
        let l0 = layer::softmax_xent(Level::SCALAR, &zf, &tf, &mut p0, &mut dz0).expect("base");
        for all in [&[][..], &vec![true; n][..]] {
            let (mut p1, mut dz1) = (vec![0.0; n], vec![0.0; n]);
            let l1 = layer::softmax_xent_masked(Level::SCALAR, &zf, &tf, all, &mut p1, &mut dz1).expect("all");
            assert_eq!((l1.to_bits(), bits(&p1), bits(&dz1)), (l0.to_bits(), bits(&p0), bits(&dz0)));
        }
        let loss64 = |z: &[f64]| {
            let mx = z.iter().zip(&mask).filter_map(|(&v, &m)| m.then_some(v)).fold(f64::NEG_INFINITY, f64::max);
            let s: f64 = z.iter().zip(&mask).filter(|&(_, &m)| m).map(|(&v, _)| (v - mx).exp()).sum();
            -z.iter().zip(&t).zip(&mask).filter(|&(_, &m)| m).map(|((z, t), _)| t * ((z - mx) - s.ln())).sum::<f64>()
        };
        let run = |lv: Level| {
            let (mut p, mut dz) = (vec![9.0; n], vec![9.0; n]);
            (layer::softmax_xent_masked(lv, &zf, &tf, &mask, &mut p, &mut dz).expect("mask"), p, dz)
        };
        let (l, p, dz) = run(Level::SCALAR);
        close("masked loss", &[l], &[loss64(&z)]);
        close("masked dz", &dz, &fd(loss64, &z));
        assert!(mask.iter().enumerate().all(|(i, &m)| m || (p[i] == 0.0 && dz[i] == 0.0)));
        for lv in Level::detect().available() {
            let (l2, p2, dz2) = run(lv);
            assert_eq!((l2.to_bits(), bits(&p2), bits(&dz2)), (l.to_bits(), bits(&p), bits(&dz)));
        }
        let (mut pz, mut dzz) = (vec![9.0; n], vec![9.0; n]);
        let lz = layer::softmax_xent_masked(Level::SCALAR, &zf, &tf, &vec![false; n], &mut pz, &mut dzz).expect("0");
        assert!(lz == 0.0 && pz.iter().chain(&dzz).all(|&v| v == 0.0));
    }
    let (mut p, mut dz) = ([0.0; 2], [0.0; 2]);
    assert!(layer::softmax_xent_masked(Level::SCALAR, &[0.0; 2], &[0.0; 2], &[true; 3], &mut p, &mut dz).is_err());
}

#[test]
fn softmax_value_loss_matches_finite_differences_and_xent_bits() {
    let mut r = Rng(24);
    for n in [2, 4] {
        let z = r.v(n, -3.0, 3.0);
        let zf = f32s(&z);
        // Unit-sum target matches softmax_xent bit for bit.
        let raw = r.v(n, 0.1, 1.0);
        let s: f64 = raw.iter().sum();
        let unit: Vec<f32> = raw.iter().map(|&v| (v / s) as f32).collect();
        let (mut p0, mut dz0, mut p1, mut dz1) = (vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]);
        let l0 = layer::softmax_xent(Level::SCALAR, &zf, &unit, &mut p0, &mut dz0).expect("xent");
        let l1 = layer::softmax_value_loss(Level::SCALAR, &zf, &unit, &mut p1, &mut dz1).expect("val");
        assert_eq!((l1.to_bits(), bits(&p1), bits(&dz1)), (l0.to_bits(), bits(&p0), bits(&dz0)));

        // Zero-sum (pure no-winner) and sub-unit (mixed) targets match f64 finite differences.
        for scale in [0.0f64, 0.25] {
            let t: Vec<f64> = raw.iter().map(|&v| scale * v / s).collect();
            let tf = f32s(&t);
            let w0 = 1.0 - scale;
            let loss64 = |z: &[f64]| {
                let mx = z.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                let ex: Vec<f64> = z.iter().map(|&v| (v - mx).exp()).collect();
                let sum: f64 = ex.iter().sum();
                let ps: Vec<f64> = ex.iter().map(|&e| e / sum).collect();
                let xe: f64 = -z.iter().zip(&t).map(|(zi, ti)| ti * ((zi - mx) - sum.ln())).sum::<f64>();
                let brier: f64 = ps.iter().map(|p| p * p).sum();
                xe + w0 * brier
            };
            let run = |lv: Level| {
                let (mut p, mut dz) = (vec![0.0; n], vec![0.0; n]);
                (layer::softmax_value_loss(lv, &zf, &tf, &mut p, &mut dz).expect("val"), p, dz)
            };
            let (l, p, dz) = run(Level::SCALAR);
            close("value loss", &[l], &[loss64(&z)]);
            close("value dz", &dz, &fd(loss64, &z));
            for lv in Level::detect().available() {
                let (l2, p2, dz2) = run(lv);
                assert_eq!((l2.to_bits(), bits(&p2), bits(&dz2)), (l.to_bits(), bits(&p), bits(&dz)));
            }
        }
    }
}
