//! Fixed `f32` cases and the FNV-1a 64 digest of each output
//! (`golden_f32.tsv`), checked at every level the host has, so a host with
//! fewer levels, or another architecture, checks the bits the canonical order
//! gives. Shapes include the trainer's (object layer 33 by 21 to 32, trunk 512
//! to 128 at a batch of 64, and their backward passes) and every remainder.

gx_alloc::install!();

use gx_simd::f32::{
    axpy, clamp, dot, exp_all, gate, gemm, gemm_nn, gemm_tn, ln_all, relu, scale, sum, sum_rows,
};
use gx_simd::{Dims, Level};

const GOLDEN: &str = include_str!("golden_f32.tsv");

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
    /// `[-1, 1)` in steps of `2^-23`.
    fn vals(&mut self, n: usize) -> Vec<f32> {
        (0..n)
            .map(|_| (self.next() >> 40) as f32 / (1u32 << 23) as f32 - 1.0)
            .collect()
    }
}

fn fnv(bytes: impl IntoIterator<Item = u8>) -> u64 {
    bytes.into_iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn floats(x: &[f32]) -> u64 {
    fnv(x.iter().flat_map(|v| v.to_le_bytes()))
}

fn masks(x: &[bool]) -> u64 {
    fnv(x.iter().map(|b| u8::from(*b)))
}

/// (m, k, n) of the `gemm`, `gemm_nn` and `gemm_tn` cases.
const SHAPES: [(usize, usize, usize); 5] = [
    (33, 21, 32),
    (64, 512, 128),
    (1, 128, 4),
    (5, 7, 3),
    (3, 1_000, 19),
];

/// Every case's name and digest at `l`.
fn digests(l: Level) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    for (i, n) in [1usize, 15, 17, 100, 4_099].into_iter().enumerate() {
        let mut r = Rng(0xd07_f320 + i as u64);
        let (a, b) = (r.vals(n), r.vals(n));
        let v = dot(l, &a, &b).expect("dot");
        out.push((format!("dot_{n}"), floats(&[v, sum(l, &a)])));
    }
    for (i, (m, k, n)) in SHAPES.into_iter().enumerate() {
        let mut r = Rng(0x6e33_f320 + i as u64);
        let (x, w, b) = (r.vals(m * k), r.vals(n * k), r.vals(n));
        let mut o = vec![0.0; m * n];
        let bias = (i != 3).then_some(&b[..]);
        gemm(l, &x, &w, bias, Dims { m, k, n }, &mut o).expect("gemm");
        out.push((format!("gemm_{m}x{k}x{n}"), floats(&o)));
        // dx (m by k) += dy (m by n) . w (n by k); dw (n by k) += dy^T . x.
        let dy = r.vals(m * n);
        let mut dx = r.vals(m * k);
        gemm_nn(l, &dy, &w, Dims { m, k: n, n: k }, &mut dx).expect("gemm_nn");
        out.push((format!("gemm_nn_{m}x{n}x{k}"), floats(&dx)));
        let mut dw = r.vals(n * k);
        gemm_tn(l, &dy, &x, Dims { m: n, k: m, n: k }, &mut dw).expect("gemm_tn");
        out.push((format!("gemm_tn_{n}x{m}x{k}"), floats(&dw)));
    }
    let mut r = Rng(0xe1e_f320);
    let (x, a) = (r.vals(1_000), r.vals(1)[0]);
    let mut y = r.vals(1_000);
    axpy(l, a, &x, &mut y).expect("axpy");
    scale(l, a, &mut y);
    out.push(("axpy_scale_1000".into(), floats(&y)));
    let mut s = r.vals(32);
    sum_rows(l, &x[..33 * 30], 30, &mut s[..30]).expect("sum_rows");
    out.push(("sum_rows_33x30".into(), floats(&s)));
    let (mut c, mut m) = (vec![0.0; 1_000], vec![false; 1_000]);
    clamp(l, &x, -0.25, 0.5, &mut c, &mut m).expect("clamp");
    out.push(("clamp_1000".into(), floats(&c) ^ masks(&m).rotate_left(1)));
    relu(l, &y, &mut c, &mut m).expect("relu");
    let mut g = vec![0.0; 1_000];
    gate(l, &x, &m, &mut g).expect("gate");
    out.push((
        "relu_gate_1000".into(),
        floats(&c) ^ floats(&g).rotate_left(1),
    ));
    let grid: Vec<f32> = (0..20_000).map(|i| -110.0 + i as f32 * 0.010_25).collect();
    let mut e = vec![0.0; grid.len()];
    exp_all(l, &grid, &mut e).expect("exp");
    out.push(("exp_grid".into(), floats(&e)));
    let pos: Vec<f32> = (1..20_000u32)
        .map(|i| f32::from_bits(i * 106_000))
        .collect();
    let mut lg = vec![0.0; pos.len()];
    ln_all(l, &pos, &mut lg).expect("ln");
    out.push(("ln_grid".into(), floats(&lg)));
    out
}

#[test]
fn golden_f32_digests_at_every_level() {
    let want: Vec<(String, u64)> = GOLDEN
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| {
            let (name, hex) = l.split_once('\t').expect("name<TAB>digest");
            (
                name.to_owned(),
                u64::from_str_radix(hex, 16).expect("hex digest"),
            )
        })
        .collect();
    for l in Level::detect().available() {
        let got = digests(l);
        if got != want {
            let table: String = got
                .iter()
                .map(|(n, d)| format!("{n}\t{d:016x}\n"))
                .collect();
            panic!(
                "digests at {} differ from golden_f32.tsv; computed:\n{table}",
                l.name()
            );
        }
        eprintln!("golden: {} f32 digests equal at {}", want.len(), l.name());
    }
    assert_eq!(want.len(), 26, "golden_f32.tsv holds 26 cases");
}
