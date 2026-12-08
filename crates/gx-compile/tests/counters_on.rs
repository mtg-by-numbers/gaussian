//! The number of counters of a kind on one object (`Expr::CountersOn`, CR
//! 122.1) compiles to `COUNT_COUNTERS` only where the object is still on the
//! battlefield as it is read: the body's lone target before any op that can
//! move it, or the object a doubling adds to (CR 701.10e: an object that left
//! has none and gets none). The source's own +1/+1 counters on its own leave
//! are the pending row's amount (CR 603.10a); the source's count is read live
//! or from its ability's last-known row (`counters_source.rs`). Every other
//! read refuses by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::trigger_row;
use gx_compile::routine::compile;
use gx_ir::ability::TriggerEvent;
use gx_ir::arith::Expr;
use gx_ir::effect::{Body, Counter, Effect, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Zone};
use gx_ir::value::Value;
use gx_prog::op::{Arg, Instr, Opcode};

fn count(k: Option<Counter>, o: ObjRef) -> Value {
    Value::Expr(Box::new(Expr::CountersOn(k, o)))
}

fn creature() -> Target {
    Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Creature),
        players: Default::default(),
    }
}

/// "Put `count` +1/+1 counters on `on`."
fn add(on: ObjRef, n: Value) -> Effect {
    Effect::AddCounters {
        on: ObjSet::One(on),
        counter: Counter::PlusOne,
        count: n,
    }
}

fn ops(b: &Body) -> Vec<Opcode> {
    compile(b, &Subtypes::default())
        .expect("compiles")
        .ops
        .iter()
        .filter_map(|&op| Instr::decode(op).ok().map(|i| i.op))
        .collect()
}

/// CR 701.10e: doubling the +1/+1 counters on the target, or on the source,
/// counts them and adds as many.
#[test]
fn a_doubling_counts_then_adds() {
    for o in [ObjRef::Target(0), ObjRef::Source] {
        let b = Body {
            targets: vec![creature()],
            effects: vec![add(o, count(Some(Counter::PlusOne), o))],
            ..Default::default()
        };
        let ops = ops(&b);
        let at = |x| ops.iter().position(|&o| o == x);
        assert!(
            at(Opcode::CountCounters) < at(Opcode::AddCounters),
            "{o:?}: {ops:?}"
        );
        assert!(at(Opcode::CountCounters).is_some(), "{o:?}: {ops:?}");
    }
}

/// CR 122.1, 608.2b: "you gain life equal to the number of +1/+1 counters on
/// that creature" reads the lone target.
#[test]
fn the_lone_target_is_counted() {
    let b = Body {
        targets: vec![creature()],
        effects: vec![Effect::GainLife(
            gx_ir::filter::PlayerSet::One(gx_ir::filter::PlayerRef::You),
            count(Some(Counter::PlusOne), ObjRef::Target(0)),
        )],
        ..Default::default()
    };
    assert!(ops(&b).contains(&Opcode::CountCounters));
}

/// CR 122.1: "the number of counters on" an object, of no named kind, is one
/// `COUNT_COUNTERS` of kind 0 (every kind), for the source and the lone
/// target; a second target, which may have left, still refuses by name.
#[test]
fn a_count_of_every_kind_is_one_kind_zero_count() {
    let st = Subtypes::default();
    for o in [ObjRef::Source, ObjRef::Target(0)] {
        let b = Body {
            targets: vec![creature()],
            effects: vec![Effect::GainLife(
                gx_ir::filter::PlayerSet::One(gx_ir::filter::PlayerRef::You),
                count(None, o),
            )],
            ..Default::default()
        };
        let r = compile(&b, &st).expect("compiles");
        let zero = r.ops.iter().any(|&op| {
            Instr::decode(op)
                .is_ok_and(|i| i.op == Opcode::CountCounters && i.args[2] == Arg::Imm(0))
        });
        assert!(zero, "{o:?}: a kind-0 count");
    }
    let b = Body {
        targets: vec![creature(), creature()],
        effects: vec![Effect::GainLife(
            gx_ir::filter::PlayerSet::One(gx_ir::filter::PlayerRef::You),
            count(None, ObjRef::Target(1)),
        )],
        ..Default::default()
    };
    assert_eq!(
        compile(&b, &st).err().unwrap_or_default(),
        "engine:counters as it last existed"
    );
}

/// CR 608.2h: the source may have left before its ability resolves, and a
/// second target may have left: the second refuses by name.
#[test]
fn other_reads_refuse() {
    let st = Subtypes::default();
    let refused = |n: Value| {
        let b = Body {
            targets: vec![creature()],
            effects: vec![add(ObjRef::Target(0), n)],
            ..Default::default()
        };
        compile(&b, &st).err().unwrap_or_default()
    };
    // CR 608.2h: the source's count is `COUNT_COUNTERS` on `ctx.self` (live, or
    // the count its ability's last-known row keeps): no longer a refusal.
    assert_eq!(
        refused(count(Some(Counter::Charge), ObjRef::Source)),
        "",
        "the source's count compiles"
    );
    // CR 122.1: a count of every kind compiles for the lone target too (below).
    assert_eq!(refused(count(None, ObjRef::Target(0))), "");
    // Two targets: the other may have left; the read refuses.
    let b = Body {
        targets: vec![creature(), creature()],
        effects: vec![add(
            ObjRef::Target(1),
            count(Some(Counter::PlusOne), ObjRef::Target(0)),
        )],
        ..Default::default()
    };
    assert_eq!(
        compile(&b, &st).err().unwrap_or_default(),
        "engine:counters as it last existed"
    );
}

/// CR 603.10a: "when this dies, ... for each +1/+1 counter on it" reads the
/// count its own leave carried; another trigger's row refuses.
#[test]
fn the_sources_own_leave_carries_its_counters() {
    let st = Subtypes::default();
    let b = Body {
        targets: vec![creature()],
        effects: vec![add(
            ObjRef::Target(0),
            count(Some(Counter::PlusOne), ObjRef::Source),
        )],
        ..Default::default()
    };
    let dies = |objects| TriggerEvent::ZoneChange {
        from: Some(Zone::Battlefield),
        to: Zone::Graveyard,
        objects,
    };
    trigger_row(&dies(Filter::SameObject(ObjRef::Source)), &b, &st).expect("its own dies row");
    let other = trigger_row(&dies(Filter::Type(CardType::Creature)), &b, &st)
        .err()
        .unwrap_or_default();
    assert_eq!(
        other,
        "engine:counters as it last existed off its own leave"
    );
}

/// CR 122.2, 608.2h: a lone target the body moves is counted before the
/// move, so "destroy it, then gain life equal to its counters" reads what it
/// had: the count comes before the `DESTROY`, and the read after is a register.
#[test]
fn a_moved_lone_target_is_counted_before_the_move() {
    use gx_ir::filter::{PlayerRef, PlayerSet};
    for k in [Some(Counter::PlusOne), None] {
        let b = Body {
            targets: vec![creature()],
            effects: vec![
                Effect::Destroy(ObjSet::One(ObjRef::Target(0))),
                Effect::GainLife(PlayerSet::One(PlayerRef::You), count(k, ObjRef::Target(0))),
            ],
            ..Default::default()
        };
        let ops = ops(&b);
        let at = |x| ops.iter().position(|&o| o == x);
        let counted = at(Opcode::CountCounters).expect("counts");
        let moved = at(Opcode::Destroy).expect("destroys");
        assert!(counted < moved, "{k:?}: {ops:?}");
    }
}
