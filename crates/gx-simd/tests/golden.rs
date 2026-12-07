//! 24 fixed cases and the FNV-1a 64 digest of each output (`golden.tsv`), so
//! a host with fewer levels, or another architecture, checks the bits the
//! highest level produced. Shapes include the net's (object layer 33 by 24
//! to 32, trunk 512 to 128 and 128 to 128, heads) and every remainder.

gx_alloc::install!();

use gx_simd::{
    Block, Dims, Level, argmax, dot, gemm, narrow, pack, packed_len, pool_max, pool_sum, requant,
};

const GOLDEN: &str = include_str!("golden.tsv");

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
    fn acts(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| (self.next() % 128) as u8).collect()
    }
    fn weights(&mut self, n: usize) -> Vec<i8> {
        (0..n).map(|_| self.next() as i8).collect()
    }
}

fn fnv(bytes: impl IntoIterator<Item = u8>) -> u64 {
    bytes.into_iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn words(x: &[i32]) -> u64 {
    fnv(x.iter().flat_map(|v| v.to_le_bytes()))
}

/// (m, k, n) of the gemm cases.
const GEMMS: [(usize, usize, usize); 14] = [
    (33, 24, 32),
    (1, 512, 128),
    (1, 128, 128),
    (1, 128, 4),
    (6, 96, 64),
    (8, 512, 128),
    (1, 4, 1),
    (5, 68, 17),
    (64, 256, 256),
    (3, 1020, 47),
    (4, 64, 16),
    (13, 12, 31),
    (2, 2052, 80),
    (17, 128, 129),
];

/// Every case's name and digest at `l`.
fn digests(l: Level) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    for (i, (m, k, n)) in GEMMS.into_iter().enumerate() {
        let mut r = Rng(0x601d_0000 + i as u64);
        let (x, w) = (r.acts(m * k), r.weights(n * k));
        let bias: Vec<i32> = (0..n).map(|_| r.next() as i32 >> 12).collect();
        let mut p = vec![Block::ZERO; packed_len(n, k)];
        pack(&w, n, k, &mut p).expect("pack");
        let mut o = vec![0; m * n];
        gemm(l, &x, &p, &bias, Dims { m, k, n }, &mut o).expect("gemm");
        out.push((format!("gemm_{m}x{k}x{n}"), words(&o)));
    }
    for (i, len) in [64usize, 100, 4_096, 131_071].into_iter().enumerate() {
        let mut r = Rng(0xd07_0000 + i as u64);
        let (a, w) = (r.acts(len), r.weights(len));
        out.push((format!("dot_{len}"), words(&[dot(l, &a, &w).expect("dot")])));
    }
    let mut r = Rng(0xe1e_0000);
    let acc: Vec<i32> = (0..300).map(|_| r.next() as i32 >> 9).collect();
    let mut b = vec![0u8; 300];
    requant(l, &acc, 37_000, 20, &mut b).expect("requant");
    out.push(("requant_300".into(), fnv(b.iter().copied())));
    narrow(l, &acc, 13, &mut b).expect("narrow");
    out.push(("narrow_300".into(), fnv(b.iter().copied())));
    let x = r.acts(33 * 32);
    let group: Vec<u8> = (0..33).map(|_| (r.next() % 12) as u8).collect();
    let mut s = vec![0; 12 * 32];
    pool_sum(l, &x, 32, &group, &mut s).expect("pool_sum");
    out.push(("pool_sum_33x32".into(), words(&s)));
    let mut mx = vec![0; 12 * 32];
    pool_max(l, &x, 32, &group, &mut mx).expect("pool_max");
    out.push(("pool_max_33x32".into(), fnv(mx)));
    let ties: Vec<i32> = (0..1_000).map(|_| (r.next() % 7) as i32).collect();
    out.push((
        "argmax_ties".into(),
        u64::from(argmax(l, &ties).expect("argmax")),
    ));
    let wide: Vec<i32> = (0..65_535).map(|_| r.next() as i32).collect();
    out.push((
        "argmax_wide".into(),
        u64::from(argmax(l, &wide).expect("argmax")),
    ));
    out
}

#[test]
fn golden_digests_at_every_level() {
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
                "digests at {} differ from golden.tsv; computed:\n{table}",
                l.name()
            );
        }
        eprintln!("golden: 24 digests equal at {}", l.name());
    }
    assert_eq!(want.len(), 24, "golden.tsv holds 24 cases");
}
