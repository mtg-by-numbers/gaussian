//! `mlp/2` through the one loader: seeded nets at three shapes (identity
//! alone, width alone, both) pass the model kit at every level the host has
//! with one set of golden digests; what a card key changes and what it does
//! not; the header each shape carries; and each malformed net refused by
//! name.

gx_alloc::install!();

use gx_encode::Registry;
use gx_encode::rows::{LIBRARY_CARD, ROWS_2, ROWS_4};
use gx_infer::file::{Archs, LoadError, Spec, load, read, write};
use gx_infer::kit::{Owned, check, fixed, gold};
use gx_infer::mlp::dims::{Dims, card_row, option_row};
use gx_infer::mlp::{test_net, test_net_dims};
use gx_infer::model::{Model, Out, Scratch};
use gx_infer::{Loaded, mlp};
use gx_simd::Level;

const IDENTITY: Dims = Dims {
    cards: 64,
    opts: 32,
    ..Dims::V1
};
const WIDE: Dims = Dims {
    emb: 48,
    hid: 96,
    cards: 0,
    opts: 0,
};
const BOTH: Dims = Dims {
    cards: 64,
    opts: 32,
    ..WIDE
};

/// `test_net_dims(7, 2, _)`'s golden digests: a change is a contract change
/// of `mlp/2`, its front end or the kernels.
const GOLD: [(Dims, [u64; 2]); 3] = [
    (IDENTITY, [0x1f70_ca4b_e055_b480, 0x7433_c804_d240_d8fa]),
    (WIDE, [0x4801_7115_2f3d_7d3a, 0x3043_41bb_55a9_c258]),
    (BOTH, [0x4266_3ccc_8a1a_99c9, 0x2b9f_3ead_f05f_00db]),
];

fn loaded(b: &[u8], level: Level) -> Result<Loaded, LoadError> {
    load(b, &Registry::builtin(), &Archs::for_level(level))
}

/// Every cell of `m` for `x`.
fn eval(m: &dyn Model, x: &Owned) -> Vec<i32> {
    let mut cells = vec![0; m.info().out_cells()];
    let mut o = Out { cells: &mut cells };
    let mut s = Scratch::new(m.info());
    m.eval(&x.obs(), m.info().all(), &mut s, &mut o)
        .expect("evaluates");
    cells
}

#[test]
fn every_shape_passes_the_kit_with_pinned_goldens_at_every_level() {
    for l in Level::detect().available() {
        let got = GOLD.map(|(d, _)| {
            let m = loaded(&test_net_dims(7, 2, d, None), l).expect("loads");
            (d, gold(m.as_ref(), d.schema()).expect("digests"))
        });
        assert_eq!(got, GOLD, "{}: {got:#x?}", l.name());
        for (d, g) in GOLD {
            let m = loaded(&test_net_dims(7, 2, d, Some(g)), l).expect("loads");
            assert!(check(m.as_ref(), d.schema(), &[]).expect("the kit").gold);
        }
    }
}

#[test]
fn a_net_names_the_encoder_it_reads() {
    let shape = |d: Dims| {
        let m = loaded(&test_net_dims(7, 2, d, None), Level::SCALAR).expect("loads");
        let i = m.info();
        (i.major, i.front, i.encoder.clone(), i.encoder_hash)
    };
    assert_eq!(shape(Dims::V1), (1, 1, "rows/2".into(), ROWS_2.hash()));
    assert_eq!(shape(WIDE), (2, 1, "rows/2".into(), ROWS_2.hash()));
    assert_eq!(shape(IDENTITY), (2, 4, "rows/4".into(), ROWS_4.hash()));
    assert_eq!(test_net_dims(7, 4, Dims::V1, None), test_net(7, 4, None));
    assert_eq!((Dims::V1.params(), IDENTITY.params()), (39_778, 43_874));
}

/// Object row `i`'s card cell.
fn card(i: usize) -> usize {
    ROWS_4.offset(2) + i * ROWS_4.blocks[2].width() + 2
}

#[test]
fn a_key_changes_the_net_and_no_key_adds_nothing() {
    let mut x = fixed(&ROWS_4, 1);
    let n = usize::from(x.rows[2]);
    (0..n).for_each(|i| x.cells[card(i)] = 0);
    let w = ROWS_4.options.width();
    x.options.chunks_exact_mut(w).for_each(|r| {
        (r[1], r[2]) = (r[1].min(2), r[2].max(0));
    });
    // With no key anywhere, the tables' weights are never read: the net is
    // the one whose tables are all zero.
    let m = loaded(&test_net_dims(7, 2, BOTH, None), Level::SCALAR).expect("loads");
    let blank = edit(&test_net_dims(7, 2, BOTH, None), |ls| {
        for l in &mut ls[7..] {
            let n = l.3.len() - 4;
            l.3[..n].fill(0);
        }
    });
    let blank = loaded(&blank, Level::SCALAR).expect("loads");
    let base = eval(m.as_ref(), &x);
    assert_eq!(base, eval(blank.as_ref(), &x));
    // One object's key moves the value; two keys of one row are one card.
    let mut y = x.clone();
    y.cells[card(0)] = 5;
    let keyed = eval(m.as_ref(), &y);
    assert_ne!(keyed[..2], base[..2]);
    assert_eq!(eval(blank.as_ref(), &y), base, "a row of zeros adds nothing");
    y.cells[card(0)] = 5 + 64;
    assert_eq!(eval(m.as_ref(), &y)[..2], keyed[..2], "one row of 64");
    // A library pick's key moves its own logit only.
    let mut z = x.clone();
    (z.options[w + 1], z.options[w + 2]) = (LIBRARY_CARD, 0);
    let unseen = eval(m.as_ref(), &z);
    z.options[w + 2] = 9;
    let seen = eval(m.as_ref(), &z);
    let moved: Vec<usize> = (0..seen.len()).filter(|&i| seen[i] != unseen[i]).collect();
    assert_eq!(moved, [2 + 1], "option row 1's logit, after two value cells");
}

#[test]
fn rows_come_from_the_key() {
    assert_eq!([0, -3].map(|k| card_row(k, 64)), [None, None]);
    assert_eq!((card_row(70, 64), card_row(70, 0)), (Some(6), None));
    let verb = (0x40, 0, 0, 0);
    assert_eq!(option_row(0, verb, 64), None);
    assert_eq!(option_row(9, verb, 0), None);
    let rows: std::collections::BTreeSet<_> = (0..4u8)
        .flat_map(|a| [(0x40, a, 0, 0), (0x30, 0, a, 0), (0x31, 0, 0, a)])
        .map(|v| option_row(9, v, 1 << 20))
        .collect();
    assert_eq!(rows.len(), 12, "each ability, face and mode has its row");
}

type Layers = Vec<(u8, u32, u32, Vec<u8>)>;

/// `b` with its layers changed by `g`.
fn edit(b: &[u8], g: impl Fn(&mut Layers)) -> Vec<u8> {
    let reg = Registry::builtin();
    let (net, _) = read(b, &reg).expect("reads");
    let mut ls: Layers = net
        .layers
        .iter()
        .map(|l| (l.kind, l.k, l.n, net.data(l).to_vec()))
        .collect();
    g(&mut ls);
    let layers: Vec<(u8, u32, u32, &[u8])> =
        ls.iter().map(|(a, k, n, d)| (*a, *k, *n, &d[..])).collect();
    write(&Spec {
        info: &net.info,
        layers: &layers,
        extra: &[],
    })
}

#[test]
fn each_malformed_net_is_refused_by_name() {
    let b = test_net_dims(7, 2, IDENTITY, None);
    let refused = |g: &dyn Fn(&mut Layers)| loaded(&edit(&b, g), Level::SCALAR).err();
    let shape = |why| Some(LoadError::Shape(why));
    let nine = shape("mlp/2 has nine layers of its kinds and shapes");
    assert_eq!(refused(&|l| drop(l.pop())), nine);
    assert_eq!(refused(&|l| l[3].1 = 64), nine);
    assert_eq!(
        refused(&|l| l[1].2 = 30),
        shape("an embedding width that is not a multiple of 4 in 4..=128")
    );
    assert_eq!(
        refused(&|l| l[2].2 = 516),
        shape("a hidden width that is not a multiple of 4 in 4..=512")
    );
    assert_eq!(
        refused(&|l| l[7].1 = 63),
        shape("table rows that are not 0 or a power of two up to 2^20")
    );
    assert_eq!(
        refused(&|l| l[7].3.truncate(40)),
        shape("a table's length is not its shape's")
    );
    let mult = |v: i32| {
        move |l: &mut Layers| {
            let n = l[8].3.len();
            l[8].3[n - 4..].copy_from_slice(&v.to_le_bytes());
        }
    };
    let bad = shape("a table multiplier outside 1..=32767");
    assert_eq!(refused(&mult(0)), bad);
    assert_eq!(refused(&mult(32_768)), bad);
    // A bias the dense layer alone could hold, with a table row it could not.
    let bias = |l: &mut Layers| {
        let n = l[1].3.len();
        let most = i32::MAX - 127 * 128 * 48;
        l[1].3[n - 12..n - 8].copy_from_slice(&most.to_le_bytes());
    };
    assert_eq!(
        refused(&bias),
        shape("a bias past the i32 bound under a table")
    );
    // A net with a table that claims the encoder without keys.
    let claims = |l: &mut Layers| {
        for (t, width) in [(7, mlp::EMB), (8, mlp::model::HID)] {
            (l[t].1, l[t].2) = (0, width as u32);
            l[t].3 = vec![1, 0, 0, 0];
        }
    };
    assert!(matches!(refused(&claims), Some(LoadError::Front { .. })));
}
