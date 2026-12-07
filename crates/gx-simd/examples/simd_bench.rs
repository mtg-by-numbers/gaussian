//! A report-only speed table for the gemm and dot kernels at every level the
//! host has: nanoseconds a call and GOP/s (two operations a multiply-add) on
//! the net's shapes (object layer, trunk, heads) and a compute-bound probe.
//! Not a gated row: it reads the clock, which no test does. Pin it to one
//! core: `taskset -c 2 cargo run --release -p gx-simd --example simd_bench [SHAPE]`
//! (only the shapes whose name holds SHAPE; `GX_SIMD` caps the levels).

use std::hint::black_box;
use std::time::Instant;

use gx_simd::{Block, Dims, Level, dot, gemm, pack, packed_len};

/// (name, m, k, n): `k` padded to a multiple of 4, as a caller does.
const SHAPES: [(&str, usize, usize, usize); 10] = [
    ("object 33x21->32", 33, 24, 32),
    ("trunk 512->128", 1, 512, 128),
    ("trunk 128->128", 1, 128, 128),
    ("value 128->4", 1, 128, 4),
    ("call 1x4->1", 1, 4, 1),
    ("option 6x96->64", 6, 96, 64),
    ("option out 6x64->1", 6, 64, 1),
    ("trunk 512->128 b8", 8, 512, 128),
    ("trunk 512->128 b32", 32, 512, 128),
    ("probe 8x512->64", 8, 512, 64),
];

/// The shapes one value leaf runs.
const LEAF: [&str; 4] = [
    "object 33x21->32",
    "trunk 512->128",
    "trunk 128->128",
    "value 128->4",
];

/// The fastest of nine timings of `f`, each over enough calls for ~10 ms
/// (the minimum: on a shared box the noise only ever adds time).
#[expect(clippy::disallowed_methods, reason = "a report-only bench times calls")]
fn time(mut f: impl FnMut()) -> f64 {
    let mut calls = 1u64;
    loop {
        let t = Instant::now();
        for _ in 0..calls {
            f();
        }
        if t.elapsed().as_millis() >= 10 {
            break;
        }
        calls *= 2;
    }
    let mut ns: Vec<f64> = (0..9)
        .map(|_| {
            let t = Instant::now();
            for _ in 0..calls {
                f();
            }
            t.elapsed().as_nanos() as f64 / calls as f64
        })
        .collect();
    ns.sort_by(f64::total_cmp);
    ns[0]
}

fn seq(n: usize, mul: u64) -> impl Iterator<Item = u64> {
    (0..n as u64).map(move |i| (i.wrapping_mul(mul) >> 7) ^ i)
}

fn main() {
    let top = Level::from_env().expect("GX_SIMD");
    let only = std::env::args().nth(1).unwrap_or_default();
    let levels: Vec<Level> = top.available().collect();
    println!(
        "levels: {:?}",
        levels.iter().map(|l| l.name()).collect::<Vec<_>>()
    );
    print!("| shape | MACs |");
    for l in &levels {
        print!(" {} ns | {} GOP/s |", l.name(), l.name());
    }
    println!();
    println!("|---|---:|{}", "---:|---:|".repeat(levels.len()));
    let mut leaf = vec![0.0; levels.len()];
    for (name, m, k, n) in SHAPES {
        if !name.contains(only.as_str()) {
            continue;
        }
        let x: Vec<u8> = seq(m * k, 31).map(|v| (v % 128) as u8).collect();
        let w: Vec<i8> = seq(n * k, 77).map(|v| v as i8).collect();
        let bias: Vec<i32> = seq(n, 5).map(|v| (v % 1000) as i32).collect();
        let mut p = vec![Block::ZERO; packed_len(n, k)];
        pack(&w, n, k, &mut p).expect("pack");
        let mut out = vec![0; m * n];
        let macs = m * k * n;
        print!("| {name} | {macs} |");
        for (i, l) in levels.iter().enumerate() {
            let ns = time(|| {
                gemm(
                    *l,
                    black_box(&x),
                    black_box(&p),
                    &bias,
                    Dims { m, k, n },
                    &mut out,
                )
                .expect("gemm");
                black_box(&out);
            });
            if LEAF.contains(&name) {
                leaf[i] += ns;
            }
            print!(" {ns:.1} | {:.1} |", 2.0 * macs as f64 / ns);
        }
        println!();
    }
    for len in [512usize, 4096] {
        if !format!("dot {len}").contains(only.as_str()) {
            continue;
        }
        let a: Vec<u8> = seq(len, 13).map(|v| (v % 128) as u8).collect();
        let w: Vec<i8> = seq(len, 29).map(|v| v as i8).collect();
        print!("| dot {len} | {len} |");
        for l in &levels {
            let ns = time(|| {
                black_box(dot(*l, black_box(&a), black_box(&w)).expect("dot"));
            });
            print!(" {ns:.1} | {:.1} |", 2.0 * len as f64 / ns);
        }
        println!();
    }
    print!("| leaf (object, trunk, value) | 116 k |");
    for ns in &leaf {
        print!(" {ns:.1} | |");
    }
    println!();
}
