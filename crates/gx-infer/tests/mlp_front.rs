//! `mlp/1`'s front end: the integer softmax, and each feature table pinned
//! to `rows/2`'s columns by name and checked on rows written by hand.

gx_alloc::install!();

use gx_encode::Block;
use gx_encode::rows::ROWS_2;
use gx_infer::fixed::{EXP2, softmax_q16};
use gx_infer::kit::{Owned, fixed};
use gx_infer::mlp::front::{self, F, PLACES};
use gx_infer::model::POT;

/// An object row's features.
const OBJ: usize = front::OBJECT.len();

#[test]
fn exp2_is_two_to_the_minus_j_over_256() {
    assert_eq!(
        (EXP2[0], EXP2[64], EXP2[128], EXP2[255]),
        (65_536, 55_109, 46_341, 32_857)
    );
    assert!(EXP2.windows(2).all(|w| w[1] < w[0]));
}

fn soft(x: &[i32], shift: u8) -> Vec<i32> {
    let mut out = vec![0; x.len()];
    softmax_q16(x, shift, &mut out).expect("softmax");
    out
}

#[test]
fn softmax_shares_the_pot_by_largest_remainder() {
    assert_eq!(soft(&[5, 5, 5], 0), [21_846, 21_845, 21_845]);
    assert_eq!(soft(&[7], 3), [POT]);
    // One doubling a step at shift 0: weights 4, 2, 1 of 7.
    assert_eq!(soft(&[2, 1, 0], 0), [37_449, 18_725, 9_362]);
    // At shift 4 a step is 1/16 of a doubling.
    let s = soft(&[0, 16, 32, -1_000_000], 4);
    assert_eq!(s, [9_362, 18_725, 37_449, 0]);
    for (x, sh) in [(vec![3, -9, 40, 40, 2], 2), (vec![i32::MIN, i32::MAX], 0)] {
        let s = soft(&x, sh);
        assert_eq!(s.iter().map(|&v| i64::from(v)).sum::<i64>(), i64::from(POT));
    }
    assert_eq!(soft(&[], 0), Vec::<i32>::new());
    assert!(softmax_q16(&[1], 25, &mut [0]).is_err());
    assert!(softmax_q16(&[1, 2], 0, &mut [0]).is_err());
}

/// The column a feature reads.
fn col(f: F) -> Option<u8> {
    match f {
        F::Is(c, _) | F::In(c, ..) | F::Any(c, _) | F::Num(c, _) | F::Shr(c, _) => Some(c),
        F::Sum(c, ..) | F::Depth(c) => Some(c),
        F::Game(_) => Some(0),
        F::Zero => None,
    }
}

fn names(b: &Block, t: &[F]) -> Vec<&'static str> {
    t.iter()
        .map(|&f| col(f).map_or("-", |c| b.cols[usize::from(c)].name))
        .collect()
}

#[test]
fn each_table_reads_the_rows_2_columns_it_names() {
    let b = |n| &ROWS_2.blocks[ROWS_2.block(n).expect(n)];
    let game = [
        "turn", "step", "stack", "objects", "seats", "active", "priority", "-",
    ];
    assert_eq!(names(b("game"), &front::GAME), game);
    let mut seat = vec!["seat"; 5];
    seat.extend(["left", "life", "poison", "hand", "library", "graveyard"]);
    seat.extend(["lands_played", "mana_w", "commander_damage", "designations"]);
    seat.extend(["attackers", "targeted", "seat", "seat", "rad"]);
    assert_eq!(names(b("seats"), &front::SEAT), seat);
    let mut obj = vec!["place"; 6];
    obj.extend(["known", "controller", "commander", "attached"]);
    obj.extend(["types"; 6]);
    obj.extend(["status"; 5]);
    obj.extend([
        "power",
        "toughness",
        "damage",
        "mana_value",
        "counter0_count",
    ]);
    obj.extend(["more_counters"]);
    obj.extend(["colours"; 5]);
    obj.extend(["keywords"; 12]);
    obj.extend(["blockers", "targeted", "stack_index", "-"]);
    assert_eq!(names(b("objects"), &front::OBJECT), obj);
    let mut opt = vec!["class"; 10];
    opt.extend(["subject_kind", "subject_kind", "target_kind", "target_kind"]);
    opt.extend(["value", "decision_kind"]);
    assert_eq!(names(&ROWS_2.options, &front::OPTION), opt);
    assert_eq!(ROWS_2.blocks[1].cols[17].name, "mana_other");
    assert_eq!(ROWS_2.blocks[1].cols[5].name, "energy");
    assert_eq!(ROWS_2.blocks[2].cols[18].name, "counter2_count");
}

/// An observation of `rows/2` with one game row, `seats` seat rows and
/// `objects` object rows, every cell 0 and refs -1.
fn blank(seats: u16, objects: u16) -> Owned {
    let mut x = fixed(&ROWS_2, 0);
    x.cells.iter_mut().for_each(|c| *c = 0);
    x.rows = vec![1, seats, objects, 0];
    x.n = 0;
    x.options.clear();
    for r in 0..usize::from(seats) {
        x.cells[ROWS_2.offset(1) + r * 21] = r as i32;
    }
    for i in 0..usize::from(objects) {
        for c in [20, 25, 26] {
            x.cells[ROWS_2.offset(2) + i * 30 + c] = -1;
        }
        x.cells[ROWS_2.offset(2) + i * 30 + 28] = -1;
    }
    x
}

fn put(x: &mut Owned, block: usize, row: usize, vals: &[(usize, i32)]) {
    let w = ROWS_2.blocks[block].width();
    for &(c, v) in vals {
        x.cells[ROWS_2.offset(block) + row * w + c] = v;
    }
}

#[test]
fn features_on_rows_written_by_hand() {
    let mut x = blank(4, 2);
    put(
        &mut x,
        0,
        0,
        &[(0, 9), (1, 3), (2, 1), (3, 0), (4, 4), (5, 2), (6, 600)],
    );
    put(
        &mut x,
        1,
        1,
        &[(1, 0), (2, 37), (8, 5), (9, 200), (11, 2), (17, 1), (19, 1)],
    );
    let creature = [
        (0, 1),
        (3, 1),
        (5, 0),
        (6, 1 | 1 << 8),
        (8, 1 << 3),
        (9, 3),
        (10, -2),
    ];
    put(&mut x, 2, 0, &creature);
    put(
        &mut x,
        2,
        0,
        &[(14, 2), (16, 1), (21, 0b10010), (22, 1 | 1 << 11), (27, 2)],
    );
    put(&mut x, 2, 1, &[(0, 2), (5, 3), (20, 0), (28, 1), (29, 5)]);
    let (at, o) = (front::At::default(), x.obs());
    let mut g = [0u8; 8];
    front::game(&at, &o, &mut g);
    assert_eq!(g, [36, 24, 32, 127, 64, 0, 127, 0]);
    let mut s = [0u8; 20];
    front::seat(&at, &o, 1, &mut s);
    let want = [
        0, 127, 0, 0, 0, 0, 74, 0, 60, 127, 0, 0, 48, 0, 0, 32, 0, 127, 0, 0,
    ];
    assert_eq!(s, want);
    let (mut f, mut gr) = ([0u8; 2 * OBJ], [0u8; 2]);
    front::objects(&at, &o, 2, &mut f, &mut gr);
    let mut want = [0u8; OBJ];
    for i in [0, 6, 7, 10, 16, 18, 28, 31, 32, 43, 47] {
        want[i] = 127;
    }
    (want[21], want[25], want[44], want[47]) = (24, 24, 64, 32);
    assert_eq!(f[..OBJ], want, "the creature");
    assert_eq!(f[OBJ + 1], 127, "on the stack");
    assert_eq!(f[OBJ + 9], 127, "attached");
    assert_eq!((f[OBJ + 45], f[OBJ + 46]), (127, 111));
    assert_eq!(gr, [0, 3 * PLACES as u8 + 2]);
    x.options = vec![0; 3 * 12];
    x.options[..12].copy_from_slice(&[0x80, 2, 1, 1, 2, 0, 0, 0, 3, 0, 4, 0]);
    x.options[12..24].copy_from_slice(&[0x30, 2, 7, 0, 0, 0, 0, 0, -1, 0, 0, 5]);
    x.n = 2;
    let mut of = [0u8; 16];
    let r = front::option(&x.obs(), 0, 2, &mut of);
    let want = [0, 0, 0, 0, 0, 0, 0, 0, 127, 0, 127, 0, 0, 127, 24, 64];
    assert_eq!(
        (of, r.subject, r.target, r.attacker, r.seat),
        (want, Some(1), None, Some(0), Some(2))
    );
    let r = front::option(&x.obs(), 1, 2, &mut of);
    assert_eq!(
        (r.subject, r.attacker, r.seat, of[3]),
        (None, None, None, 127)
    );
}
