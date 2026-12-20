//! `pack`, `gemm` and `dot` at every level the host has equal a naive `i64`
//! reference, bit for bit: 2,000 seeded cases each, plus the worst cases
//! (largest activations against the most negative and most positive weights,
//! at the longest `k` the bound allows, the bias at its limit), each batch row
//! equal to the row alone, and each refusal by name.

gx_alloc::install!();

use gx_simd::{Block, Dims, Level, MAX_PRODUCT, ShapeError, dot, gemm, pack, packed_len};

const CASES: usize = 2_000;
/// Multiply-adds a seeded gemm case may hold, so 2,000 cases at every level
/// stay a few seconds in an unoptimised build.
const BUDGET: usize = 1 << 15;
/// The longest `k` with no bias: `16,256 * k <= i32::MAX`, a multiple of 4.
const K_MAX: usize = (i32::MAX as usize / MAX_PRODUCT as usize) & !3;

/// splitmix64: the seeded stream every case draws from.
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
    fn acts(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| (self.next() % 128) as u8).collect()
    }
    fn weights(&mut self, n: usize) -> Vec<i8> {
        (0..n).map(|_| self.next() as i8).collect()
    }
}

fn levels() -> Vec<Level> {
    let all: Vec<Level> = Level::detect().available().collect();
    eprintln!(
        "levels run: {:?}",
        all.iter().map(|l| l.name()).collect::<Vec<_>>()
    );
    all
}

/// `w` is `n` rows of `k`, row-major, unpacked.
fn naive_gemm(x: &[u8], w: &[i8], bias: &[i32], d: Dims) -> Vec<i32> {
    let mut out = Vec::with_capacity(d.m * d.n);
    for r in 0..d.m {
        for j in 0..d.n {
            let mut s = i64::from(bias[j]);
            for i in 0..d.k {
                s += i64::from(x[r * d.k + i]) * i64::from(w[j * d.k + i]);
            }
            out.push(i32::try_from(s).expect("the bound keeps every sum in i32"));
        }
    }
    out
}

fn packed(w: &[i8], n: usize, k: usize) -> Vec<Block> {
    let mut p = vec![Block::ZERO; packed_len(n, k)];
    pack(w, n, k, &mut p).expect("pack");
    p
}

/// One gemm checked at every level against the naive reference.
fn check_gemm(lv: &[Level], x: &[u8], w: &[i8], bias: &[i32], d: Dims) {
    let want = naive_gemm(x, w, bias, d);
    let p = packed(w, d.n, d.k);
    for l in lv {
        let mut out = vec![i32::MIN; d.m * d.n];
        gemm(*l, x, &p, bias, d, &mut out).expect("gemm");
        assert_eq!(out, want, "gemm {d:?} at {}", l.name());
    }
}

/// A seeded shape: `k` 4 to 4,096 by 4, `n` 1 to 256, `m` 1 to 64, halved
/// (largest first) until it fits the budget.
fn shape(r: &mut Rng) -> Dims {
    let mut d = Dims {
        m: 1 + r.below(64),
        k: 4 * (1 + r.below(1024)),
        n: 1 + r.below(256),
    };
    while d.m * d.k * d.n > BUDGET {
        if d.k / 4 >= d.m.max(d.n) {
            d.k = (d.k / 8).max(1) * 4;
        } else if d.n >= d.m {
            d.n = d.n.div_ceil(2);
        } else {
            d.m = d.m.div_ceil(2);
        }
    }
    d
}

/// The largest bias in size the bound allows at `k`.
fn bias_limit(k: usize) -> i32 {
    (i64::from(i32::MAX) - MAX_PRODUCT * k as i64) as i32
}

#[test]
fn gemm_equals_reference_at_every_level() {
    let lv = levels();
    let mut r = Rng(0x5eed_0001);
    let mut macs = 0;
    for case in 0..CASES {
        let d = shape(&mut r);
        let x = r.acts(d.m * d.k);
        let w = r.weights(d.n * d.k);
        let lim = bias_limit(d.k);
        let bias: Vec<i32> = (0..d.n)
            .map(|_| match case % 4 {
                0 => lim,
                1 => -lim,
                _ => (r.next() as i32) % lim.max(1),
            })
            .collect();
        check_gemm(&lv, &x, &w, &bias, d);
        macs += d.m * d.k * d.n;
    }
    eprintln!("gemm: {CASES} cases, {macs} multiply-adds a level");
}
#[test]
fn gemm_worst_cases() {
    let lv = levels();
    for (a, wv) in [(127u8, -128i8), (127, 127), (0, -128), (127, 0)] {
        for d in [
            Dims {
                m: 2,
                k: K_MAX,
                n: 17,
            },
            Dims { m: 1, k: 4, n: 1 },
            Dims {
                m: 65,
                k: 24,
                n: 33,
            },
            Dims {
                m: 7,
                k: 516,
                n: 48,
            },
        ] {
            let x = vec![a; d.m * d.k];
            let w = vec![wv; d.n * d.k];
            let lim = bias_limit(d.k);
            let b = if i32::from(wv) < 0 { -lim } else { lim };
            check_gemm(&lv, &x, &w, &vec![b; d.n], d);
            check_gemm(&lv, &x, &w, &vec![0; d.n], d);
        }
    }
    // No rows, no outputs, no inputs.
    for d in [
        Dims { m: 0, k: 8, n: 5 },
        Dims { m: 3, k: 0, n: 5 },
        Dims { m: 2, k: 8, n: 0 },
    ] {
        let mut r = Rng(9);
        check_gemm(
            &lv,
            &r.acts(d.m * d.k),
            &r.weights(d.n * d.k),
            &vec![-3; d.n],
            d,
        );
    }
    // Two-row wide-tile shapes (`nt` 5..=8 and multi-block tails, e.g. 2P Mlp3 `seat_enc`/`trunk`).
    let mut r = Rng(0x5eed_0028);
    for &(k, n) in &[
        (4usize, 65usize),
        (16, 80),
        (64, 96),
        (128, 111),
        (128, 112),
        (256, 127),
        (512, 128),
        (256, 129),
        (64, 200),
    ] {
        let d = Dims { m: 2, k, n };
        let bias: Vec<i32> = (0..n).map(|_| r.next() as i32 >> 10).collect();
        check_gemm(&lv, &r.acts(d.m * d.k), &r.weights(d.n * d.k), &bias, d);
    }
}
#[test]
fn gemm_rows_are_independent_of_the_batch() {
    let lv = levels();
    let mut r = Rng(0x5eed_0002);
    let d = Dims {
        m: 37,
        k: 132,
        n: 50,
    };
    let (x, w) = (r.acts(d.m * d.k), r.weights(d.n * d.k));
    let bias: Vec<i32> = (0..d.n).map(|_| r.next() as i32 >> 8).collect();
    let p = packed(&w, d.n, d.k);
    for l in &lv {
        let mut all = vec![0; d.m * d.n];
        gemm(*l, &x, &p, &bias, d, &mut all).expect("batch");
        for row in 0..d.m {
            let mut one = vec![0; d.n];
            let x1 = &x[row * d.k..][..d.k];
            gemm(*l, x1, &p, &bias, Dims { m: 1, ..d }, &mut one).expect("row");
            assert_eq!(one, all[row * d.n..][..d.n], "row {row} at {}", l.name());
        }
    }
}
#[test]
fn dot_equals_reference_at_every_level() {
    let lv = levels();
    let mut r = Rng(0x5eed_0003);
    let mut cases: Vec<(Vec<u8>, Vec<i8>)> = (0..CASES)
        .map(|_| {
            let n = r.below(4_100);
            (r.acts(n), r.weights(n))
        })
        .collect();
    cases.push((vec![127; K_MAX], vec![-128; K_MAX]));
    cases.push((vec![127; K_MAX - 1], vec![127; K_MAX - 1]));
    for (a, w) in &cases {
        let want: i64 = a
            .iter()
            .zip(w)
            .map(|(a, w)| i64::from(*a) * i64::from(*w))
            .sum();
        for l in &lv {
            assert_eq!(
                i64::from(dot(*l, a, w).expect("dot")),
                want,
                "dot len {} at {}",
                a.len(),
                l.name()
            );
        }
    }
}

#[test]
fn refusals_by_name() {
    let l = Level::detect();
    let d = Dims { m: 2, k: 8, n: 3 };
    let p = packed(&[1; 24], 3, 8);
    let x = [1u8; 16];
    let mut out = [0i32; 6];
    let g = |x: &[u8], w: &[Block], b: &[i32], d: Dims, o: &mut [i32]| gemm(l, x, w, b, d, o);
    assert_eq!(
        g(&x, &p, &[0; 3], Dims { k: 6, ..d }, &mut out),
        Err(ShapeError::K(6))
    );
    assert_eq!(
        g(&x[1..], &p, &[0; 3], d, &mut out),
        Err(ShapeError::Len {
            what: "x",
            want: 16,
            got: 15
        })
    );
    assert_eq!(
        g(&x, &p[1..], &[0; 3], d, &mut out),
        Err(ShapeError::Len {
            what: "w",
            want: 2,
            got: 1
        })
    );
    assert_eq!(
        g(&x, &p, &[0; 2], d, &mut out),
        Err(ShapeError::Len {
            what: "bias",
            want: 3,
            got: 2
        })
    );
    assert_eq!(
        g(&x, &p, &[0; 3], d, &mut out[1..]),
        Err(ShapeError::Len {
            what: "out",
            want: 6,
            got: 5
        })
    );
    let big = bias_limit(8) + 1;
    let want = Err(ShapeError::Overflow {
        k: 8,
        bias: i64::from(big),
    });
    assert_eq!(g(&x, &p, &[0, -big, 1], d, &mut out), want);
    assert_eq!(g(&x, &p, &[0, bias_limit(8), 1], d, &mut out), Ok(()));
    let mut hot = x;
    hot[11] = 128;
    assert_eq!(
        g(&hot, &p, &[0; 3], d, &mut out),
        Err(ShapeError::Activation {
            index: 11,
            value: 128
        })
    );
    for l in Level::detect().available() {
        let hot_err = ShapeError::Activation {
            index: 11,
            value: 128,
        };
        assert_eq!(
            g(&hot, &p, &[0; 3], d, &mut out),
            Err(hot_err),
            "at {}",
            l.name()
        );
        assert_eq!(dot(l, &hot, &[0; 16]), Err(hot_err), "at {}", l.name());
    }
    assert_eq!(
        dot(l, &hot, &[0; 16]),
        Err(ShapeError::Activation {
            index: 11,
            value: 128
        })
    );
    assert_eq!(
        dot(l, &x, &[0; 15]),
        Err(ShapeError::Len {
            what: "w",
            want: 16,
            got: 15
        })
    );
    let long = vec![0u8; K_MAX + 4];
    assert_eq!(
        dot(l, &long, &vec![0; K_MAX + 4]),
        Err(ShapeError::Overflow {
            k: K_MAX + 4,
            bias: 0
        })
    );
    let mut blocks = vec![Block::ZERO; 2];
    assert_eq!(
        pack(&[0; 24], 3, 8, &mut blocks[1..]),
        Err(ShapeError::Len {
            what: "packed",
            want: 2,
            got: 1
        })
    );
    assert_eq!(pack(&[0; 18], 3, 6, &mut blocks), Err(ShapeError::K(6)));
}
