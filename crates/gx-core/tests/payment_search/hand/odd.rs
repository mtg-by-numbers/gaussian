//! Tables made by hand of what the dealer never makes: four parts, fees and types at once, creature types,
//! life below 0, a full table.

use gx_core::mana::typed;
use gx_core::payment::search::{Answer, Why};
use gx_core::payment::table::{Goes, Own, Plain, Row, Seat, State, Yield, Zone, flag, how};
use gx_state::event::mana;

use super::{B, C, G, R, U, W, empty_play, run_case, w_word};

/// New field Play::keep: tapping is allowed, sacrificing is forbidden.
/// Expected: {W} -> Yes, {W}{W} -> No.
#[test]
fn play_keep_prevents_sac_allows_tap() {
    let mut seat = Seat::NONE;
    seat.objs = 1;
    seat.field = 1;
    seat.card = 1;
    seat.yields = 2;
    seat.add[0].words[0] = w_word(W, 1);
    seat.add[1].words[0] = w_word(W, 2);
    seat.rows = 2;
    seat.row[0] = Row {
        obj: 0,
        ability: 0,
        add: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 0,
        ability: 1,
        add: 2,
        flags: (Goes::Yard as u8) << flag::OWN,
        ..Row::default()
    };
    let state = State {
        field: 1,
        ..State::default()
    };

    let mut play1 = empty_play([1, 0, 0, 0, 0, 0, 0, 0]);
    play1.keep = 1;
    let (b, w, rep) = run_case(&seat, &state, &play1, false);
    assert_eq!(b, Answer::Yes);
    assert_eq!(w, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));

    let mut play2 = empty_play([2, 0, 0, 0, 0, 0, 0, 0]);
    play2.keep = 1;
    let (b, w, _) = run_case(&seat, &state, &play2, false);
    assert_eq!(b, Answer::No);
    assert_eq!(w, Answer::No);
}

/// All 5 colors (WUBRG) + how::DIFFERENT with n=4 + Plain with n=2, spent=1.
/// Expected from rules: Yes (valid plan).
#[test]
fn five_color_wubrg_and_how_different_4() {
    let mut seat = Seat::NONE;
    seat.objs = 1;
    seat.field = 1;
    seat.yields = 1;
    seat.add[0] = Yield {
        words: [0; 2],
        key: mana::key(0, 0, mana::GENERIC),
        mask: 0b011111 | how::DIFFERENT, // W U B R G
        n: 4,
    };
    seat.rows = 1;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    let mut state = State {
        field: 1,
        ..State::default()
    };
    state.spent[0] = 1;
    let plain = [Plain {
        key: mana::key(0, 0, mana::GENERIC),
        mask: 0b011111,
        n: 2, // 1 left after spent[0]=1
    }];
    let mut play = empty_play([1, 1, 1, 1, 1, 0, 0, 0]); // W U B R G
    play.plain = &plain;
    let (b, w, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(b, Answer::Yes);
    assert_eq!(w, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// Changeling (ALL bit 127), off-battlefield creature ability (SPELL|ABILITY), and NO_TYPE (CR 106.5).
/// Expected: Changeling Yes; off-bf with OF_TYPE_ABILITY Yes, with OF_TYPE|OF_TYPE_ABILITY No; NO_TYPE No.
#[test]
fn changeling_off_bf_ability_and_no_type() {
    // (a) Changeling paid by OF_TYPE rank 42
    let mut st = State::default();
    assert!(st.add(mana::word(
        mana::key(42, G, mana::OF_TYPE | mana::GENERIC),
        1
    )));
    let mut play_ch = empty_play([0, 0, 0, 0, 1, 0, 0, 0]);
    play_ch.admit = typed::bits([], true, Some(typed::SPELL)).unwrap();
    let (b, w, rep) = run_case(&Seat::NONE, &st, &play_ch, false);
    assert_eq!(b, Answer::Yes);
    assert_eq!(w, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));

    // (b) Off-battlefield creature ability (SPELL | ABILITY both set)
    let off_admit = typed::bits([7], false, Some(typed::ABILITY)).unwrap() | (1u128 << typed::SPELL);
    let mut st_any = State::default();
    assert!(st_any.add(mana::word(
        mana::key(7, W, mana::OF_TYPE_ABILITY | mana::GENERIC),
        1
    )));
    let mut play_off = empty_play([1, 0, 0, 0, 0, 0, 0, 0]);
    play_off.admit = off_admit;
    let (b, w, rep) = run_case(&Seat::NONE, &st_any, &play_off, false);
    assert_eq!(b, Answer::Yes);
    assert_eq!(w, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));

    let mut st_bf_only = State::default();
    assert!(st_bf_only.add(mana::word(
        mana::key(7, W, mana::OF_TYPE | mana::OF_TYPE_ABILITY | mana::GENERIC),
        1
    )));
    let (b, w, _) = run_case(&Seat::NONE, &st_bf_only, &play_off, false);
    assert_eq!(b, Answer::No);
    assert_eq!(w, Answer::No);

    // (c) mana::NO_TYPE (CR 106.5) pays nothing, not even generic {1}
    let mut st_nt = State::default();
    assert!(st_nt.add(mana::word(mana::key(0, mana::NO_TYPE, mana::GENERIC), 1)));
    let play_gen = empty_play([0, 0, 0, 0, 0, 0, 0, 1]);
    let (b, w, _) = run_case(&Seat::NONE, &st_nt, &play_gen, false);
    assert_eq!(b, Answer::No);
    assert_eq!(w, Answer::No);
}

/// seat.full != 0 when plain mana already pays (Yes) vs needs a missing row (Limit(Table)).
#[test]
fn seat_full_plain_pays_vs_needs_row() {
    let mut seat = Seat::NONE;
    seat.full = 1;
    let state = State::default();
    let plain = [Plain {
        key: mana::key(0, 0, mana::GENERIC),
        mask: 1 << W,
        n: 1,
    }];

    let mut play1 = empty_play([1, 0, 0, 0, 0, 0, 0, 0]);
    play1.plain = &plain;
    let (b, w, rep) = run_case(&seat, &state, &play1, false);
    assert_eq!(b, Answer::Yes);
    assert_eq!(w, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));

    let mut play2 = empty_play([2, 0, 0, 0, 0, 0, 0, 0]);
    play2.plain = &plain;
    let (b, w, _) = run_case(&seat, &state, &play2, false);
    assert_eq!(b, Answer::Limit(Why::Table));
    assert_eq!(w, Answer::Limit(Why::Table));
}

/// Plain n>1 with spent>0, pool cell count>1, 4 distinct fees (FEES=4), 4 Own parts (OWN=4).
/// Expected: Yes when exact, No when 1 short.
#[test]
fn plain_spent_4_fees_4_own() {
    let mut seat = Seat::NONE;
    seat.objs = 6;
    seat.field = 0b001111; // 0..3 on Field
    seat.hand = 0b010000; // 4 in Hand
    seat.yard = 0b100000; // 5 in Yard
    seat.card = 0b111111;
    seat.yields = 4;
    seat.add[0].words[0] = w_word(U, 1);
    seat.add[1].words[0] = w_word(B, 1);
    seat.add[2].words[0] = w_word(R, 1);
    seat.add[3].words[0] = w_word(C, 1);
    seat.fees = 4;
    seat.fee[0].pips[usize::from(W)] = 1;
    seat.fee[1].pips[usize::from(U)] = 1;
    seat.fee[2].pips[usize::from(B)] = 1;
    seat.fee[3].pips[usize::from(R)] = 1;
    seat.rows = 4;
    for i in 0u8..4 {
        seat.row[usize::from(i)] = Row {
            obj: i,
            add: i + 1,
            fee: i + 1,
            flags: flag::TAP,
            ..Row::default()
        };
    }
    let mut state = State {
        field: seat.field,
        hand: seat.hand,
        yard: seat.yard,
        ..State::default()
    };
    state.spent[0] = 3; // 2 of 5 plain W left
    assert!(state.add(w_word(G, 2))); // pool count > 1
    let plain = [Plain {
        key: mana::key(0, 0, mana::GENERIC),
        mask: 1 << W,
        n: 5,
    }];
    // 4 Own parts: tap obj 0 (wait: obj 0 tapped for Row 0! So tap? Make own tap obj 3? Obj 3 tapped too!
    // Use 4 non-conflicting parts: sac obj 0 (Field), sac obj 1 (Field), discard obj 4 (Hand), exile obj 5 (Yard)).
    let own = [
        Own {
            set: 0b000001,
            from: Zone::Field,
            n: 1,
            goes: Goes::Yard,
        },
        Own {
            set: 0b000010,
            from: Zone::Field,
            n: 1,
            goes: Goes::Away,
        },
        Own {
            set: 0b010000,
            from: Zone::Hand,
            n: 1,
            goes: Goes::Yard,
        },
        Own {
            set: 0b100000,
            from: Zone::Yard,
            n: 1,
            goes: Goes::Away,
        },
    ];
    // Start: 2 plain W + 2 pool G. Chain Row0 (W->U) -> Row1 (U->B) -> Row2 (B->R) -> Row3 (R->C) uses 1 W, leaves 1 W + 2 G + 1 C.
    let mut play_ok = empty_play([1, 0, 0, 0, 2, 1, 0, 0]);
    play_ok.plain = &plain;
    play_ok.own = &own;
    let (b, w, rep) = run_case(&seat, &state, &play_ok, false);
    assert_eq!(b, Answer::Yes);
    assert_eq!(w, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));

    let mut play_no = empty_play([2, 0, 0, 0, 2, 1, 0, 0]); // needs 1 more W than spent leaves
    play_no.plain = &plain;
    play_no.own = &own;
    let (b, w, _) = run_case(&seat, &state, &play_no, false);
    assert_eq!(b, Answer::No);
    assert_eq!(w, Answer::No);
}

/// Reusable fee-only filter (no tap, no cell, no life) + cycle termination.
/// Expected: {B}{B}{B} -> Yes; cycle {W}<->{U} for {R} -> No.
#[test]
fn reusable_filter_and_cycle_termination() {
    let mut seat = Seat::NONE;
    seat.objs = 1;
    seat.field = 1;
    seat.yields = 1;
    seat.add[0].words[0] = w_word(B, 1);
    seat.fees = 1;
    seat.fee[0].pips[7] = 1; // {1}
    seat.rows = 1;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        fee: 1,
        ..Row::default()
    };
    let mut state = State {
        field: 1,
        ..State::default()
    };
    assert!(state.add(w_word(W, 3)));
    let play = empty_play([0, 0, 3, 0, 0, 0, 0, 0]);
    let (b, w, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(b, Answer::Yes);
    assert_eq!(w, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));

    // Cycle {W}->{U} and {U}->{W}, asking for {R}
    let mut seat2 = Seat::NONE;
    seat2.objs = 2;
    seat2.field = 0b11;
    seat2.yields = 2;
    seat2.add[0].words[0] = w_word(U, 1);
    seat2.add[1].words[0] = w_word(W, 1);
    seat2.fees = 2;
    seat2.fee[0].pips[usize::from(W)] = 1;
    seat2.fee[1].pips[usize::from(U)] = 1;
    seat2.rows = 2;
    seat2.row[0] = Row {
        obj: 0,
        add: 1,
        fee: 1,
        ..Row::default()
    };
    seat2.row[1] = Row {
        obj: 1,
        add: 2,
        fee: 2,
        ..Row::default()
    };
    let mut st2 = State {
        field: 0b11,
        ..State::default()
    };
    assert!(st2.add(w_word(W, 1)));
    let play_r = empty_play([0, 0, 0, 1, 0, 0, 0, 0]);
    let (b, w, _) = run_case(&seat2, &st2, &play_r, false);
    assert_eq!(b, Answer::No);
    assert_eq!(w, Answer::No);
}

/// Negative starting life (CR 119.4) and play.energy >= 2.
/// Expected: HURTS at -5 life -> Yes; life cost at -5 life -> No; energy 4 >= 1+3 -> Yes; energy 4 < 2+3 -> No.
#[test]
fn negative_starting_life_and_multi_energy() {
    let mut seat = Seat::NONE;
    seat.objs = 2;
    seat.field = 0b11;
    seat.yields = 2;
    seat.add[0].words[0] = w_word(W, 1);
    seat.add[1].words[0] = w_word(U, 1);
    seat.rows = 2;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        life: 2,
        flags: flag::TAP | flag::HURTS,
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 1,
        add: 2,
        life: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    let state = State {
        field: 0b11,
        life: -5,
        ..State::default()
    };

    let (b, w, rep) = run_case(&seat, &state, &empty_play([1, 0, 0, 0, 0, 0, 0, 0]), false);
    assert_eq!(b, Answer::Yes);
    assert_eq!(w, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));

    let (b, w, _) = run_case(&seat, &state, &empty_play([0, 1, 0, 0, 0, 0, 0, 0]), false);
    assert_eq!(b, Answer::No);
    assert_eq!(w, Answer::No);

    // Multi-energy: state.energy = 4, play.energy = 3
    let mut seat_e = Seat::NONE;
    seat_e.objs = 2;
    seat_e.field = 0b11;
    seat_e.yields = 2;
    seat_e.add[0].words[0] = w_word(W, 1);
    seat_e.add[1].words[0] = w_word(W, 2);
    seat_e.rows = 2;
    seat_e.row[0] = Row {
        obj: 0,
        add: 1,
        uses: 1,
        flags: flag::TAP | flag::ENERGY,
        ..Row::default()
    };
    seat_e.row[1] = Row {
        obj: 1,
        add: 2,
        uses: 2,
        flags: flag::TAP | flag::ENERGY,
        ..Row::default()
    };
    let st_e = State {
        field: 0b11,
        energy: 4,
        ..State::default()
    };

    let mut play_e1 = empty_play([1, 0, 0, 0, 0, 0, 0, 0]);
    play_e1.energy = 3;
    let (b, w, rep) = run_case(&seat_e, &st_e, &play_e1, false);
    assert_eq!(b, Answer::Yes);
    assert_eq!(w, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));

    let mut play_e2 = empty_play([2, 0, 0, 0, 0, 0, 0, 0]);
    play_e2.energy = 3;
    let (b, w, _) = run_case(&seat_e, &st_e, &play_e2, false);
    assert_eq!(b, Answer::No);
    assert_eq!(w, Answer::No);
}

/// Row with BOTH life and energy, and shared cell across two DIFFERENT objects with different `uses`.
#[test]
fn life_plus_energy_and_shared_cell_across_objects() {
    let mut seat = Seat::NONE;
    seat.objs = 1;
    seat.field = 1;
    seat.yields = 1;
    seat.add[0].words[0] = w_word(W, 1);
    seat.rows = 1;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        life: 1,
        uses: 1,
        flags: flag::TAP | flag::ENERGY,
        ..Row::default()
    };
    let mut st = State {
        field: 1,
        life: 1,
        energy: 1,
        ..State::default()
    };
    let play = empty_play([1, 0, 0, 0, 0, 0, 0, 0]);
    let (b, w, rep) = run_case(&seat, &st, &play, false);
    assert_eq!(b, Answer::Yes);
    assert_eq!(w, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));

    st.energy = 0;
    let (b, w, _) = run_case(&seat, &st, &play, false);
    assert_eq!(b, Answer::No);
    assert_eq!(w, Answer::No);

    // Shared cell across two DIFFERENT objects with uses=1 and uses=2, left=2.
    let mut seat2 = Seat::NONE;
    seat2.objs = 2;
    seat2.field = 0b11;
    seat2.yields = 2;
    seat2.add[0].words[0] = w_word(W, 1);
    seat2.add[1].words[0] = w_word(U, 2);
    seat2.cells = 1;
    seat2.rows = 2;
    seat2.row[0] = Row {
        obj: 0,
        add: 1,
        cell: 1,
        uses: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    seat2.row[1] = Row {
        obj: 1,
        add: 2,
        cell: 1,
        uses: 2,
        flags: flag::TAP,
        ..Row::default()
    };
    let mut st2 = State {
        field: 0b11,
        ..State::default()
    };
    st2.left[0] = 2;
    let (b, w, rep) = run_case(&seat2, &st2, &empty_play([0, 2, 0, 0, 0, 0, 0, 0]), false);
    assert_eq!(b, Answer::Yes);
    assert_eq!(w, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));

    let (b, w, _) = run_case(&seat2, &st2, &empty_play([1, 2, 0, 0, 0, 0, 0, 0]), false);
    assert_eq!(b, Answer::No);
    assert_eq!(w, Answer::No);
}

/// Two objects with private counter cells holding different counts (0 vs 1).
/// Expected: Yes (valid plan).
#[test]
fn like_private_cells_different_counts() {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 2;
    seat.field = 0b11;
    seat.yields = 1;
    seat.add[0].words[0] = w_word(W, 1);
    seat.cells = 2;
    seat.rows = 2;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        cell: 1,
        uses: 1,
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 1,
        add: 1,
        cell: 2,
        uses: 1,
        ..Row::default()
    };
    let mut state = State {
        field: 0b11,
        ..State::default()
    };
    state.left[0] = 0;
    state.left[1] = 1;
    let play = empty_play([1, 0, 0, 0, 0, 0, 0, 0]);
    let (bare, with_plan, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(bare, Answer::Yes);
    assert_eq!(with_plan, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}
