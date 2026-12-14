//! `requant`, `narrow`, `add_row`, `argmax`, `pool_sum` and `pool_max` at every level
//! the host has equal a naive reference (`i128` for the rounding rule), bit
//! for bit, on 2,000 seeded cases each; a pool ignores row order; each refusal
//! by name.

gx_alloc::install!();

use gx_simd::{Level, ShapeError, add_row, argmax, narrow, pool_max, pool_sum, requant};

const CASES: usize = 2_000;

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
}

fn levels() -> Vec<Level> {
    let all: Vec<Level> = Level::detect().available().collect();
    eprintln!(
        "levels run: {:?}",
        all.iter().map(|l| l.name()).collect::<Vec<_>>()
    );
    all
}

#[test]
fn elementwise_kernels_equal_reference_at_every_level() {
    let lv = levels();
    let mut r = Rng(0x5eed_0004);
    for case in 0..CASES {
        let n = r.below(300);
        let acc: Vec<i32> = (0..n).map(|_| r.next() as i32 >> r.below(32)).collect();
        let mult = r.next() as i32 >> r.below(32);
        let shift = 1 + r.below(62) as u8;
        let want_rq: Vec<u8> = acc
            .iter()
            .map(|a| {
                let v = (i128::from(*a) * i128::from(mult) + (1i128 << (shift - 1)))
                    .div_euclid(1i128 << shift);
                v.clamp(0, 127) as u8
            })
            .collect();
        let nshift = r.below(32) as u8;
        let want_nw: Vec<u8> = acc
            .iter()
            .map(|v| (i64::from(*v).div_euclid(1 << nshift)).clamp(0, 127) as u8)
            .collect();
        let ties: Vec<i32> = (0..1 + n)
            .map(|_| (r.next() % (2 + case as u64 % 5)) as i32 - 2)
            .collect();
        let want_am = ties
            .iter()
            .enumerate()
            .fold(0, |b, (i, v)| if *v > ties[b] { i } else { b });
        let row: Vec<i8> = (0..n).map(|_| r.next() as i8).collect();
        let by = (r.next() as i32) >> (12 + r.below(20));
        let base: Vec<i32> = acc.iter().map(|a| a >> 2).collect();
        let sums = base.iter().zip(&row);
        let want_add: Vec<i32> = sums.map(|(b, &w)| b + by * i32::from(w)).collect();
        for l in &lv {
            let mut sum = base.clone();
            add_row(*l, &row, by, &mut sum).expect("add_row");
            assert_eq!(sum, want_add, "add_row by {by} at {}", l.name());
            let mut out = vec![0xff; n];
            requant(*l, &acc, mult, shift, &mut out).expect("requant");
            assert_eq!(
                out,
                want_rq,
                "requant mult {mult} shift {shift} at {}",
                l.name()
            );
            narrow(*l, &acc, nshift, &mut out).expect("narrow");
            assert_eq!(out, want_nw, "narrow shift {nshift} at {}", l.name());
            assert_eq!(
                usize::from(argmax(*l, &ties).expect("argmax")),
                want_am,
                "argmax at {}",
                l.name()
            );
        }
    }
}
#[test]
fn pools_equal_reference_and_ignore_row_order() {
    let lv = levels();
    let mut r = Rng(0x5eed_0005);
    for _ in 0..CASES {
        let (rows, width, groups) = (r.below(40), 1 + r.below(48), 1 + r.below(12));
        let x: Vec<u8> = (0..rows * width).map(|_| r.next() as u8).collect();
        let group: Vec<u8> = (0..rows).map(|_| r.below(groups) as u8).collect();
        let (mut sum, mut max) = (vec![0i32; groups * width], vec![0u8; groups * width]);
        for (row, g) in group.iter().enumerate() {
            for c in 0..width {
                let v = x[row * width + c];
                sum[usize::from(*g) * width + c] += i32::from(v);
                let m = &mut max[usize::from(*g) * width + c];
                *m = (*m).max(v);
            }
        }
        // The rows reversed: a pool is order free.
        let xr: Vec<u8> = x.chunks(width).rev().flatten().copied().collect();
        let gr: Vec<u8> = group.iter().rev().copied().collect();
        for l in &lv {
            for (x, group) in [(&x, &group), (&xr, &gr)] {
                let mut s = vec![-1; groups * width];
                pool_sum(*l, x, width, group, &mut s).expect("pool_sum");
                assert_eq!(s, sum, "pool_sum at {}", l.name());
                let mut m = vec![0xff; groups * width];
                pool_max(*l, x, width, group, &mut m).expect("pool_max");
                assert_eq!(m, max, "pool_max at {}", l.name());
            }
        }
    }
}

#[test]
fn elementwise_refusals_by_name() {
    let l = Level::detect();
    let mut b = [0u8; 4];
    assert_eq!(requant(l, &[0; 4], 1, 0, &mut b), Err(ShapeError::Shift(0)));
    assert_eq!(
        requant(l, &[0; 4], 1, 63, &mut b),
        Err(ShapeError::Shift(63))
    );
    assert_eq!(narrow(l, &[0; 4], 32, &mut b), Err(ShapeError::Shift(32)));
    assert_eq!(
        narrow(l, &[0; 3], 1, &mut b),
        Err(ShapeError::Len {
            what: "out",
            want: 3,
            got: 4
        })
    );
    assert_eq!(
        add_row(l, &[0; 3], 1, &mut [0; 4]),
        Err(ShapeError::Len {
            what: "out",
            want: 3,
            got: 4
        })
    );
    assert_eq!(argmax(l, &[]), Err(ShapeError::Count(0)));
    assert_eq!(argmax(l, &vec![0; 65_536]), Err(ShapeError::Count(65_536)));
    assert_eq!(argmax(l, &vec![0; 65_535]), Ok(0));
    let mut s = [0i32; 4];
    assert_eq!(
        pool_sum(l, &[1; 4], 2, &[0, 2], &mut s),
        Err(ShapeError::Group { row: 1, group: 2 })
    );
    assert_eq!(
        pool_sum(l, &[1; 4], 2, &[0, 1], &mut s[1..]),
        Err(ShapeError::Len {
            what: "out",
            want: 2,
            got: 3
        })
    );
    assert_eq!(
        pool_max(l, &[1; 5], 2, &[0, 1], &mut b),
        Err(ShapeError::Len {
            what: "x",
            want: 4,
            got: 5
        })
    );
}
