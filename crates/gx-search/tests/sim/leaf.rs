//! (f) The leaf's units, on the four-seat layout: the pot's rules, the
//! weight table against `f64`, seat symmetry (audit F12) and monotonicity.
//!
//! The stores here are built by hand and carry no cards: an empty position
//! whose seats differ only in what the test sets (life, the left and winners
//! marks, the game-over flag, commander damage). Every seat's hand and
//! battlefield are empty, so the score is what the test put there — which is
//! exactly what a symmetry check needs.

use core::mem::offset_of;

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Env, GAME_OVER_FLAG, StoreRng};
use gx_search::eval::Evaluator;
use gx_search::sim::leaf::{
    CMD_W, HAND_W, Leaf, MANA_W, MAX_SHIFT, PLAYED_W, POT, Signals, TABLE, TEMP, Weights, mix,
    shares, signals, value, value_with, weight,
};
use gx_search::sim::{Config, SEATS};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::play::scratch::Scratch;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::play::store as lay;
use gx_view::ce::part::NoProgram;

type St = lay::Store;
type Dv = lay::Derived;

const N_SEATS: usize = offset_of!(SeatHeader, n_seats);
const LEFT: usize = offset_of!(SeatHeader, left);
const WINNERS: usize = offset_of!(SeatHeader, winners);
const FLAGS: usize = offset_of!(SeatHeader, flags);

/// An empty store with the given life totals.
fn store(life: [i32; SEATS]) -> Box<St> {
    let mut g = Box::new(St::EMPTY);
    for (s, l) in life.into_iter().enumerate() {
        g.seats[s].life = l;
    }
    g
}

/// `g`'s leaf, read from a fresh `derived` and `Scratch`.
fn leaf_of(g: &St) -> [i64; SEATS] {
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    value(g, &mut d, &NoProgram, &mut x)
}

/// The same store with one commander-damage point from seat 0's first
/// commander to each seat, rotated too: the flattened `[victim][2 x seat +
/// commander]` rows are a feature of the victim.
fn with_damage(mut g: Box<St>, per_seat: [u8; SEATS]) -> Box<St> {
    for (victim, &d) in per_seat.iter().enumerate() {
        g.cmd_damage[victim][0] = d;
    }
    g
}

/// The game is over: the header says so.
fn finish(g: &mut St) {
    g.header.seat_fields[FLAGS] |= GAME_OVER_FLAG;
}

fn rotate(v: [i64; SEATS], k: usize) -> [i64; SEATS] {
    core::array::from_fn(|s| v[(s + SEATS - k) % SEATS])
}

#[test]
fn one_winner_takes_the_pot() {
    let mut g = store([10, 0, 0, 0]);
    g.header.seat_fields[LEFT] = 0b1110;
    g.header.seat_fields[WINNERS] = 0b0001;
    finish(&mut g);
    assert_eq!(leaf_of(&g), [POT, 0, 0, 0]);
}

#[test]
fn a_draw_splits_the_pot_among_the_live_seats() {
    let mut g = store([5, 5, 5, 0]);
    g.header.seat_fields[LEFT] = 0b1000;
    finish(&mut g);
    assert_eq!(leaf_of(&g), [POT / 3, POT / 3, POT / 3, 0]);
}

#[test]
fn a_seat_that_left_scores_zero() {
    let mut g = store([5, 5, 0, 0]);
    g.header.seat_fields[LEFT] = 0b0001;
    g.header.seat_fields[WINNERS] = 0b0001;
    finish(&mut g);
    assert_eq!(leaf_of(&g), [0, POT / 3, POT / 3, POT / 3]);
}

#[test]
fn a_seat_that_left_scores_zero_mid_game() {
    let mut g = store([10, 10, 10, 10]);
    g.header.seat_fields[LEFT] = 0b1000;
    let v = leaf_of(&g);
    assert_eq!(v[3], 0, "the seat that left");
    assert_eq!(v[..3], [POT / 3; 3], "the others split the pot evenly");
}

#[test]
fn the_table_is_the_pot_halved_every_temperature() {
    for (r, &row) in TABLE.iter().enumerate() {
        let want = POT as f64 * 2f64.powf(-((r as f64) / TEMP as f64));
        let got = row as f64;
        assert!((got - want).abs() <= 1.0, "TABLE[{r}] = {got}, want {want}");
    }
    assert_eq!(weight(0), POT, "a seat at the top has full weight");
    assert_eq!(weight(TEMP * MAX_SHIFT), 0, "the shift reaches 16");
    assert!(
        weight(TEMP * MAX_SHIFT - 1) >= 1,
        "the last row is not zero"
    );
    for r in 0..16i64 {
        assert_eq!(weight(r), TABLE[r as usize], "weight({r})");
        assert_eq!(
            weight(r + TEMP),
            TABLE[r as usize] >> 1,
            "weight({})",
            r + TEMP
        );
    }
    assert_eq!(weight(-3), POT, "a score above the best is not negative");
}

#[test]
fn the_value_moves_with_the_seats_features_and_not_with_a_seat_index() {
    let base = [10, 20, 30, 40];
    let straight = leaf_of(&store(base));
    for k in 1..SEATS {
        let mut life = base;
        life.rotate_right(k);
        assert_eq!(
            leaf_of(&store(life)),
            rotate(straight, k),
            "rotated by {k}: the value must rotate with the features"
        );
    }
    // Commander damage is a feature of the victim too (CR 903.10a).
    let hurt = [0, 1, 2, 3];
    let straight = leaf_of(&with_damage(store(base), hurt));
    for k in 1..SEATS {
        let mut life = base;
        let mut dmg = hurt;
        life.rotate_right(k);
        dmg.rotate_right(k);
        assert_eq!(
            leaf_of(&with_damage(store(life), dmg)),
            rotate(straight, k),
            "rotated by {k}: commander damage must rotate with the seats"
        );
    }
}

#[test]
fn commander_damage_lowers_a_seat_s_share() {
    let safe = leaf_of(&store([40, 40, 40, 40]));
    let hurt = leaf_of(&with_damage(store([40, 40, 40, 40]), [0, 0, 0, 20]));
    assert!(
        hurt[3] < safe[3],
        "20 commander damage did not lower seat 3's share: {safe:?} -> {hurt:?}"
    );
    assert!(hurt[3] > 0, "the seat is still in the game");
}

#[test]
fn a_higher_score_never_gets_a_smaller_share() {
    let low = leaf_of(&store([10, 20, 30, 40]));
    let high = leaf_of(&store([25, 20, 30, 40]));
    assert!(
        high[0] >= low[0],
        "seat 0's score rose, its share fell: {low:?} -> {high:?}"
    );
    for s in 1..SEATS {
        assert!(
            high[s] <= low[s],
            "seat {s} was pushed up by another's loss"
        );
    }
    // Equal scores share alike, whatever the seat.
    assert_eq!(shares([7; SEATS], 0b1111), [POT / 4; SEATS]);
    assert_eq!(shares([7; SEATS], 0b0111)[3], 0);
}

/// `value` is `value_with(.., Leaf::Plain)` on every hand-built store here.
#[test]
fn plain_is_value() {
    let stores = [
        store([10, 20, 30, 40]),
        with_damage(store([40, 40, 40, 40]), [0, 0, 0, 20]),
        {
            let mut g = store([5, 5, 5, 0]);
            g.header.seat_fields[LEFT] = 0b1000;
            g
        },
        {
            let mut g = store([10, 0, 0, 0]);
            g.header.seat_fields[LEFT] = 0b1110;
            g.header.seat_fields[WINNERS] = 0b0001;
            finish(&mut g);
            g
        },
    ];
    for (i, g) in stores.iter().enumerate() {
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let plain = value_with(g, &mut d, &NoProgram, &mut x, Leaf::Plain);
        assert_eq!(leaf_of(g), plain, "store {i}");
    }
}

/// The default config scores the played leaf (SRCH-FLIP1); `Leaf::default()` stays the plain formula.
#[test]
fn default_leaf_is_played() {
    assert_eq!(Config::DEFAULT.leaf, Leaf::Played);
    assert_eq!(Config::default().leaf, Leaf::Played);
    assert_eq!(Leaf::default(), Leaf::Plain);
}

/// LEAF-1: the two named formulas are weight rows, and the rows carry the
/// module's named weights.
#[test]
fn plain_and_played_are_weight_rows() {
    assert_eq!(Leaf::Plain.weights(), Weights::PLAIN);
    assert_eq!(Leaf::Played.weights(), Weights::PLAYED);
    let w = Weights::PLAYED;
    assert_eq!(Leaf::Weighted(w).weights(), w);
    assert_eq!(i64::from(Weights::PLAIN.hand), HAND_W);
    assert_eq!(i64::from(Weights::PLAIN.commander), -CMD_W);
    assert_eq!(i64::from(Weights::PLAIN.permanents), 1);
    assert_eq!(i64::from(Weights::PLAYED.permanents), PLAYED_W);
    assert_eq!(i64::from(Weights::PLAYED.mana), MANA_W);
    assert_eq!(Weights::PLAIN.mana, 0);
    assert_eq!(
        Weights {
            permanents: 1,
            mana: 0,
            ..Weights::PLAYED
        },
        Weights::PLAIN
    );
}

/// LEAF-1: `mix` is the weighted sum of the five signals, seat by seat, and a
/// row differs from another exactly by the signal whose weight moved.
#[test]
fn mix_is_the_weighted_sum() {
    let s = Signals {
        life: [40, 30, 20, 0],
        hand: [7, 0, 3, 1],
        permanents: [2, 5, 0, 1],
        stats: [4, 11, 0, 9],
        commander: [0, 6, 21, 0],
        stack: [1, 0, 2, 0],
        mana: [0; SEATS],
    };
    // life + 2 hand + permanents + stats - 2 commander, the plain formula.
    assert_eq!(mix(&s, Weights::PLAIN), [60, 34, -16, 12]);
    assert_eq!(mix(&s, Weights::PLAYED), [64, 44, -16, 14]);
    let no_hand = Weights {
        hand: 0,
        ..Weights::PLAIN
    };
    assert_eq!(mix(&s, no_hand), [46, 34, -22, 10]);
    // LEAF-3: both named rows weigh the stack 0; the counted row weighs a
    // spell there as the card in hand it was, and no mana source (C38a).
    assert_eq!(Weights::PLAYED.stack, 0);
    assert_eq!(i64::from(Weights::COUNTED.stack), HAND_W);
    assert_eq!(Weights::COUNTED.mana, 0);
    assert_eq!(mix(&s, Weights::COUNTED), [66, 44, -12, 14]);
    assert_eq!(mix(&Signals::default(), Weights::PLAYED), [0; SEATS]);
}

/// LEAF-1: a weighted leaf with a named row is that named leaf, bit for bit,
/// on every hand-built store here; and the signals read what the store holds.
#[test]
fn a_weighted_leaf_is_its_named_leaf() {
    let stores = [
        store([10, 20, 30, 40]),
        with_damage(store([40, 40, 40, 40]), [0, 0, 0, 20]),
        with_damage(store([-3, 1, 40, 17]), [5, 0, 9, 20]),
        {
            let mut g = store([5, 5, 5, 0]);
            g.header.seat_fields[LEFT] = 0b1000;
            g
        },
        {
            let mut g = store([10, 0, 0, 0]);
            g.header.seat_fields[LEFT] = 0b1110;
            g.header.seat_fields[WINNERS] = 0b0001;
            finish(&mut g);
            g
        },
    ];
    for (i, g) in stores.iter().enumerate() {
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        for (named, row) in [
            (Leaf::Plain, Weights::PLAIN),
            (Leaf::Played, Weights::PLAYED),
        ] {
            let a = value_with(g, &mut d, &NoProgram, &mut x, named);
            let b = value_with(g, &mut d, &NoProgram, &mut x, Leaf::Weighted(row));
            assert_eq!(a, b, "store {i}, {named:?}");
        }
    }
    let g = with_damage(store([-3, 1, 40, 17]), [5, 0, 9, 20]);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let s = signals(&g, &mut d, &NoProgram, &mut x);
    assert_eq!(s.life, [0, 1, 40, 17], "life is never below 0");
    assert_eq!(s.commander, [5, 0, 9, 20]);
    assert_eq!(s.hand, [0; SEATS]);
    assert_eq!(s.permanents, [0; SEATS]);
}

/// Deals a two-seat game on the four-seat layout (CR 103).
fn deal_two_seat() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(11));
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let deck = [1u16; 10];
    let decks: [&[u16]; 2] = [&deck, &deck];
    let setup = Setup {
        decks: &decks,
        life: 20,
        format: 0,
    };
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &NoProgram, &mut *x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    game::start(&mut cx, &setup).expect("two-seat start");
    (g, d)
}

/// CR 104.2a, 104.4a: at two seats on the four-seat layout, only the two seats
/// in the game are live; absent seats score zero and live shares sum to one pot.
#[test]
fn two_seat_hand_leaf_scores_only_in_game_seats() {
    let (mut g, mut d) = deal_two_seat();
    assert_eq!(g.header.seat_fields[N_SEATS], 2);
    let mut x = Box::new(Scratch::ZERO);
    for leaf in [Leaf::Plain, Leaf::Played] {
        let v = value_with(&g, &mut d, &NoProgram, &mut x, leaf);
        assert_eq!(v, [POT / 2, POT / 2, 0, 0], "dealt two-seat {leaf:?}: {v:?}");
    }
    let mut eval = Evaluator::default();
    let v = eval.value(&mut g, &mut d, &NoProgram, &mut x, 0);
    assert_eq!(v, [POT / 2, POT / 2, 0, 0], "dealt two-seat mix: {v:?}");

    // Unequal life mid-game: absent seats still score zero.
    let mut u = store([30, 10, 0, 0]);
    u.header.seat_fields[N_SEATS] = 2;
    let v = leaf_of(&u);
    assert_eq!((v[2], v[3]), (0, 0), "absent seats must score zero: {v:?}");
    assert!(v[0] > v[1] && v[1] > 0, "{v:?}");
    assert!((POT - 1..=POT).contains(&(v[0] + v[1])), "{v:?}");

    // Seat 1 leaves without GAME_OVER_FLAG: only one in-game seat left -> over.
    let mut one_left = store([20, 0, 0, 0]);
    one_left.header.seat_fields[N_SEATS] = 2;
    one_left.header.seat_fields[LEFT] = 0b0010;
    assert_eq!(leaf_of(&one_left), [POT, 0, 0, 0]);

    // Draw with both in-game seats live, and draw with both having left.
    let mut draw = store([10, 10, 0, 0]);
    draw.header.seat_fields[N_SEATS] = 2;
    finish(&mut draw);
    assert_eq!(leaf_of(&draw), [POT / 2, POT / 2, 0, 0]);
    draw.header.seat_fields[LEFT] = 0b0011;
    assert_eq!(leaf_of(&draw), [POT / 2, POT / 2, 0, 0]);
}

/// Four-seat leaf results stay byte-identical (both `n_seats = 4` and default `0`).
#[test]
fn four_seat_leaf_results_stay_byte_identical() {
    let cases = [
        (store([10, 20, 30, 40]), [7_630, 11_767, 18_148, 27_988]),
        (
            {
                let mut g = store([5, 5, 5, 0]);
                g.header.seat_fields[LEFT] = 0b1000;
                finish(&mut g);
                g
            },
            [POT / 3, POT / 3, POT / 3, 0],
        ),
        (
            {
                let mut g = store([0, -3, 0, 0]);
                g.header.seat_fields[LEFT] = 0b1111;
                finish(&mut g);
                g
            },
            [POT / 4; SEATS],
        ),
    ];
    for (i, (mut g, want)) in cases.into_iter().enumerate() {
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let z = leaf_of(&g);
        g.header.seat_fields[N_SEATS] = 4;
        let four = leaf_of(&g);
        assert_eq!(z, four, "case {i}: n_seats=0 vs n_seats=4");
        assert_eq!(four, want, "case {i}");
        assert_eq!(
            four,
            Evaluator::default().value(&mut g, &mut d, &NoProgram, &mut x, 0),
            "case {i}: mix matches plain on empty board"
        );
    }
}
