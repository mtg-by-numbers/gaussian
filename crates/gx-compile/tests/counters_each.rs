//! "Put counters on each of these, as many as its own number"
//! (`Effect::AddCountersEach`, CR 122.1, 608.2c, 608.2f): one batch holds every
//! `GET` of a number and every `ADD_COUNTERS`, so the counters are staged and
//! every number is read before the first counter is put.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, Compiled};
use gx_ir::effect::{Body, Counter, Effect, OwnNumber, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Prop, Zone};
use gx_prog::op::Opcode;

fn creature_target() -> Target {
    Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    }
}

fn compile(targets: usize, on: ObjSet, count: OwnNumber) -> Compiled {
    let body = Body {
        targets: (0..targets).map(|_| creature_target()).collect(),
        effects: vec![Effect::AddCountersEach { on, counter: Counter::PlusOne, count }],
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

/// The pieces of a batch: one open, one close, the counters between them.
fn one_batch(c: &Compiled, adds: usize) {
    let (open, close) = (at(c, Opcode::BatchOpen), at(c, Opcode::BatchClose));
    let put = at(c, Opcode::AddCounters);
    assert_eq!((open.len(), close.len(), put.len()), (1, 1, adds));
    assert!(put.iter().all(|&i| open[0] < i && i < close[0]), "{open:?} {put:?} {close:?}");
}

/// Two targets: a `GET` of each one's own number and its counters, in one batch.
#[test]
fn the_targets_get_their_own_numbers_in_one_batch() {
    let on = ObjSet::Union(vec![ObjSet::One(ObjRef::Target(0)), ObjSet::One(ObjRef::Target(1))]);
    let c = compile(2, on, OwnNumber::Prop(Prop::ColorCount));
    one_batch(&c, 2);
    assert_eq!(at(&c, Opcode::Get).len(), 2);
}

/// A set: the loop that reads a number and puts the counters is inside the
/// batch, so a member does not see the counters put on an earlier one.
#[test]
fn a_set_is_read_and_staged_in_one_batch() {
    let on = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Type(CardType::Creature),
    };
    let c = compile(0, on, OwnNumber::Prop(Prop::Toughness));
    one_batch(&c, 1);
    let (open, get) = (at(&c, Opcode::BatchOpen)[0], at(&c, Opcode::Get)[0]);
    assert!(open < get && get < at(&c, Opcode::AddCounters)[0]);
}
