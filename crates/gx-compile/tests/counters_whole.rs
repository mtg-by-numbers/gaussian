//! The counters of one kind on each of a set doubled or all taken off
//! (`Effect::CountersWhole`, CR 701.10e, 122.1, 608.2f): one batch holds every
//! `COUNT_COUNTERS` and every change, so every number is read before the first
//! counter moves.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, Compiled};
use gx_ir::effect::{Body, Counter, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Zone};
use gx_prog::op::Opcode;

fn compile(targets: usize, on: ObjSet, remove: bool) -> Compiled {
    let target = || Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    };
    let body = Body {
        targets: (0..targets).map(|_| target()).collect(),
        effects: vec![Effect::CountersWhole(on, Counter::PlusOne, remove)],
        ..Default::default()
    };
    routine::compile(&body, &Subtypes::default()).expect("compiles")
}

fn at(c: &Compiled, code: Opcode) -> Vec<usize> {
    c.ops
        .iter()
        .enumerate()
        .filter(|(_, o)| o.code() == code as u16)
        .map(|(i, _)| i)
        .collect()
}

fn creatures() -> ObjSet {
    ObjSet::Zone { zone: Zone::Battlefield, players: None, filter: Filter::Type(CardType::Creature) }
}

/// A set: the count and the change of each member sit inside one batch, so a
/// member does not see another's new counters.
#[test]
fn a_set_is_counted_and_doubled_in_one_batch() {
    let c = compile(0, creatures(), false);
    let (open, close) = (at(&c, Opcode::BatchOpen), at(&c, Opcode::BatchClose));
    let (count, put) = (at(&c, Opcode::CountCounters), at(&c, Opcode::AddCounters));
    assert_eq!((open.len(), close.len(), count.len(), put.len()), (1, 1, 1, 1));
    assert!(open[0] < count[0] && count[0] < put[0] && put[0] < close[0]);
    assert!(at(&c, Opcode::RemoveCounters).is_empty());
}

/// Taking every counter off a set removes, never adds.
#[test]
fn removal_removes_what_was_counted() {
    let c = compile(0, creatures(), true);
    assert_eq!(at(&c, Opcode::RemoveCounters).len(), 1);
    assert!(at(&c, Opcode::AddCounters).is_empty());
}

/// Two targets: each one's own count, in one batch.
#[test]
fn each_target_counts_its_own() {
    let on = ObjSet::Union(vec![ObjSet::One(ObjRef::Target(0)), ObjSet::One(ObjRef::Target(1))]);
    let c = compile(2, on, false);
    assert_eq!(at(&c, Opcode::CountCounters).len(), 2);
    assert_eq!(at(&c, Opcode::AddCounters).len(), 2);
    assert_eq!(at(&c, Opcode::BatchOpen).len(), 1);
}

/// Every kind at once: one `ADD_COUNTERS` per member, in one batch, never a
/// `COUNT_COUNTERS` (the engine reads each kind's own number).
#[test]
fn every_kind_is_one_add_per_member() {
    let body = Body {
        effects: vec![Effect::CountersWhole(creatures(), Counter::EachKind, false)],
        ..Default::default()
    };
    let c = routine::compile(&body, &Subtypes::default()).expect("compiles");
    assert_eq!(at(&c, Opcode::AddCounters).len(), 1);
    assert!(at(&c, Opcode::CountCounters).is_empty());
    assert_eq!(at(&c, Opcode::BatchOpen).len(), 1);
}

/// Every kind taken off: one `REMOVE_COUNTERS` per member, in one batch, never a
/// `COUNT_COUNTERS` and never an `ADD_COUNTERS` (CR 122.1).
#[test]
fn removing_every_kind_is_one_remove_per_member() {
    let body = Body {
        effects: vec![Effect::CountersWhole(creatures(), Counter::EachKind, true)],
        ..Default::default()
    };
    let c = routine::compile(&body, &Subtypes::default()).expect("compiles");
    assert_eq!(at(&c, Opcode::RemoveCounters).len(), 1);
    assert!(at(&c, Opcode::AddCounters).is_empty());
    assert!(at(&c, Opcode::CountCounters).is_empty());
    assert_eq!(at(&c, Opcode::BatchOpen).len(), 1);
}
