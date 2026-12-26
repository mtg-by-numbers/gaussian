//! Tables made by hand: abilities begun before their source leaves (CR 113.7a, 602.2b, 605.3a), open steps
//! that take plain sources or granted abilities away.

use gx_core::payment::board::Board;
use gx_core::payment::search::{Answer, Ask, Move, Next, Plan, Use, Why, search_next, search_real};
use gx_core::payment::table::{
    Goes, Made, Plain, Real, Row, Seat, State, Yield, Zone, flag,
};
use gx_state::event::mana;

use super::{B, C, G, R, U, W, empty_play, plain_key, run_case, w_word};

/// CR 605.3c + CR 113.6.
/// Obj 0 has Row 0: {1}, Pay 1 life: Add {G}{G} (no tap, own=Stays).
/// Obj 1 has Row 1: Sacrifice Obj 0: Add {W}.
/// Life = 2, pool = empty, total = {G}{G}{G}.
/// Under CR 605.3c & 113.6: Row 0 can be activated AT MOST ONCE before Obj 0 leaves (yielding {G}{G}).
/// Activating Row 0 TWICE after Obj 0 left violates CR 605.3c (cannot nest same mana ability) and CR 113.6.
/// Expected from Magic rules: No.
#[test]
fn begun_twice_after_source_left() {
    let mut seat = Seat::NONE;
    seat.objs = 2;
    seat.field = 0b11;
    seat.card = 0b11;
    seat.yields = 2;
    seat.add[0].words[0] = w_word(G, 2);
    seat.add[1].words[0] = w_word(W, 1);
    seat.fees = 1;
    seat.fee[0].pips[7] = 1;
    seat.picks = 1;
    seat.pick[0] = 0b01;
    seat.from[0] = Zone::Field as u8;
    seat.rows = 2;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        fee: 1,
        life: 1,
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 1,
        add: 2,
        pick: 1,
        n: 1,
        flags: (Goes::Yard as u8) << flag::PICKED,
        ..Row::default()
    };
    let state = State {
        field: 0b11,
        life: 2,
        ..State::default()
    };
    let play = empty_play([0, 0, 0, 0, 3, 0, 0, 0]);
    let (b, w, _) = run_case(&seat, &state, &play, false);
    assert_eq!(b, Answer::No);
    assert_eq!(w, Answer::No);
}

/// CR 601.2g-h, CR 122.2, CR 400.7.
/// Obj 0 has 1 counter (cell 1, left=1) and Row 0: {1}, Remove a counter from this permanent: Add {G}{G}.
/// Obj 1 has Row 1: Sacrifice Obj 0: Add {W}. Total = {G}{G}.
/// Under CR 601.2g-h & 122.2: sacrificing Obj 0 in 601.2g removes Obj 0 and its counters before 601.2h can remove one.
/// Expected: No. Where the cell is a limit on the turn (CR 602.5b), that stays: Yes.
#[test]
fn begun_removes_counter_after_source_left() {
    let mut seat = Seat::NONE;
    seat.objs = 2;
    seat.field = 0b11;
    seat.card = 0b11;
    seat.yields = 2;
    seat.add[0].words[0] = w_word(G, 2);
    seat.add[1].words[0] = w_word(W, 1);
    seat.fees = 1;
    seat.fee[0].pips[7] = 1;
    seat.picks = 1;
    seat.pick[0] = 0b01;
    seat.from[0] = Zone::Field as u8;
    seat.cells = 1;
    seat.rows = 2;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        fee: 1,
        cell: 1,
        uses: 1,
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 1,
        add: 2,
        pick: 1,
        n: 1,
        flags: (Goes::Yard as u8) << flag::PICKED,
        ..Row::default()
    };
    let mut state = State {
        field: 0b11,
        ..State::default()
    };
    state.left[0] = 1;
    let play = empty_play([0, 0, 0, 0, 2, 0, 0, 0]);
    for (turns, says) in [(0, Answer::No), (1, Answer::Yes)] {
        seat.turns = turns;
        let (b, w, _) = run_case(&seat, &state, &play, false);
        assert_eq!((b, w), (says, says), "{turns}");
    }
}

/// CR 113.6.
/// Obj 0 was on Field when Seat was built (seat.field = 1), but is ALREADY GONE in state (state.field = 0).
/// Row 0: {1}, Pay 1 life: Add {G}. Pool = {W}, life = 1, total = {G}.
/// Expected from Magic rules: No (Obj 0 is not on the battlefield when the question starts!).
#[test]
fn begun_source_already_gone_at_start() {
    let mut seat = Seat::NONE;
    seat.objs = 1;
    seat.field = 0b1;
    seat.yields = 1;
    seat.add[0].words[0] = w_word(G, 1);
    seat.fees = 1;
    seat.fee[0].pips[7] = 1;
    seat.rows = 1;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        fee: 1,
        life: 1,
        ..Row::default()
    };
    let mut state = State {
        field: 0, // already gone!
        life: 1,
        ..State::default()
    };
    assert!(state.add(w_word(W, 1)));
    let play = empty_play([0, 0, 0, 0, 1, 0, 0, 0]);
    let (b, w, _) = run_case(&seat, &state, &play, false);
    assert_eq!(b, Answer::No);
    assert_eq!(w, Answer::No);
}

/// An open step takes plain sources away: their mana was to be made before it.
/// (a) It destroys a plain {G} source and brings another untapped one: {G}{G} can be paid.
/// (b) Of two sources of {U} or {G}, two entries of one kind, it destroys the first and adds {R}: {G}{G}{R}
///     can be paid.
#[test]
fn an_open_step_takes_plain_sources_away() {
    struct Takes {
        /// The plain mana that is there after it, whatever was made before.
        new: Vec<Plain>,
        /// The entries of the question that stay, unless they were tapped.
        stays: Vec<usize>,
        adds: u32,
        depth: usize,
    }
    impl Real for Takes {
        fn make(
            &mut self,
            from: &Ask,
            (_, uses): (&[Move], &[Use]),
            way: u16,
            _: u8,
            to: &mut Board,
        ) -> Made {
            if way != 0 {
                return Made::NoWay;
            }
            *to = Board::NONE;
            (to.total, to.state.pool) = (from.play.total, from.state.pool);
            assert!(to.state.add(self.adds));
            let mut plain = self.new.clone();
            let float = |i: usize| {
                let mut all = uses.iter();
                all.any(|u| u.at == Use::FLOAT && usize::from(u.from) == i + 1)
            };
            for (i, p) in from.play.plain.iter().enumerate() {
                if float(i) && p.mask.count_ones() == 1 {
                    let ty = p.mask.trailing_zeros() as u16;
                    assert!(to.state.add(mana::word(p.key | ty << 8, p.n)));
                } else if float(i) || self.stays.contains(&i) {
                    // A unit whose type is open stands beside the plain mana.
                    plain.push(*p);
                }
            }
            to.plains = plain.len() as u8;
            to.plain[..plain.len()].copy_from_slice(&plain);
            self.depth += 1;
            Made::Yes
        }
        fn back(&mut self) {
            self.depth -= 1;
        }
    }

    let mut seat = Seat::NONE;
    seat.objs = 1;
    seat.field = 1;
    seat.rows = 1;
    seat.row[0] = Row {
        obj: 0,
        flags: flag::TAP | flag::OPEN,
        ..Row::default()
    };
    let state = State {
        field: 1,
        ..State::default()
    };

    let g_plain = Plain {
        key: mana::key(0, 0, mana::GENERIC),
        mask: 1 << G,
        n: 1,
    };
    let plain_a = [g_plain];
    let mut play_a = empty_play([0, 0, 0, 0, 2, 0, 0, 0]);
    play_a.plain = &plain_a;
    let ask_a = Ask {
        seat: &seat,
        state: &state,
        play: &play_a,
        taps_only: false,
    };
    let mut plan_a = Plan::EMPTY;
    let mut real_a = Takes {
        new: vec![g_plain],
        stays: vec![],
        adds: 0,
        depth: 0,
    };
    let told_a = search_real(&ask_a, &mut plan_a, &mut real_a);

    let ug_plain = Plain {
        key: mana::key(0, 0, mana::GENERIC),
        mask: (1 << U) | (1 << G),
        n: 1,
    };
    let plain_b = [ug_plain, ug_plain];
    let mut play_b = empty_play([0, 0, 0, 1, 2, 0, 0, 0]);
    play_b.plain = &plain_b;
    let ask_b = Ask {
        seat: &seat,
        state: &state,
        play: &play_b,
        taps_only: false,
    };
    let mut plan_b = Plan::EMPTY;
    let mut real_b = Takes {
        new: vec![],
        stays: vec![1],
        adds: w_word(R, 1),
        depth: 0,
    };
    let told_b = search_real(&ask_b, &mut plan_b, &mut real_b);

    assert_eq!(told_a.answer, Answer::Yes);
    assert_eq!(told_b.answer, Answer::Yes);
}

/// Obj 0 (slot 10) has a granted row ({1}: Add {G}{G}, no tap, own=Stays).
/// Obj 1 (slot 11) is OPEN: sacrifices the enchantment granting Obj 0 that ability and adds {W}.
/// After Obj 1, Obj 0 (slot 10) is STILL on `Field`, `{W}` is in pool, but Obj 0 no longer has the granted row!
/// Under CR 113.7a, 602.2b, 605.3a: begin Obj 0's ability before Obj 1, get {W} from Obj 1, pay {1} -> {G}{G}!
/// Expected: Yes or Limit(Open), never No.
#[test]
fn deep_lost_granted_begun_row_slot_still_on_field() {
    struct LoseGrant;
    impl Real for LoseGrant {
        fn make(&mut self, from: &Ask, _: (&[Move], &[Use]), way: u16, _: u8, to: &mut Board) -> Made {
            if way != 0 {
                return Made::NoWay;
            }
            let mut b = Board::NONE;
            b.total = from.play.total;
            b.seat.objs = 1;
            b.seat.slots[0] = 10; // Obj 0 is STILL on Field!
            b.seat.field = 1;
            b.state.field = 1;
            // Granted row is GONE from b.seat.row (b.seat.rows == 0)!
            assert!(b.state.add(w_word(W, 1)));
            *to = b;
            Made::Yes
        }
        fn back(&mut self) {}
    }
    let mut seat = Seat::NONE;
    seat.objs = 2;
    seat.slots[0] = 10;
    seat.slots[1] = 11;
    seat.field = 0b11;
    seat.yields = 1;
    seat.add[0].words[0] = w_word(G, 2);
    seat.fees = 1;
    seat.fee[0].pips[7] = 1;
    seat.rows = 2;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        fee: 1,
        ..Row::default()
    }; // begun=true!
    seat.row[1] = Row {
        obj: 1,
        flags: flag::TAP | flag::OPEN,
        ..Row::default()
    };
    let state = State {
        field: 0b11,
        ..State::default()
    };
    let play = empty_play([0, 0, 0, 0, 2, 0, 0, 0]);
    let ask = Ask {
        seat: &seat,
        state: &state,
        play: &play,
        taps_only: false,
    };
    let mut plan = Plan::EMPTY;
    let told = search_real(&ask, &mut plan, &mut LoseGrant);
    assert_ne!(told.answer, Answer::No);
}

/// Obj 0 (slot 10): "{1}: add {G}{G}", once a turn. Obj 1 (slot 11): `{T}`, sacrifice Obj 0: add {W}, an open
/// step. The first is begun, its source given up for the {W} that pays it, and gives {G}{G} (CR 113.7a, 602.2b,
/// 605.3a), once (CR 605.3c). So {G}{G} can be paid and {G}{G}{G} can't. Where the first one also taps
/// something as a cost, the new table does not keep it and nothing is known.
#[test]
fn what_an_open_step_gives_up_was_begun_before() {
    struct GivesUp;
    impl Real for GivesUp {
        fn make(
            &mut self,
            from: &Ask,
            (steps, _): (&[Move], &[Use]),
            way: u16,
            _: u8,
            to: &mut Board,
        ) -> Made {
            if way != 0 {
                return Made::NoWay;
            }
            *to = Board::NONE;
            to.total = from.play.total;
            assert!(to.state.add(w_word(W, 1)));
            to.begun_before(from, steps);
            Made::Yes
        }
        fn back(&mut self) {}
    }
    let mut seat = Seat::NONE;
    seat.objs = 2;
    seat.slots[0] = 10;
    seat.slots[1] = 11;
    seat.field = 0b11;
    seat.card = 0b11;
    seat.yields = 1;
    seat.add[0].words[0] = w_word(G, 2);
    seat.fees = 1;
    seat.fee[0].pips[7] = 1;
    seat.picks = 2;
    seat.pick = [0; 12];
    (seat.pick[0], seat.pick[1]) = (0b01, 0b10);
    seat.cells = 1;
    seat.turns = 1;
    seat.rows = 2;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        fee: 1,
        cell: 1,
        uses: 1,
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 1,
        pick: 1,
        n: 1,
        flags: flag::TAP | flag::OPEN | (Goes::Yard as u8) << flag::PICKED,
        ..Row::default()
    };
    let mut state = State {
        field: 0b11,
        ..State::default()
    };
    state.left[0] = 1;
    for (green, taps, says) in [
        (2, false, Answer::Yes),
        (3, false, Answer::No),
        (3, true, Answer::Limit(Why::Open)),
    ] {
        (seat.row[0].pick, seat.row[0].n) = if taps { (2, 1) } else { (0, 0) };
        let play = empty_play([0, 0, 0, 0, green, 0, 0, 0]);
        let ask = Ask {
            seat: &seat,
            state: &state,
            play: &play,
            taps_only: false,
        };
        let mut plan = Plan::EMPTY;
        let told = search_real(&ask, &mut plan, &mut GivesUp);
        assert_eq!(told.answer, says, "{green} {taps}");
    }
}

/// Obj 0 has two abilities: "Tap an untapped permanent you control, sacrifice this: add {W}", which can tap
/// Obj 0 itself, and "{W}: add {G}{G}". The second is begun, the first pays for it, and it gives {G}{G} (CR
/// 113.7a, 602.2b, 605.3a): that Obj 0 was tapped before it left says nothing of its other ability.
#[test]
fn a_source_tapped_and_given_up_had_its_other_ability_begun() {
    let mut seat = Seat::NONE;
    seat.objs = 1;
    seat.field = 0b1;
    seat.card = 0b1;
    seat.yields = 2;
    seat.add[0].words[0] = w_word(W, 1);
    seat.add[1].words[0] = w_word(G, 2);
    seat.fees = 1;
    seat.fee[0].pips[usize::from(W)] = 1;
    seat.picks = 1;
    seat.pick[0] = 0b1;
    seat.rows = 2;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        pick: 1,
        n: 1,
        flags: (Goes::Yard as u8) << flag::OWN,
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 0,
        ability: 1,
        add: 2,
        fee: 1,
        ..Row::default()
    };
    let state = State {
        field: 0b1,
        ..State::default()
    };
    for (green, says) in [(2, Answer::Yes), (3, Answer::No)] {
        let play = empty_play([0, 0, 0, 0, green, 0, 0, 0]);
        let (b, w, _) = run_case(&seat, &state, &play, false);
        assert_eq!((b, w), (says, says), "{green}");
    }
}

/// Obj 0 has "{2}: add {W}" and the same for each other color, or one ability for any color: Row 0 is all of
/// them, which does not say which, and Row 1 the one that is announced now. Obj 1 has "{B}, {T}, sacrifice Obj 0: add {C}{C}{C}". The pool is
/// {C}{C}{C} and the cost {W}{2}. With black announced now it is paid: {B}, then white is begun, then Obj 0 is
/// given up. With white announced now black would have to be made inside it. One ability is not begun again
/// before it has resolved (CR 605.3c), and two can be.
#[test]
fn an_ability_that_shares_a_row_with_one_under_way_is_not_known() {
    let mut seat = Seat::NONE;
    seat.objs = 2;
    seat.field = 0b11;
    seat.card = 0b11;
    seat.yields = 3;
    seat.add[0] = Yield {
        key: plain_key(0),
        mask: 0b11111,
        n: 1,
        ..Yield::default()
    };
    seat.add[2].words[0] = w_word(C, 3);
    seat.fees = 2;
    seat.fee[0].pips[7] = 2;
    seat.fee[1].pips[usize::from(B)] = 1;
    seat.picks = 1;
    seat.pick[0] = 0b01;
    seat.rows = 3;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        fee: 1,
        ..Row::default()
    };
    seat.row[2] = Row {
        obj: 1,
        add: 3,
        fee: 2,
        pick: 1,
        n: 1,
        flags: flag::TAP | (Goes::Yard as u8) << flag::PICKED,
        ..Row::default()
    };
    let mut state = State {
        field: 0b11,
        ..State::default()
    };
    assert!(state.add(w_word(C, 3)));
    let play = empty_play([1, 0, 0, 0, 0, 0, 0, 2]);
    for (ty, says) in [(W, Answer::Limit(Why::Open)), (B, Answer::Yes)] {
        seat.add[1] = Yield {
            mask: 1 << ty,
            ..seat.add[0]
        };
        seat.row[1] = Row {
            ability: ty,
            add: 2,
            ..seat.row[0]
        };
        let ask = Ask {
            seat: &seat,
            state: &state,
            play: &play,
            taps_only: false,
        };
        let next = Next {
            begun: &[0b010],
            beside: &[0b001],
            fresh: true,
            ..Next::NONE
        };
        assert_eq!(search_next(&ask, &next, None).answer, says, "{ty}");
    }
}
