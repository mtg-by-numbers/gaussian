//! Tables made by hand: one ability with two rows, one of a kind that had left before the question, and what
//! an open step changes that the mana does not show.

use gx_core::payment::board::Board;
use gx_core::payment::search::{Answer, Ask, Move, Plan, Use, Why, search_real};
use gx_core::payment::table::{Goes, Made, Plain, Real, Row, Seat, State, Yield, Zone, flag, how};
use gx_state::event::mana;

use super::{B, C, G, R, U, W, empty_play, run_case, w_word};

/// "Pay {W} or give this up: add {W}{G}", twice for {G}{G}: the second use would be begun before the first
/// one, and before that has resolved (CR 605.3c).
#[test]
fn one_ability_is_not_begun_again_by_its_other_row() {
    let mut seat = Seat::NONE;
    seat.objs = 1;
    seat.field = 0b1;
    seat.card = 0b1;
    seat.yields = 1;
    seat.add[0].words = [w_word(W, 1), w_word(G, 1)];
    seat.fees = 1;
    seat.fee[0].pips[usize::from(W)] = 1;
    seat.rows = 2;
    seat.row[0] = Row {
        obj: 0,
        ability: 0,
        add: 1,
        fee: 1,
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 0,
        ability: 0,
        add: 1,
        flags: (Goes::Yard as u8) << flag::OWN,
        ..Row::default()
    };
    let state = State {
        field: 0b1,
        ..State::default()
    };
    let play = empty_play([0, 0, 0, 0, 2, 0, 0, 0]);
    let (b, w, _) = run_case(&seat, &state, &play, false);
    assert_eq!((b, w), (Answer::No, Answer::No));
}

/// Two of a kind, "{W}: add {R}{R}" and "exile this: add {W}". One had left before the question; the other
/// one is begun, then exiled for its cost.
#[test]
fn one_that_left_before_the_question_is_not_like_one_that_is_there() {
    let mut seat = Seat::NONE;
    seat.objs = 2;
    seat.field = 0b11;
    seat.yields = 2;
    seat.add[0].words[0] = w_word(R, 2);
    seat.add[1].words[0] = w_word(W, 1);
    seat.fees = 1;
    seat.fee[0].pips[usize::from(W)] = 1;
    seat.rows = 4;
    seat.row[0] = Row {
        obj: 0,
        ability: 0,
        add: 1,
        fee: 1,
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 0,
        ability: 1,
        add: 2,
        flags: (Goes::Away as u8) << flag::OWN,
        ..Row::default()
    };
    seat.row[2] = Row {
        obj: 1,
        ability: 0,
        add: 1,
        fee: 1,
        ..Row::default()
    };
    seat.row[3] = Row {
        obj: 1,
        ability: 1,
        add: 2,
        flags: (Goes::Away as u8) << flag::OWN,
        ..Row::default()
    };
    let state = State {
        field: 0b10,
        ..State::default()
    };
    let play = empty_play([0, 0, 0, 2, 0, 0, 0, 0]);
    let (b, w, rep) = run_case(&seat, &state, &play, false);
    assert_eq!((b, w), (Answer::Yes, Answer::Yes));
    assert_eq!(rep, Some(Ok(())));
}

/// An open step gives another object "{1}: add {B}" in place of its "{1}: add {G}{G}", which can have been
/// begun before (CR 113.7a).
#[test]
fn an_open_step_that_changes_what_an_ability_adds() {
    struct Other;
    impl Real for Other {
        fn make(
            &mut self,
            from: &Ask,
            _: (&[Move], &[Use]),
            way: u16,
            _: u8,
            to: &mut Board,
        ) -> Made {
            if way != 0 {
                return Made::NoWay;
            }
            let mut b = Board::NONE;
            b.total = from.play.total;
            b.seat.objs = 1;
            b.seat.slots[0] = 10;
            b.seat.field = 1;
            b.state.field = 1;
            b.seat.yields = 1;
            b.seat.add[0].words[0] = w_word(B, 1);
            b.seat.fees = 1;
            b.seat.fee[0].pips[7] = 1;
            b.seat.rows = 1;
            b.seat.row[0] = Row {
                obj: 0,
                ability: 0,
                add: 1,
                fee: 1,
                ..Row::default()
            };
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
        ability: 0,
        add: 1,
        fee: 1,
        ..Row::default()
    };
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
    let told = search_real(&ask, &mut plan, &mut Other);
    assert_eq!(told.answer, Answer::Limit(Why::Open));
}

/// An open step takes a life if the plain source is untapped: the mana is the same after it, the board not.
#[test]
fn mana_made_before_an_open_step_can_save_life() {
    struct Hurts;
    impl Real for Hurts {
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
            let floated = uses.iter().any(|u| u.at == Use::FLOAT);
            let mut b = Board::NONE;
            b.total = from.play.total;
            b.life = from.play.life;
            b.state.pool = from.state.pool;
            assert!(b.state.add(w_word(R, 1)));
            if floated {
                b.state.life = from.state.life;
                assert!(b.state.add(w_word(G, 1)));
            } else {
                b.state.life = from.state.life - 1;
                b.plains = 1;
                b.plain[0] = from.play.plain[0];
            }
            *to = b;
            Made::Yes
        }
        fn back(&mut self) {}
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
        life: 1,
        ..State::default()
    };
    let plain = [Plain {
        key: mana::key(0, 0, mana::GENERIC),
        mask: 1 << G,
        n: 1,
    }];
    let mut play = empty_play([0, 0, 0, 1, 1, 0, 0, 0]);
    play.plain = &plain;
    play.life = 1;
    let ask = Ask {
        seat: &seat,
        state: &state,
        play: &play,
        taps_only: false,
    };
    let mut plan = Plan::EMPTY;
    let told = search_real(&ask, &mut plan, &mut Hurts);
    assert_eq!(told.answer, Answer::Yes);
}

/// A long way to an open step that takes all plain sources away: with their mana made before it, it has more
/// uses than a plan holds.
#[test]
fn no_room_in_the_plan_for_what_is_made_before_an_open_step() {
    struct TakesAll;
    impl Real for TakesAll {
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
            let mut b = Board::NONE;
            b.total = from.play.total;
            assert!(b.state.add(w_word(R, 2)));
            for u in uses.iter().filter(|u| u.at == Use::FLOAT) {
                assert!(b.state.add(u.word));
            }
            *to = b;
            Made::Yes
        }
        fn back(&mut self) {}
    }
    let mut seat = Seat::NONE;
    seat.objs = 2;
    seat.field = 0b11;
    seat.yields = 1;
    seat.add[0] = Yield {
        words: [w_word(W, 1), w_word(U, 1)],
        key: mana::key(0, 0, mana::GENERIC),
        mask: (1 << B) | how::EACH,
        n: 2,
    };
    seat.fees = 2;
    seat.fee[0].pips = [1, 1, 1, 0, 0, 0, 0, 0];
    seat.fee[1].pips = [0, 0, 16, 0, 0, 0, 0, 0];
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
        fee: 2,
        flags: flag::TAP | flag::OPEN,
        ..Row::default()
    };
    let mut state = State {
        field: 0b11,
        ..State::default()
    };
    state.left[0] = 15;
    assert!(state.add(w_word(W, 1)));
    assert!(state.add(w_word(U, 1)));
    assert!(state.add(w_word(B, 1)));
    let plain = [
        Plain {
            key: mana::key(0, 0, mana::GENERIC),
            mask: 1 << G,
            n: 1,
        },
        Plain {
            key: mana::key(0, 0, mana::GENERIC),
            mask: 1 << C,
            n: 1,
        },
        Plain {
            key: mana::key(0, 0, mana::GENERIC),
            mask: (1 << G) | (1 << C),
            n: 1,
        },
        Plain {
            key: mana::key(0, 0, mana::GENERIC),
            mask: (1 << G) | (1 << W),
            n: 1,
        },
        Plain {
            key: mana::key(0, 0, mana::GENERIC),
            mask: (1 << C) | (1 << W),
            n: 1,
        },
        Plain {
            key: mana::key(0, 0, mana::GENERIC),
            mask: (1 << G) | (1 << U),
            n: 1,
        },
        Plain {
            key: mana::key(0, 0, mana::GENERIC),
            mask: (1 << C) | (1 << U),
            n: 1,
        },
        Plain {
            key: mana::key(0, 0, mana::GENERIC),
            mask: (1 << W) | (1 << U),
            n: 1,
        },
        Plain {
            key: mana::key(0, 0, mana::GENERIC),
            mask: (1 << G) | (1 << W) | (1 << U),
            n: 1,
        },
        Plain {
            key: mana::key(0, 0, mana::SNOW | mana::GENERIC),
            mask: 1 << G,
            n: 1,
        },
        Plain {
            key: mana::key(0, 0, mana::SNOW | mana::GENERIC),
            mask: 1 << W,
            n: 1,
        },
        Plain {
            key: mana::key(0, 0, mana::SNOW | mana::GENERIC),
            mask: 1 << C,
            n: 1,
        },
    ];
    let mut play = empty_play([0, 0, 0, 2, 1, 0, 3, 0]);
    play.plain = &plain;
    let ask = Ask {
        seat: &seat,
        state: &state,
        play: &play,
        taps_only: false,
    };
    let mut plan = Plan::EMPTY;
    let told = search_real(&ask, &mut plan, &mut TakesAll);
    assert_eq!(told.answer, Answer::Limit(Why::Uses));
}

/// "{1}, tap one of these: add {G}{G}", used once with its own source tapped, then begun again, given up for
/// another cost and paid for: the first use did not take the source away.
#[test]
fn an_ability_that_tapped_its_source_did_not_take_it_away() {
    let mut seat = Seat::NONE;
    (seat.objs, seat.field, seat.card) = (3, 0b111, 0b111);
    seat.yields = 2;
    seat.add[0].words[0] = w_word(G, 2);
    seat.add[1].words[0] = w_word(W, 1);
    seat.fees = 1;
    seat.fee[0].pips[7] = 1;
    seat.picks = 2;
    (seat.pick[0], seat.pick[1]) = (0b101, 0b001);
    seat.from = [Zone::Field as u8; _];
    seat.rows = 2;
    seat.row[0] = Row {
        add: 1,
        fee: 1,
        pick: 1,
        n: 1,
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 1,
        add: 2,
        pick: 2,
        n: 1,
        flags: (Goes::Yard as u8) << flag::PICKED,
        ..Row::default()
    };
    let mut state = State {
        field: 0b111,
        ..State::default()
    };
    assert!(state.add(w_word(R, 1)));
    let play = empty_play([0, 0, 0, 0, 4, 0, 0, 0]);
    let (b, w, rep) = run_case(&seat, &state, &play, false);
    assert_eq!((b, w), (Answer::Yes, Answer::Yes));
    assert_eq!(rep, Some(Ok(())));
}

/// "{1}{W}: add {G}{G} and one of three types" is one printed ability (CR 605.3c): it can be begun only
/// once before its source is given up, so {1}{W}{G} + {1} cannot be paid by beginning it twice.
#[test]
fn a_row_of_several_types_is_begun_once() {
    let mut seat = Seat::NONE;
    (seat.objs, seat.field, seat.card) = (1, 0b1, 0b1);
    let key = mana::key(0, 0, mana::GENERIC);
    let mask = 1 << W | 1 << G | 1 << C;
    seat.yields = 2;
    seat.add[0] = Yield {
        words: [w_word(G, 2), 0],
        key,
        mask,
        n: 1,
    };
    seat.add[1] = Yield {
        words: [0; 2],
        key,
        mask: mask | how::EACH,
        n: 2,
    };
    seat.fees = 1;
    seat.fee[0].pips = [1, 0, 0, 0, 0, 0, 0, 1];
    seat.rows = 2;
    seat.row[0] = Row {
        add: 1,
        fee: 1,
        ..Row::default()
    };
    seat.row[1] = Row {
        ability: 3,
        add: 2,
        flags: flag::TAP | (Goes::Away as u8) << flag::OWN,
        ..Row::default()
    };
    let state = State {
        field: 0b1,
        ..State::default()
    };
    let play = empty_play([1, 0, 0, 0, 1, 0, 0, 2]);
    let (b, w, _) = run_case(&seat, &state, &play, false);
    assert_eq!(b, Answer::No);
    assert_eq!(b, w);
}

/// "Add {W}{W} or {U}{U}" and "{W}{W}, {T}: add {U}{U}", for {U}{U}. In the records white pays through the
/// second source, which is off once the first one is tapped. So the search begins with white, which pays
/// nothing then, and has to make the same step with blue.
#[test]
fn the_step_to_begin_with_is_made_again_with_another_type() {
    struct TurnsOff(Vec<u8>);
    impl Real for TurnsOff {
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
            let last = steps.last().expect("the open step");
            assert_eq!((steps.len(), last.row), (1, 1));
            let ty = last.types.iter().position(|&n| n == 2);
            let ty = ty.expect("one type") as u8;
            self.0.push(ty);
            let mut b = Board::NONE;
            b.total = from.play.total;
            assert!(b.state.add(w_word(ty, 2)));
            *to = b;
            Made::Yes
        }
        fn back(&mut self) {}
    }
    let mut seat = Seat::NONE;
    seat.objs = 2;
    seat.field = 0b11;
    seat.yields = 2;
    seat.add[0].words[0] = w_word(U, 2);
    seat.add[1] = Yield {
        words: [0; 2],
        key: mana::key(0, 0, mana::GENERIC),
        mask: (1 << W) | (1 << U) | how::SAME,
        n: 2,
    };
    seat.fees = 1;
    seat.fee[0].pips[usize::from(W)] = 2;
    seat.rows = 2;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        fee: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 1,
        add: 2,
        flags: flag::TAP | flag::OPEN,
        ..Row::default()
    };
    let state = State {
        field: 0b11,
        ..State::default()
    };
    let play = empty_play([0, 2, 0, 0, 0, 0, 0, 0]);
    let ask = Ask {
        seat: &seat,
        state: &state,
        play: &play,
        taps_only: false,
    };
    let (mut plan, mut real) = (Plan::EMPTY, TurnsOff(Vec::new()));
    let told = search_real(&ask, &mut plan, &mut real);
    assert_eq!(told.answer, Answer::Yes);
    assert_eq!(real.0, [W, U]);
}
