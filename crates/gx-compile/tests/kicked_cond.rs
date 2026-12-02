//! Intervening "if it was kicked" trigger condition (CR 702.33d, 603.4; #914):
//! `Effect::Intervening(Cond::Kicked)` on an enters trigger compiles to a
//! trigger row with `cond::KICKED` (and retains the resolution-time
//! `GET ctx.self, #KICKS` guard). `Not(Kicked)`, `All`/`Any` containing
//! `Kicked`, and `Kicked` on a leave trigger refuse.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::assemble_text;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::Value;
use gx_prog::spell::cond;

fn creature_with_trigger(event: TriggerEvent, cond_ir: Cond) -> Card {
    Card {
        types: vec![CardType::Creature],
        cost: Some(ManaCost {
            generic: 1,
            ..ManaCost::default()
        }),
        pt: Some((2, 2)),
        abilities: vec![Ability::Triggered {
            event,
            body: Body {
                targets: Vec::new(),
                effects: vec![
                    Effect::Intervening(cond_ir),
                    Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(2)),
                ],
            },
        }],
        ..Card::default()
    }
}

fn self_enters() -> TriggerEvent {
    TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Battlefield,
        objects: Filter::SameObject(ObjRef::Source),
    }
}

#[test]
fn enters_trigger_intervening_kicked_compiles_with_kicked_cond() {
    let card = creature_with_trigger(self_enters(), Cond::Kicked);
    let row = layout::compile(&card, &Subtypes::default()).expect("enters if kicked compiles");
    assert_eq!(row.triggers.len(), 1);
    let trig = &row.triggers[0];
    assert_eq!(trig.cond.kind, cond::KICKED);
    assert_eq!(trig.cond.cmp, 0);
    assert_eq!(trig.cond.value, 0);
    let want = assemble_text(
        "GET r0, ctx.self, #7\n\
         NE r0, r0, #0\n\
         JUMP_IF r0, #4\n\
         RET\n\
         GAIN_LIFE ctx.controller, #2\n\
         RET",
    )
    .expect("expected ops");
    assert_eq!(format!("{:?}", trig.ops), format!("{want:?}"));
}

#[test]
fn negated_and_compound_kicked_intervening_if_still_refuse() {
    let st = Subtypes::default();

    let not_kicked = creature_with_trigger(self_enters(), Cond::Not(Box::new(Cond::Kicked)));
    assert_eq!(
        layout::compile(&not_kicked, &st).unwrap_err(),
        "engine:intervening if Not"
    );

    let all_single = creature_with_trigger(self_enters(), Cond::All(vec![Cond::Kicked]));
    assert_eq!(
        layout::compile(&all_single, &st).unwrap_err(),
        "engine:intervening if All"
    );

    let all_pair = creature_with_trigger(
        self_enters(),
        Cond::All(vec![
            Cond::Kicked,
            Cond::Is(ObjRef::Source, Filter::Type(CardType::Creature)),
        ]),
    );
    assert_eq!(
        layout::compile(&all_pair, &st).unwrap_err(),
        "engine:intervening if All"
    );

    let any_single = creature_with_trigger(self_enters(), Cond::Any(vec![Cond::Kicked]));
    assert_eq!(
        layout::compile(&any_single, &st).unwrap_err(),
        "engine:intervening if Any"
    );
}

#[test]
fn leave_trigger_intervening_kicked_refuses() {
    let st = Subtypes::default();

    let leaves = creature_with_trigger(
        TriggerEvent::Leaves(Filter::SameObject(ObjRef::Source)),
        Cond::Kicked,
    );
    assert_eq!(
        layout::compile(&leaves, &st).unwrap_err(),
        "engine:intervening if Kicked on leave"
    );

    let dies = creature_with_trigger(
        TriggerEvent::ZoneChange {
            from: Some(Zone::Battlefield),
            to: Zone::Graveyard,
            objects: Filter::SameObject(ObjRef::Source),
        },
        Cond::Kicked,
    );
    assert_eq!(
        layout::compile(&dies, &st).unwrap_err(),
        "engine:intervening if Kicked on leave"
    );
}
