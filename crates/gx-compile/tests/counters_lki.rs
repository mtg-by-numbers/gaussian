//! The counters a dying source had as it last existed
//! (`Expr::SubjectCountersLki`, CR 603.10a, 702.43a) compile only on the
//! source's own leaves-the-battlefield row, alone: the engine keeps the count
//! from that row's look-back match (`gx-core::trigger::carry`), and no other
//! row carries it. Every other place refuses by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::trigger_row;
use gx_compile::routine::compile;
use gx_ir::ability::TriggerEvent;
use gx_ir::arith::Expr;
use gx_ir::effect::{Body, Counter, Effect, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Zone};
use gx_ir::value::Value;

/// "You may put a +1/+1 counter on target artifact creature for each +1/+1
/// counter on this" (CR 702.43a), counting `k`.
fn body(k: Counter) -> Body {
    Body {
        targets: vec![Target {
            kind: TargetKind::Object(Zone::Battlefield),
            filter: Filter::AllOf(vec![
                Filter::Type(CardType::Artifact),
                Filter::Type(CardType::Creature),
            ]),
            players: Default::default(),
        }],
        effects: vec![Effect::May(vec![Effect::AddCounters {
            on: ObjSet::One(ObjRef::Target(0)),
            counter: Counter::PlusOne,
            count: Value::Expr(Box::new(Expr::SubjectCountersLki(k))),
        }])],
        ..Default::default()
    }
}

fn dies(objects: Filter) -> TriggerEvent {
    TriggerEvent::ZoneChange {
        from: Some(Zone::Battlefield),
        to: Zone::Graveyard,
        objects,
    }
}

fn me() -> Filter {
    Filter::SameObject(ObjRef::Source)
}

/// CR 603.10a: its own dies row and its own leaves row compile.
#[test]
fn own_leaves_rows_compile() {
    let st = Subtypes::default();
    trigger_row(&dies(me()), &body(Counter::PlusOne), &st).expect("its own dies row");
    trigger_row(&TriggerEvent::Leaves(me()), &body(Counter::PlusOne), &st)
        .expect("its own leaves row");
}

/// Another object's death, an entering, a batch of deaths and a spell carry
/// no such count: each refuses by name, never reads another amount.
#[test]
fn other_places_refuse() {
    let st = Subtypes::default();
    let refused = |ev: TriggerEvent| {
        trigger_row(&ev, &body(Counter::PlusOne), &st)
            .err()
            .unwrap_or_default()
    };
    let own = "engine:counters as it last existed off its own leave";
    assert_eq!(refused(dies(Filter::Type(CardType::Creature))), own);
    assert_eq!(
        refused(TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Battlefield,
            objects: me(),
        }),
        own
    );
    assert_eq!(refused(TriggerEvent::Batch(Box::new(dies(me())))), own);
    let spell = compile(&body(Counter::PlusOne), &st)
        .err()
        .unwrap_or_default();
    assert_eq!(spell, "engine:counters as it last existed PlusOne");
}

/// Only the +1/+1 count is carried: another kind refuses by name.
#[test]
fn other_kinds_refuse() {
    let st = Subtypes::default();
    let e = trigger_row(&dies(me()), &body(Counter::MinusOne), &st)
        .err()
        .unwrap_or_default();
    assert_eq!(e, "engine:counters as it last existed MinusOne");
}
