//! A conditional entry counter amount (`Value::When`: "if it was kicked, it
//! enters with two +1/+1 counters", CR 614.1c, 702.33d, 608.2c) compiles to
//! counter pair 1 with its test in `Entry::pair1_if`, folded as an
//! intervening "if" is: "kicked" to `cond::KICKED`, "if you attacked this
//! turn" to `cond::ATTACKED_THIS_TURN`. An unconditional amount stays in pair
//! 0 and never merges into the conditional pair; what the pair cannot hold
//! refuses by name.

gx_alloc::install!();

use gx_compile::enter::{Rows, row};
use gx_compile::filter::Subtypes;
use gx_ir::arith::{Expr, History};
use gx_ir::effect::Counter;
use gx_ir::enter::Entry;
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::flow::Cond as C;
use gx_ir::value::{Cmp, Value};
use gx_prog::spell::{Cond, cond};

fn when(c: C, n: Value) -> Value {
    Value::When(Box::new(c), Box::new(n))
}

fn raid() -> C {
    C::Compare(
        Value::Expr(Box::new(Expr::TurnHistory(
            PlayerSet::One(PlayerRef::You),
            History::Attacked,
        ))),
        Cmp::Ge,
        Value::Fixed(1),
    )
}

fn rows(counters: Vec<(Counter, Value)>) -> Result<Rows, String> {
    let mut r = Rows::default();
    let e = Entry {
        counters,
        ..Entry::default()
    };
    row(&e, &Subtypes::default(), &mut r)?;
    Ok(r)
}

/// CR 702.33d: "if it was kicked" is pair 1 under `cond::KICKED`; pair 0 is
/// empty, so an unkicked creature enters with nothing.
#[test]
fn kicked_is_pair_one_under_its_test() {
    let r = rows(vec![(Counter::PlusOne, when(C::Kicked, Value::Fixed(2)))]).unwrap();
    let e = r.entry();
    assert_eq!(e.counters[0], (0, 0));
    assert_eq!(e.counters[1].1, 2);
    assert_eq!(e.pair1_if.kind, cond::KICKED);
    assert_eq!(e.flags, 0, "no X, no tapped test");
    assert!(e.any());
}

/// CR 508.1: "if you attacked this turn" folds to the controller's attack test.
#[test]
fn raid_is_the_controllers_attack_test() {
    let r = rows(vec![(Counter::PlusOne, when(raid(), Value::Fixed(1)))]).unwrap();
    let e = r.entry();
    assert_eq!(e.counters[1].1, 1);
    assert_eq!(e.pair1_if.kind, cond::ATTACKED_THIS_TURN);
    assert_ne!(e.pair1_if.value, 0, "attacked, not didn't");
}

/// An unconditional amount of the same kind goes to pair 0, before or after
/// the conditional one, and never adds into it; a second conditional amount
/// under the same test adds up.
#[test]
fn unconditional_amounts_stay_out_of_the_conditional_pair() {
    for order in [false, true] {
        let mut v = vec![
            (Counter::PlusOne, when(C::Kicked, Value::Fixed(2))),
            (Counter::PlusOne, Value::Fixed(1)),
        ];
        if order {
            v.reverse();
        }
        let e = rows(v).unwrap().entry();
        assert_eq!(e.counters[0].1, 1);
        assert_eq!(e.counters[1].1, 2);
        assert_eq!(e.pair1_if.kind, cond::KICKED);
    }
    let two = vec![
        (Counter::PlusOne, when(C::Kicked, Value::Fixed(1))),
        (Counter::PlusOne, when(C::Kicked, Value::Fixed(1))),
    ];
    assert_eq!(rows(two).unwrap().entry().counters[1].1, 2);
    let plain = rows(vec![(Counter::PlusOne, Value::Fixed(3))]).unwrap();
    assert_eq!(plain.entry().pair1_if, Cond::NONE);
}

/// Two different tests take a pair each (CR 702.33f). What the pairs cannot hold refuses by name: a
/// third test, a pair 1 already taken by an unconditional kind, an amount that is
/// not a constant.
#[test]
fn what_the_pair_cannot_hold_refuses() {
    let two_tests = vec![
        (Counter::PlusOne, when(C::Kicked, Value::Fixed(1))),
        (Counter::PlusOne, when(raid(), Value::Fixed(1))),
    ];
    let e = rows(two_tests.clone()).unwrap().entry();
    assert_eq!((e.counters[0].1, e.counters[1].1), (1, 1));
    assert_eq!(e.pair1_if.kind, cond::KICKED);
    assert_eq!(e.conds[0].kind, cond::ATTACKED_THIS_TURN);
    let third = (Counter::PlusOne, when(C::KickedWith(1), Value::Fixed(1)));
    let three_tests = two_tests.into_iter().chain([third]).collect();
    assert_eq!(rows(three_tests).unwrap_err(), "engine:enter counters");
    let taken = vec![
        (Counter::PlusOne, Value::Fixed(1)),
        (Counter::MinusOne, Value::Fixed(1)),
        (Counter::PlusOne, when(C::Kicked, Value::Fixed(1))),
    ];
    assert_eq!(rows(taken).unwrap_err(), "engine:enter counters");
    let x = vec![(Counter::PlusOne, when(C::Kicked, Value::X))];
    assert_eq!(rows(x).unwrap_err(), "engine:enter counter amount");
}

/// CR 122.6, 208.1, 614.12: a count of a battlefield set and the greatest
/// power among one are counted entries on pair 0 (`cmp` names the mode);
/// "other" (the source excluded) is dropped, as the permanent is not on the
/// battlefield as it enters. Another excluded object still refuses.
#[test]
fn battlefield_counts_and_greatest_power_are_counted_entries() {
    use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Prop, Relation, Zone};
    use gx_prog::enter::counted;
    let others = |not: ObjRef| ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
            Filter::Not(Box::new(Filter::SameObject(not))),
        ]),
    };
    let most = Value::Expr(Box::new(Expr::Most(Prop::Power, others(ObjRef::Source))));
    let e = rows(vec![(Counter::PlusOne, most)]).unwrap().entry();
    let c = e.counted().expect("a counted entry");
    assert_eq!((c.kind, c.cmp), (cond::COUNT, counted::MAX_POWER));
    let count = Value::Count(Box::new(others(ObjRef::Source)));
    let e = rows(vec![(Counter::PlusOne, count)]).unwrap().entry();
    assert_eq!(e.counted().map(|c| c.cmp), Some(counted::COUNT));
    let target = Value::Count(Box::new(others(ObjRef::Target(0))));
    assert_eq!(
        rows(vec![(Counter::PlusOne, target)]).unwrap_err(),
        "engine:enter counted filter"
    );
}

/// CR 702.54a, 702.54c: two bloodthirst instances ("an opponent was dealt
/// damage this turn") each apply, so their amounts add under the one test.
#[test]
fn two_bloodthirst_instances_add_under_one_test() {
    use gx_ir::arith::History;
    let hurt = || C::OpponentHistory(History::DamageTaken, Cmp::Ge, Value::Fixed(1));
    let two = vec![
        (Counter::PlusOne, when(hurt(), Value::Fixed(2))),
        (Counter::PlusOne, when(hurt(), Value::Fixed(3))),
    ];
    let e = rows(two).unwrap().entry();
    assert_eq!(e.counters[1].1, 5);
    assert_eq!(e.pair1_if.kind, cond::TURN_HISTORY);
}

/// CR 122.6, 702.33d: a second count is pair 1 with its own test, beside the first; "if it was kicked, a counter for
/// each ..." is that count under `pair1_if`. A third count refuses.
#[test]
fn a_second_count_is_pair_one() {
    use gx_ir::filter::{CardType, Filter, ObjSet, Relation, Zone};
    let set = |t| {
        Value::Count(Box::new(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![Filter::Type(t), Filter::Controller(Relation::You)]),
        }))
    };
    let (a, b) = (set(CardType::Creature), set(CardType::Land));
    let two = vec![(Counter::PlusOne, a.clone()), (Counter::PlusOne, b.clone())];
    let e = rows(two.clone()).unwrap().entry();
    let (x, y) = (e.counted().expect("the first"), e.counted_too().expect("the second"));
    assert_ne!(x.filter, y.filter);
    assert_eq!(e.pair1_if, Cond::NONE);
    let e = rows(vec![(Counter::PlusOne, when(C::Kicked, a.clone()))]).unwrap().entry();
    assert!(e.counted().is_none() && e.counted_too().is_some());
    assert_eq!(e.pair1_if.kind, cond::KICKED);
    let three = [two, vec![(Counter::PlusOne, a)]].concat();
    assert_eq!(rows(three).unwrap_err(), "engine:enter counted twice");
}

/// CR 702.33d: counters of a second kind under the test of a count, or a count under the test of two kinds of
/// counters, would have one cell for two uses, so both refuse by name.
#[test]
fn a_second_kind_beside_a_count_under_one_test_refuses() {
    use gx_ir::filter::{CardType, Filter, ObjSet, Zone};
    let count = Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Type(CardType::Creature),
    }));
    let each = (Counter::PlusOne, when(C::Kicked, count));
    let shield = (Counter::Shield, when(C::Kicked, Value::Fixed(1)));
    let named = "engine:enter counters under a test beside a second count";
    assert_eq!(rows(vec![each.clone(), shield.clone()]).unwrap_err(), named);
    assert!(rows(vec![shield, each]).is_err());
}
