//! "Enters tapped unless you control ..." compiles to one program condition
//! (CR 614.1c, 608.2c): a count of battlefield objects compared with a
//! number, `Not` inverting the comparison, an `Any` of "at least one" counts
//! merged into one count of the union. A condition that does not fold refuses
//! by name. The folded condition is run on candidate objects, as the engine
//! does, so the clause and atom bits are proved, not just their shape.

gx_alloc::install!();

use gx_compile::enter::{Rows, row};
use gx_compile::filter::Subtypes;
use gx_ir::enter::Entry;
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Relation, Zone};
use gx_ir::flow::Cond as C;
use gx_ir::value::{Cmp, Value};
use gx_prog::enter::flags;
use gx_prog::filter::{self as pf, Candidate, FilterCx, cmp, sig, status};
use gx_prog::spell::{Cond, cond};

/// A set of battlefield permanents you control that pass `f`.
fn mine(f: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::AllOf(vec![Filter::Permanent, f]),
            Filter::Controller(Relation::You),
        ]),
    }
}

/// "You control at least `n` of the set".
fn at_least(s: ObjSet, n: i32) -> C {
    C::Compare(Value::Count(Box::new(s)), Cmp::Ge, Value::Fixed(n))
}

fn entry(c: C) -> Entry {
    Entry {
        tapped_if: Some(c),
        ..Entry::default()
    }
}

fn rows(c: C, st: &Subtypes) -> Result<Rows, String> {
    let mut r = Rows::default();
    row(&entry(c), st, &mut r)?;
    Ok(r)
}

fn island(st: &Subtypes) -> Filter {
    let _ = st;
    Filter::Subtype("Island".into())
}

/// A permanent on the battlefield controlled by seat 1 with `subs`.
fn perm(types: u32, ctl: u8, subs: gx_prog::filter::Subtypes) -> Candidate {
    let permanent = 1u128 << (sig::STATUS + status::PERMANENT);
    let zone = 1u128 << (sig::ZONE + 2);
    Candidate {
        sig: u128::from(types) << sig::TYPES
            | zone
            | permanent
            | 1u128 << (sig::CTL + u32::from(ctl)),
        subtypes: gx_prog::filter::object_subtypes(subs),
        ..Candidate::default()
    }
}

fn passes(c: &Cond, k: &Candidate) -> bool {
    pf::test(
        &c.filter,
        k,
        &FilterCx {
            controller: 1,
            source: 0,
            attached: 0,
            source_card: 0,
            ..FilterCx::default()
        },
    )
}

/// CR 614.1c: "enters tapped unless you control a Planeswalker or two other
/// lands" shapes: `Not` of "at least N" is "fewer than N".
#[test]
fn not_inverts_the_comparison() {
    let st = Subtypes::default();
    let land = mine(Filter::Type(CardType::Land));
    let r = rows(C::Not(Box::new(at_least(land, 2))), &st).unwrap();
    let [c, none] = r.tapped_if.expect("a condition");
    assert_eq!((c.kind, c.cmp, c.value), (cond::COUNT, cmp::LT, 2));
    assert_eq!(none, Cond::NONE);
    let e = r.entry();
    assert_eq!(e.flags, flags::TAPPED_IF);
    assert_eq!(e.conds, [c, none]);
    let land_bit = 1u32 << 8;
    assert!(passes(&c, &perm(land_bit, 1, [0; gx_prog::filter::SUBTYPE_CELLS])));
    assert!(
        !passes(&c, &perm(land_bit, 2, [0; gx_prog::filter::SUBTYPE_CELLS])),
        "another seat's land"
    );
}

/// CR 614.1c: "unless you control an Island or a Plains" is "no Island and
/// no Plains": two tests, each one count below one over its own subtype. (One
/// filter cannot or two subtype atoms of one signature: its first clause
/// that fits picks the atoms.)
#[test]
fn any_of_two_counts_is_two_tests() {
    let st = Subtypes::default();
    let a = at_least(mine(island(&st)), 1);
    let b = at_least(mine(Filter::Subtype("Plains".into())), 1);
    let r = rows(C::Not(Box::new(C::Any(vec![a, b]))), &st).unwrap();
    let [x, y] = r.tapped_if.expect("a condition");
    for c in [x, y] {
        assert_eq!((c.kind, c.cmp, c.value), (cond::COUNT, cmp::LT, 1));
    }
    let (isl, pla, forest) = (st.id("Island").unwrap(), st.id("Plains").unwrap(), 9);
    let i = perm(0, 1, [isl, 0, 0, 0, 0, 0]);
    let p = perm(0, 1, [pla, 0, 0, 0, 0, 0]);
    let f = perm(0, 1, [forest, 0, 0, 0, 0, 0]);
    assert!(passes(&x, &i) && !passes(&x, &p) && !passes(&x, &f));
    assert!(passes(&y, &p) && !passes(&y, &i) && !passes(&y, &f));
    let three = C::Any(vec![at_least(mine(island(&st)), 1); 3]);
    let err = rows(C::Not(Box::new(three)), &st).unwrap_err();
    assert_eq!(err, "engine:enter condition Any");
}

/// A condition that does not fold refuses by its kind.
#[test]
fn what_does_not_fold_refuses_by_name() {
    let st = Subtypes::default();
    let a = at_least(mine(Filter::Type(CardType::Land)), 2);
    let all = C::All(vec![a.clone(), a.clone()]);
    assert_eq!(rows(all, &st).unwrap_err(), "engine:enter condition All");
    let is = C::Is(ObjRef::Source, Filter::Type(CardType::Land));
    let mixed = C::Any(vec![a, is]);
    assert_eq!(rows(mixed, &st).unwrap_err(), "engine:enter condition Any");
}

/// Unconditional "tapped" wins over a condition; two different conditions
/// refuse.
#[test]
fn tapped_beats_a_condition_and_two_conditions_refuse() {
    let st = Subtypes::default();
    let one = at_least(mine(Filter::Type(CardType::Land)), 1);
    let two = at_least(mine(Filter::Type(CardType::Land)), 2);
    let mut r = Rows::default();
    row(&entry(C::Not(Box::new(one.clone()))), &st, &mut r).unwrap();
    row(
        &Entry {
            tapped: true,
            ..Entry::default()
        },
        &st,
        &mut r,
    )
    .unwrap();
    let e = r.entry();
    assert_eq!(e.flags, flags::TAPPED);
    assert_eq!(e.conds, [Cond::NONE; 2]);
    row(&entry(C::Not(Box::new(two))), &st, &mut r).unwrap_err();
}

/// CR 614.1c, 102.2, 102.3: "enters tapped unless you have two or more
/// opponents" is `Not` of a count of the controller's opponents: one
/// opponents test, the comparison inverted (fewer than two).
#[test]
fn unless_two_or_more_opponents_is_an_opponents_test() {
    use gx_ir::arith::Expr;
    use gx_ir::filter::{PlayerRef, PlayerSet};
    let st = Subtypes::default();
    let opps = Value::Expr(Box::new(Expr::Players(PlayerSet::Opponents(
        PlayerRef::You,
    ))));
    let two = C::Compare(opps.clone(), Cmp::Ge, Value::Fixed(2));
    let r = rows(C::Not(Box::new(two)), &st).unwrap();
    let [x, y] = r.tapped_if.expect("a condition");
    assert_eq!((x.kind, x.cmp, x.value), (cond::OPPONENTS, cmp::LT, 2));
    assert_eq!(y, Cond::NONE);
    assert_eq!(r.entry().flags & flags::TAPPED_IF, flags::TAPPED_IF);
    // The number on the left reads the same.
    let swapped = C::Compare(Value::Fixed(2), Cmp::Le, opps);
    let [z, _] = rows(C::Not(Box::new(swapped)), &st)
        .unwrap()
        .tapped_if
        .expect("a condition");
    assert_eq!(z, x);
}
