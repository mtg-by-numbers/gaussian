//! The general intervening "if" of a trigger row (CR 603.4; `cond::TESTED`): a condition no
//! other row kind asks is run by the row through the ops its routine starts with, and one the
//! row cannot run as the event occurs is refused by name.
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, Step, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::op::{Instr, Opcode};
use gx_prog::spell::{cond, tested};

/// The row of "`event`, if `k`, you gain 1 life".
fn row_of(event: TriggerEvent, k: Cond) -> Result<gx_compile::layout::TriggerRow, String> {
    let card = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Triggered {
            event,
            body: Body {
                effects: vec![
                    Effect::Intervening(k),
                    Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(1)),
                ],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default()).map(|mut r| r.triggers.remove(0))
}

fn upkeep() -> TriggerEvent {
    TriggerEvent::Step {
        step: Step::Upkeep,
        players: PlayerSet::One(PlayerRef::You),
    }
}

fn at_least(e: Expr, n: i32) -> Cond {
    Cond::Compare(Value::Expr(Box::new(e)), Cmp::Ge, Value::Fixed(n))
}

fn toughness() -> Expr {
    Expr::Sum(
        Prop::Toughness,
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Controller(Relation::You),
        },
    )
}

#[test]
fn a_condition_without_a_row_kind_is_run_from_the_routine() {
    // Two numbers that are both worked out: no row kind compares them.
    let party = Value::Expr(Box::new(Expr::PartySize(PlayerRef::You)));
    let size = Value::Expr(Box::new(toughness()));
    for k in [
        Cond::Compare(size.clone(), Cmp::Ge, party.clone()),
        Cond::Compare(party, Cmp::Lt, size),
    ] {
        let t = row_of(upkeep(), k).expect("compiles");
        assert_eq!(t.cond.kind, cond::TESTED);
        let (start, end) = tested::ops_of(t.cond.value);
        let ops = &t.ops[usize::from(start)..usize::from(end)];
        let ops: Vec<_> = ops.iter().map(|&o| Instr::decode(o).expect("op")).collect();
        for op in [Opcode::Get, Opcode::ForEachObj] {
            assert!(ops.iter().any(|i| i.op == op), "{op:?}");
        }
        assert!(ops.iter().all(tested::runs));
        // It ends with the test the ability makes as it resolves.
        assert_eq!(ops[ops.len() - 2].op, Opcode::JumpIf);
        assert_eq!(ops[ops.len() - 1].op, Opcode::Ret);
    }
}

#[test]
fn what_the_row_cannot_read_as_the_event_occurs_is_refused() {
    let dies = TriggerEvent::ZoneChange {
        from: Some(Zone::Battlefield),
        to: Zone::Graveyard,
        objects: Filter::SameObject(ObjRef::Source),
    };
    // CR 603.10a: a trigger that looks back is matched before its event is written.
    let party = Value::Expr(Box::new(Expr::PartySize(PlayerRef::You)));
    let more = Cond::Compare(Value::Expr(Box::new(toughness())), Cmp::Ge, party);
    let refused = |x: &str| Err(x.into());
    assert_eq!(row_of(dies, more).map(|_| ()), refused("engine:intervening if Compare"));
    // CR 508.3a: whom an attack names is not the player its trigger names.
    let attacks = TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source));
    let that = row_of(attacks, at_least(Expr::PartySize(PlayerRef::EventSubject), 4));
    assert_eq!(that.map(|_| ()), refused("engine:intervening if of that player"));
}
