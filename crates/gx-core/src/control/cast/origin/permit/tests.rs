use super::*;
use gx_view::ce::part::{Face, Part, Static};

/// One row for each window, by its number.
const fn row(until: u8) -> Permit {
    Permit {
        until,
        ..Permit::PLAIN
    }
}

static ROWS: [Permit; 10] = [
    row(0),
    row(1),
    row(2),
    row(3),
    row(4),
    row(5),
    row(6),
    row(7),
    row(8),
    row(9),
];

struct Stub;

impl Program for Stub {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn permit(&self, at: u16) -> Option<&Permit> {
        ROWS.get(usize::from(at))
    }
}

/// The link row of the mark `value`.
const fn held_as(value: u16) -> LinkedAbilityRecord {
    LinkedAbilityRecord {
        owner: 0,
        link: PLAY_PERMIT,
        value,
    }
}

/// Seat 1's mark of the window `w`, given at step `cursor` of `active`'s turn, after the turns of
/// `then` began; `None` once it is over.
fn after(w: u8, given: (u8, u8), then: &[u8]) -> Option<u16> {
    let mut v = mark(&ROWS[usize::from(w)], u16::from(w), 1, given);
    for &active in then {
        let rec = held_as(v);
        match turned(&Stub, &rec, true, (active, 0)) {
            Turned::Stays => {}
            Turned::Ends => return None,
            Turned::Last(n) => v = n,
        }
    }
    Some(v)
}

/// Whether that mark is open at step `cursor`.
fn is_open(w: u8, given: (u8, u8), then: &[u8], cursor: u8) -> bool {
    after(w, given, then).is_some_and(|v| open(&ROWS[usize::from(w)], v, cursor))
}

const MAIN: u8 = step::id::MAIN1;
const END: u8 = step::id::END;
const CLEANUP: u8 = step::id::CLEANUP;

/// CR 611.2a, 514.2, 500.7: each window, given in the player's own turn and in another's, with an
/// extra turn right after it.
#[test]
fn each_window_opens_and_closes_with_its_turns() {
    let (own, other) = ((1, MAIN), (0, MAIN));
    // Until end of turn: over in the cleanup step, and in an extra turn too.
    assert!(is_open(until::END_OF_TURN, own, &[], END));
    assert!(!is_open(until::END_OF_TURN, own, &[], CLEANUP));
    assert!(!is_open(until::END_OF_TURN, own, &[1], MAIN));
    // Until the end of your next turn: this turn is not that one, an extra turn is.
    assert!(is_open(until::END_OF_YOUR_NEXT_TURN, own, &[], CLEANUP));
    assert!(is_open(until::END_OF_YOUR_NEXT_TURN, own, &[2, 0, 1], END));
    assert!(!is_open(
        until::END_OF_YOUR_NEXT_TURN,
        own,
        &[2, 0, 1],
        CLEANUP
    ));
    assert!(!is_open(until::END_OF_YOUR_NEXT_TURN, own, &[1, 2], MAIN));
    assert!(!is_open(until::END_OF_YOUR_NEXT_TURN, own, &[1, 1], MAIN));
    // Until your next end step: this turn's while it is to come.
    assert!(is_open(until::YOUR_NEXT_END_STEP, own, &[], MAIN));
    assert!(!is_open(until::YOUR_NEXT_END_STEP, own, &[], END));
    assert!(!is_open(until::YOUR_NEXT_END_STEP, own, &[2], MAIN));
    assert!(is_open(
        until::YOUR_NEXT_END_STEP,
        (1, END),
        &[2, 0, 1],
        MAIN
    ));
    assert!(is_open(until::YOUR_NEXT_END_STEP, other, &[], CLEANUP));
    assert!(!is_open(until::YOUR_NEXT_END_STEP, other, &[1], END));
    // Until your next turn: over as it begins.
    assert!(is_open(until::YOUR_NEXT_TURN, own, &[2, 0], CLEANUP));
    assert!(!is_open(until::YOUR_NEXT_TURN, own, &[1], MAIN));
    // During your next turn: closed before it.
    assert!(!is_open(until::DURING_YOUR_NEXT_TURN, own, &[], MAIN));
    assert!(!is_open(until::DURING_YOUR_NEXT_TURN, own, &[2, 0], MAIN));
    assert!(is_open(until::DURING_YOUR_NEXT_TURN, own, &[2, 0, 1], MAIN));
    assert!(!is_open(
        until::DURING_YOUR_NEXT_TURN,
        own,
        &[2, 0, 1, 2],
        MAIN
    ));
    // Until your next upkeep, or another is exiled: no turn alone ends it.
    for w in [until::YOUR_NEXT_UPKEEP, until::ANOTHER_IS_EXILED] {
        assert!(is_open(w, own, &[2, 0, 1, 1], CLEANUP));
    }
    // Until end of combat on your next turn: past that turn never, combat or none.
    let combat = until::END_OF_COMBAT_ON_YOUR_NEXT_TURN;
    assert!(is_open(combat, own, &[], CLEANUP));
    assert!(is_open(combat, own, &[2, 0, 1], END));
    assert!(!is_open(combat, own, &[2, 0, 1], CLEANUP));
    assert!(!is_open(combat, own, &[1, 2], MAIN));
    // During a turn of the attack: closed until one, and again as the next turn begins.
    let attack = until::TURNS_ITS_EXILER_ATTACKED;
    assert!(!is_open(attack, own, &[1], MAIN));
    let v = after(attack, own, &[]).expect("it lasts") | LAST;
    assert!(open(&ROWS[usize::from(attack)], v, CLEANUP));
    let next = turned(&Stub, &held_as(v), true, (2, 0));
    assert!(matches!(next, Turned::Last(n) if n == v & !LAST));
    // While it is there.
    assert!(is_open(until::WHILE_THERE, own, &[2, 0, 1, 1, 2], CLEANUP));
}

/// CR 400.7, 800.4a: a card that is another object and a player who left end each window.
#[test]
fn a_new_object_or_a_player_who_left_ends_every_window() {
    for w in 0..10u8 {
        let rec = held_as(mark(&ROWS[usize::from(w)], u16::from(w), 1, (0, MAIN)));
        assert!(matches!(turned(&Stub, &rec, false, (2, 0)), Turned::Ends));
        assert!(matches!(
            turned(&Stub, &rec, true, (2, 1 << 1)),
            Turned::Ends
        ));
    }
}

/// The mark holds each row index a program may have, beside the seat and the last turn.
#[test]
fn a_mark_holds_the_last_row() {
    let last = (gx_prog::side::PERMIT_ROWS - 1) as u16;
    let v = mark(&ROWS[0], last, 7, (7, MAIN));
    assert_eq!((parts(v), v & LAST), ((7, last), LAST));
}
