//! `mlp/1`'s board stage: the object layer and the pools are free of object
//! order (rows shuffled, every reference into `objects` renumbered, the seat
//! inputs unchanged and each embedding moved with its row), at every level.

gx_alloc::install!();

use gx_encode::rows::ROWS_2;
use gx_encode::{Block, RowRef};
use gx_infer::kit::{Owned, fixed};
use gx_infer::mlp::front::{GROUPS, PLACES};
use gx_infer::mlp::{Board, Dense, EMB, OBJ, SEAT_IN, Table, seat_inputs};
use gx_simd::Level;

/// Renumbers object rows: new row `i` holds old row `p[i]`; every reference
/// into `objects` (state blocks and options) follows its row.
fn shuffle(x: &Owned, p: &[usize]) -> Owned {
    let n = p.len();
    let mut q = vec![0; n];
    p.iter().enumerate().for_each(|(i, &o)| q[o] = i);
    let mut y = x.clone();
    let (w, at) = (ROWS_2.blocks[2].width(), ROWS_2.offset(2));
    for (i, &o) in p.iter().enumerate() {
        y.cells[at + i * w..at + (i + 1) * w]
            .copy_from_slice(&x.cells[at + o * w..at + (o + 1) * w]);
    }
    let fix = |b: &Block, rows: &mut [i32], count: usize| {
        for row in rows.chunks_exact_mut(b.width()).take(count) {
            for (c, col) in b.cols.iter().enumerate() {
                let kind = match col.to {
                    RowRef::By { by, .. } => row[b.cols.iter().position(|k| k.name == by).unwrap()],
                    _ => 0,
                };
                let v = row[c];
                if col.to.target(kind) == Some("objects") && (0..n as i32).contains(&v) {
                    row[c] = q[v as usize] as i32;
                }
            }
        }
    };
    for (i, b) in ROWS_2.blocks.iter().enumerate() {
        let at = ROWS_2.offset(i);
        fix(b, &mut y.cells[at..at + b.cells()], usize::from(y.rows[i]));
    }
    fix(&ROWS_2.options, &mut y.options, usize::from(y.n));
    y
}

fn rng(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *seed;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// The seat inputs and the embeddings of `x`.
fn board(l: Level, x: &Owned, obj: &Dense) -> (Vec<u8>, Vec<u8>) {
    let n = 512;
    let (mut feats, mut groups, mut acc) = (vec![0; n * OBJ], vec![0; n], vec![0; n * EMB]);
    let (mut pools, mut total) = (vec![0; GROUPS * EMB], vec![0; PLACES * EMB]);
    let (mut emb, mut seat) = (vec![0; n * EMB], vec![0; 8 * SEAT_IN]);
    let w = Board {
        feats: &mut feats,
        groups: &mut groups,
        acc: &mut acc,
        pools: &mut pools,
        total: &mut total,
        emb: &mut emb,
        seat_in: &mut seat,
    };
    seat_inputs(l, &x.obs(), (obj, &Table::default()), 4, 8, w).expect("board");
    emb.truncate(usize::from(x.rows[2]) * EMB);
    (seat, emb)
}

#[test]
fn pools_are_free_of_object_order() {
    let mut seed = 7;
    let w: Vec<i8> = (0..EMB * OBJ)
        .map(|_| (rng(&mut seed) % 128) as i8 - 64)
        .collect();
    let bias: Vec<i32> = (0..EMB)
        .map(|_| (rng(&mut seed) % 512) as i32 - 256)
        .collect();
    let obj = Dense::read(&Dense::bytes(&w, &bias, 1, 7), OBJ, EMB).expect("a layer");
    for k in 0..2 {
        let mut x = fixed(&ROWS_2, k);
        for r in 0..usize::from(x.rows[1]) {
            x.cells[ROWS_2.offset(1) + r * 21] = r as i32;
        }
        let n = usize::from(x.rows[2]);
        let (seat, emb) = board(Level::SCALAR, &x, &obj);
        assert!(
            seat.iter().any(|&v| v > 0 && v < 127),
            "a pool not all 0 or saturated"
        );
        for l in Level::detect().available() {
            assert_eq!(
                board(l, &x, &obj),
                (seat.clone(), emb.clone()),
                "{}",
                l.name()
            );
        }
        for _ in 0..4 {
            let mut p: Vec<usize> = (0..n).collect();
            for i in (1..n).rev() {
                p.swap(i, (rng(&mut seed) % (i as u64 + 1)) as usize);
            }
            let (s2, e2) = board(Level::SCALAR, &shuffle(&x, &p), &obj);
            assert_eq!(s2, seat, "seat inputs after a shuffle");
            for (i, &o) in p.iter().enumerate() {
                assert_eq!(e2[i * EMB..][..EMB], emb[o * EMB..][..EMB], "object {o}");
            }
        }
    }
}
