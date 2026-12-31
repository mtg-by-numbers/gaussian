//! Tables made by hand, each at an edge that the dealt ones seldom or never have. What is expected was
//! worked out from the rules and the records before the search was asked.

use gx_core::payment::search::{Answer, Ask, Plan, search};
use gx_core::payment::table::{
    FEES, Fee, Goes, Own, Play, Row, Seat, State, Yield, Zone, flag, how,
};
use gx_state::event::mana;

use super::replay;

#[path = "hand/again.rs"]
mod again;
#[path = "hand/edges.rs"]
mod edges;
#[path = "hand/full.rs"]
mod full;
#[path = "hand/late.rs"]
mod late;
#[path = "hand/odd.rs"]
mod odd;

const W: u8 = 0;
const U: u8 = 1;
const B: u8 = 2;
const R: u8 = 3;
const G: u8 = 4;
const C: u8 = 5;

const fn plain_key(ty: u8) -> u16 {
    mana::key(0, ty, mana::GENERIC)
}

const fn snow_key(ty: u8) -> u16 {
    mana::key(0, ty, mana::SNOW | mana::GENERIC)
}

const fn restr_key(class: u8, ty: u8, attr: u8) -> u16 {
    mana::key(class, ty, attr)
}

const fn w_word(ty: u8, n: u8) -> u32 {
    mana::word(plain_key(ty), n)
}

/// The answers for the play without a plan and with one, and what became of the plan.
fn run_case(
    seat: &Seat,
    state: &State,
    play: &Play,
    taps_only: bool,
) -> (Answer, Answer, Option<Result<(), String>>) {
    let ask = Ask {
        seat,
        state,
        play,
        taps_only,
    };
    let mut plan = Plan::EMPTY;
    let with_plan = search(&ask, Some(&mut plan)).answer;
    let bare = search(&ask, None).answer;
    let rep = (with_plan == Answer::Yes).then(|| replay::replay(&ask, ask.state.field, &plan));
    (bare, with_plan, rep)
}

fn empty_play<'a>(total: [u8; 8]) -> Play<'a> {
    Play {
        total,
        admit: 0,
        fees: [0; FEES],
        plain: &[],
        life: 0,
        energy: 0,
        own: &[],
        sum: None,
        near: None,
        split: None,
        delve: 0,
        late: true,
        help: u64::MAX,
        most: u8::MAX,
        keep: 0,
    }
}

/// Object leaves Field to Yard via Row 0, then is exiled from Yard by Row 1.
/// Expected: Yes (valid plan).
#[test]
fn leave_field_then_exile_from_yard() {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 3;
    seat.field = 0b111;
    seat.card = 0b111;
    seat.yields = 2;
    seat.add[0].words[0] = w_word(G, 1);
    seat.add[1].words[0] = w_word(R, 1);
    seat.picks = 2;
    seat.pick[0] = 0b001;
    seat.from[0] = Zone::Field as u8;
    seat.pick[1] = 0b001;
    seat.from[1] = Zone::Yard as u8;
    seat.rows = 2;
    seat.row[0] = Row {
        obj: 1,
        add: 1,
        pick: 1,
        n: 1,
        flags: (Goes::Yard as u8) << flag::PICKED,
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 2,
        add: 2,
        pick: 2,
        n: 1,
        flags: (Goes::Away as u8) << flag::PICKED,
        ..Row::default()
    };
    let state = State {
        field: 0b111,
        ..State::default()
    };
    let play = empty_play([0, 0, 0, 1, 1, 0, 0, 0]);
    let (bare, with_plan, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(bare, Answer::Yes);
    assert_eq!(with_plan, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// Card cycles Field -> Yard -> Hand -> Yard, then pays delve.
/// Expected: Yes (valid plan).
#[test]
fn hand_to_yard_cycle_for_delve_and_pick() {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 3;
    seat.field = 0b111;
    seat.card = 0b111;
    seat.yields = 3;
    seat.add[0].words[0] = w_word(W, 1);
    seat.add[1].words[0] = w_word(U, 1);
    seat.add[2].words[0] = w_word(B, 1);
    seat.picks = 2;
    seat.pick[0] = 0b001;
    seat.from[0] = Zone::Yard as u8;
    seat.pick[1] = 0b001;
    seat.from[1] = Zone::Hand as u8;
    seat.cells = 2;
    seat.rows = 3;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        flags: (Goes::Yard as u8) << flag::OWN,
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 1,
        add: 2,
        pick: 1,
        n: 1,
        cell: 1,
        uses: 1,
        flags: (Goes::Hand as u8) << flag::PICKED,
        ..Row::default()
    };
    seat.row[2] = Row {
        obj: 2,
        add: 3,
        pick: 2,
        n: 1,
        cell: 2,
        uses: 1,
        flags: (Goes::Yard as u8) << flag::PICKED,
        ..Row::default()
    };
    let mut state = State {
        field: 0b111,
        ..State::default()
    };
    state.left[0] = 1;
    state.left[1] = 1;
    let mut play = empty_play([1, 1, 1, 0, 0, 0, 0, 1]);
    play.delve = 0b001;
    let (bare, with_plan, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(bare, Answer::Yes);
    assert_eq!(with_plan, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// Row 0 taps Obj 0 and sacrifices Obj 1; Obj 1 taps first for Row 1.
/// Expected: Yes (valid plan).
#[test]
fn row_uses_two_things_tap_and_pick() {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 2;
    seat.field = 0b11;
    seat.card = 0b11;
    seat.yields = 2;
    seat.add[0].words[0] = w_word(G, 2);
    seat.add[1].words[0] = w_word(R, 1);
    seat.picks = 1;
    seat.pick[0] = 0b10;
    seat.from[0] = Zone::Field as u8;
    seat.rows = 2;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        pick: 1,
        n: 1,
        flags: flag::TAP | ((Goes::Yard as u8) << flag::PICKED),
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 1,
        add: 2,
        flags: flag::TAP,
        ..Row::default()
    };
    let state = State {
        field: 0b11,
        ..State::default()
    };
    let play = empty_play([0, 0, 0, 1, 2, 0, 0, 0]);
    let (bare, with_plan, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(bare, Answer::Yes);
    assert_eq!(with_plan, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// Row 0 costs tap + 2 life + 1 energy; Row 1 costs tap + HURTS 3 life (must run after Row 0).
/// Expected: Yes (valid plan).
#[test]
fn tap_plus_life_and_energy_cost() {
    let mut seat = Seat::NONE;
    seat.key = 1;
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
        uses: 1,
        flags: flag::TAP | flag::ENERGY,
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 1,
        add: 2,
        life: 3,
        flags: flag::TAP | flag::HURTS,
        ..Row::default()
    };
    let state = State {
        field: 0b11,
        life: 2,
        energy: 1,
        ..State::default()
    };
    let play = empty_play([1, 1, 0, 0, 0, 0, 0, 0]);
    let (bare, with_plan, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(bare, Answer::Yes);
    assert_eq!(with_plan, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// Row whose own mana pays its own next fee (3 times, net +1 each time).
/// Expected: Yes (valid plan).
#[test]
fn self_funding_loop() {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 1;
    seat.field = 0b1;
    seat.yields = 1;
    seat.add[0].words[0] = w_word(G, 2);
    seat.fees = 1;
    seat.fee[0].pips[7] = 1;
    seat.cells = 1;
    seat.rows = 1;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        fee: 1,
        cell: 1,
        uses: 1,
        ..Row::default()
    };
    let mut state = State {
        field: 0b1,
        ..State::default()
    };
    state.left[0] = 3;
    assert!(state.add(w_word(W, 1)));
    let play = empty_play([0, 0, 0, 0, 4, 0, 0, 0]);
    let (bare, with_plan, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(bare, Answer::Yes);
    assert_eq!(with_plan, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// Hybrid fee {W/U} paid by restricted {U} that cannot pay the play's total.
/// Expected: Yes (valid plan).
#[test]
fn hybrid_fee_paid_by_either_half() {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 1;
    seat.field = 0b1;
    seat.yields = 1;
    seat.add[0].words[0] = w_word(R, 1);
    seat.fees = 1;
    seat.fee[0] = Fee {
        pips: [0; 8],
        either: (1 << W) | (1 << U),
        spare: 0,
    };
    seat.rows = 1;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        fee: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    let mut state = State {
        field: 0b1,
        ..State::default()
    };
    assert!(state.add(mana::word(restr_key(1, U, mana::GENERIC), 1)));
    let mut play = empty_play([0, 0, 0, 1, 0, 0, 0, 0]);
    play.fees[0] = 1 << 1;
    let (bare, with_plan, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(bare, Answer::Yes);
    assert_eq!(with_plan, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// how::SAME (2 of U/B/R) + how::DIFFERENT (3 of W/U/B/R/G) paying W U U U R.
/// Expected: Yes (valid plan).
#[test]
fn how_same_and_how_different() {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 2;
    seat.field = 0b11;
    seat.yields = 2;
    seat.add[0] = Yield {
        words: [0; 2],
        key: mana::key(0, 0, mana::GENERIC),
        mask: ((1 << U) | (1 << B) | (1 << R)) | how::SAME,
        n: 2,
    };
    seat.add[1] = Yield {
        words: [0; 2],
        key: mana::key(0, 0, mana::GENERIC),
        mask: ((1 << W) | (1 << U) | (1 << B) | (1 << R) | (1 << G)) | how::DIFFERENT,
        n: 3,
    };
    seat.rows = 2;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 1,
        add: 2,
        flags: flag::TAP,
        ..Row::default()
    };
    let state = State {
        field: 0b11,
        ..State::default()
    };
    let play = empty_play([1, 3, 0, 1, 0, 0, 0, 0]);
    let (bare, with_plan, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(bare, Answer::Yes);
    assert_eq!(with_plan, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// how::SAME (2 of W/U) cannot pay W U.
/// Expected: No.
#[test]
fn how_same_unpayable_split() {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 1;
    seat.field = 0b1;
    seat.yields = 1;
    seat.add[0] = Yield {
        words: [0; 2],
        key: mana::key(0, 0, mana::GENERIC),
        mask: ((1 << W) | (1 << U)) | how::SAME,
        n: 2,
    };
    seat.rows = 1;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    let state = State {
        field: 0b1,
        ..State::default()
    };
    let play = empty_play([1, 1, 0, 0, 0, 0, 0, 0]);
    let (bare, with_plan, _) = run_case(&seat, &state, &play, false);
    assert_eq!(bare, Answer::No);
    assert_eq!(with_plan, Answer::No);
}

/// Non-snow non-generic restricted {C} pays Row 1's fee {C}, which produces snow {W} for {S}.
/// Expected: Yes (valid plan).
#[test]
fn snow_and_restricted_filter_chain() {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 2;
    seat.field = 0b11;
    seat.yields = 2;
    seat.add[0].words[0] = mana::word(restr_key(1, C, 0), 1);
    seat.add[1].words[0] = mana::word(snow_key(W), 1);
    seat.fees = 1;
    seat.fee[0].pips[usize::from(C)] = 1;
    seat.rows = 2;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 1,
        add: 2,
        fee: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    let state = State {
        field: 0b11,
        ..State::default()
    };
    let mut play = empty_play([0, 0, 0, 0, 0, 0, 1, 0]);
    play.fees[0] = 1 << 1;
    let (bare, with_plan, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(bare, Answer::Yes);
    assert_eq!(with_plan, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// Single Yield adding 200 W + 200 U (400 mana > 255); total asks for 200 W + 200 U.
/// Expected: Yes (valid plan).
#[test]
fn ahead_net_clamped_at_255() {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 1;
    seat.field = 0b1;
    seat.yields = 1;
    seat.add[0].words = [w_word(W, 200), w_word(U, 200)];
    seat.rows = 1;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    let state = State {
        field: 0b1,
        ..State::default()
    };
    let play = empty_play([200, 200, 0, 0, 0, 0, 0, 0]);
    let (bare, with_plan, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(bare, Answer::Yes, "ahead.rs clamped Gives::net at 255");
    assert_eq!(with_plan, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// Cell with s.left[0] == 255 (255 or more, never decrements in step.rs) and r.uses == 250.
/// Needs 17 activations (<= STEPS=32) for 17 W.
/// Expected: Yes (valid plan).
#[test]
fn ahead_many_div_uses_on_unlimited_cell() {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 1;
    seat.field = 0b1;
    seat.yields = 1;
    seat.add[0].words[0] = w_word(W, 1);
    seat.cells = 1;
    seat.rows = 1;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        cell: 1,
        uses: 250,
        ..Row::default()
    };
    let mut state = State {
        field: 0b1,
        ..State::default()
    };
    state.left[0] = u8::MAX;
    let play = empty_play([17, 0, 0, 0, 0, 0, 0, 0]);
    let (bare, with_plan, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(bare, Answer::Yes, "ahead.rs computed MANY/250 = 16 < 17");
    assert_eq!(with_plan, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// Row picks 2 objects to sac for 3 G; play.own sacs 1 of the same 3 objects.
/// Expected: Yes (valid plan).
#[test]
fn ahead_pick_two_plus_own_away() {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 3;
    seat.field = 0b111;
    seat.card = 0b111;
    seat.yields = 1;
    seat.add[0].words[0] = w_word(G, 3);
    seat.picks = 1;
    seat.pick[0] = 0b111;
    seat.from[0] = Zone::Field as u8;
    seat.rows = 1;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        pick: 1,
        n: 2,
        flags: (Goes::Yard as u8) << flag::PICKED,
        ..Row::default()
    };
    let state = State {
        field: 0b111,
        ..State::default()
    };
    let own = [Own {
        set: 0b111,
        from: Zone::Field,
        n: 1,
        goes: Goes::Yard,
    }];
    let mut play = empty_play([0, 0, 0, 0, 3, 0, 0, 0]);
    play.own = &own;
    let (bare, with_plan, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(bare, Answer::Yes);
    assert_eq!(with_plan, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// Two identical objects, Obj 0 is tapped, Obj 1 is untapped.
/// Expected: Yes (valid plan).
#[test]
fn like_one_tapped_one_untapped() {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 2;
    seat.field = 0b11;
    seat.yields = 1;
    seat.add[0].words[0] = w_word(W, 1);
    seat.rows = 2;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 1,
        add: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    let state = State {
        field: 0b11,
        tapped: 0b01,
        ..State::default()
    };
    let play = empty_play([1, 0, 0, 0, 0, 0, 0, 0]);
    let (bare, with_plan, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(bare, Answer::Yes);
    assert_eq!(with_plan, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// Objs 0 and 1 have identical rows, but only Obj 1 is picked by Row 2.
/// Expected: Yes (valid plan).
#[test]
fn like_one_picked_by_other_cost() {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 3;
    seat.field = 0b111;
    seat.card = 0b111;
    seat.yields = 2;
    seat.add[0].words[0] = w_word(W, 1);
    seat.add[1].words[0] = w_word(U, 1);
    seat.picks = 1;
    seat.pick[0] = 0b010;
    seat.from[0] = Zone::Field as u8;
    seat.rows = 3;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        flags: (Goes::Yard as u8) << flag::OWN,
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 1,
        add: 1,
        flags: (Goes::Yard as u8) << flag::OWN,
        ..Row::default()
    };
    seat.row[2] = Row {
        obj: 2,
        add: 2,
        pick: 1,
        n: 1,
        flags: (Goes::Yard as u8) << flag::PICKED,
        ..Row::default()
    };
    let state = State {
        field: 0b111,
        ..State::default()
    };
    let play = empty_play([1, 1, 0, 0, 0, 0, 0, 0]);
    let (bare, with_plan, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(bare, Answer::Yes);
    assert_eq!(with_plan, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// Objs 0 and 1 have identical sac rows, but only Obj 0 fits play.own.
/// Expected: Yes (valid plan).
#[test]
fn like_one_needed_by_own_cost() {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 2;
    seat.field = 0b11;
    seat.card = 0b11;
    seat.yields = 1;
    seat.add[0].words[0] = w_word(W, 1);
    seat.rows = 2;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        flags: (Goes::Yard as u8) << flag::OWN,
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 1,
        add: 1,
        flags: (Goes::Yard as u8) << flag::OWN,
        ..Row::default()
    };
    let state = State {
        field: 0b11,
        ..State::default()
    };
    let own = [Own {
        set: 0b01,
        from: Zone::Field,
        n: 1,
        goes: Goes::Yard,
    }];
    let mut play = empty_play([1, 0, 0, 0, 0, 0, 0, 0]);
    play.own = &own;
    let (bare, with_plan, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(bare, Answer::Yes);
    assert_eq!(with_plan, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// Obj 0 gives non-snow W, Obj 1 gives snow W; play.own taps one of them, total needs {S}.
/// Expected: Yes (valid plan).
#[test]
fn like_one_gives_snow() {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 2;
    seat.field = 0b11;
    seat.yields = 2;
    seat.add[0].words[0] = w_word(W, 1);
    seat.add[1].words[0] = mana::word(snow_key(W), 1);
    seat.rows = 2;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 1,
        add: 2,
        flags: flag::TAP,
        ..Row::default()
    };
    let state = State {
        field: 0b11,
        ..State::default()
    };
    let own = [Own {
        set: 0b11,
        from: Zone::Field,
        n: 1,
        goes: Goes::Stays,
    }];
    let mut play = empty_play([0, 0, 0, 0, 0, 0, 1, 0]);
    play.own = &own;
    let (bare, with_plan, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(bare, Answer::Yes);
    assert_eq!(with_plan, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// "{B}, pay 1 life: {B}" with 100 life, and a pool of one {B} of `had` that may pay for abilities. The play costs {B}.
fn swap(had: u16, total: [u8; 8]) -> (Answer, Answer, Option<Result<(), String>>) {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 1;
    seat.field = 0b1;
    seat.yields = 1;
    seat.add[0].words[0] = w_word(B, 1);
    seat.fees = 1;
    seat.fee[0].pips[usize::from(B)] = 1;
    seat.rows = 1;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        fee: 1,
        life: 1,
        ..Row::default()
    };
    let mut state = State {
        field: 0b1,
        life: 100,
        ..State::default()
    };
    assert!(state.add(mana::word(had, 1)));
    let mut play = empty_play(total);
    play.fees[0] = 1 << 1;
    run_case(&seat, &state, &play, false)
}

/// Mana changed for its like, once for each life, wins nothing: the search ends with a no and not at its limit.
#[test]
fn mana_is_not_changed_for_its_like() {
    let (bare, with_plan, _) = swap(plain_key(B), [0, 0, 1, 1, 0, 0, 0, 0]);
    assert_eq!((bare, with_plan), (Answer::No, Answer::No));
}

/// The same change is made where the mana had could pay for abilities alone (CR 106.6); snow mana pays
/// as it is.
#[test]
fn mana_for_abilities_is_changed_for_mana_that_pays_a_spell() {
    let one = [0, 0, 1, 0, 0, 0, 0, 0];
    assert_eq!(swap(restr_key(1, B, 0), one), (Answer::Yes, Answer::Yes, Some(Ok(()))));
    assert_eq!(swap(snow_key(B), one), (Answer::Yes, Answer::Yes, Some(Ok(()))));
}
