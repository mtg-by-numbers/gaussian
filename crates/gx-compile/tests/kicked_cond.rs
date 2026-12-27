//! Intervening "if it was kicked" trigger condition (CR 702.33d, 603.4; #914):
//! `Effect::Intervening(Cond::Kicked)` on an enters trigger compiles to a
//! trigger row with `cond::KICKED` (and retains the resolution-time
//! `GET ctx.self, #KICKS` guard). `Not(Kicked)` is the same row negated, a pair
//! holding `Kicked` is a compound row; a one-member `All`/`Any` and `Kicked` on a leave
//! trigger refuse.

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
                ..Default::default()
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
fn one_member_and_unlowered_kicked_compounds_still_refuse() {
    let st = Subtypes::default();

    let all_single = creature_with_trigger(self_enters(), Cond::All(vec![Cond::Kicked]));
    assert_eq!(
        layout::compile(&all_single, &st).unwrap_err(),
        "engine:intervening if reads Get"
    );

    let any_single = creature_with_trigger(self_enters(), Cond::Any(vec![Cond::Kicked]));
    assert_eq!(
        layout::compile(&any_single, &st).unwrap_err(),
        "engine:intervening if reads Get"
    );
}

/// CR 603.4: "if it wasn't kicked" is the kick test negated (`cmp` 1), and
/// "if it was kicked and it is a creature" is a two-member `ALL_OF` row.
#[test]
fn not_kicked_and_a_kicked_pair_compile() {
    let st = Subtypes::default();
    let trig = |c: Cond| {
        let row = layout::compile(&creature_with_trigger(self_enters(), c), &st).unwrap();
        row.triggers[0].clone()
    };
    let not_kicked = trig(Cond::Not(Box::new(Cond::Kicked)));
    assert_eq!(
        (not_kicked.cond.kind, not_kicked.cond.cmp),
        (cond::KICKED, 1)
    );
    let pair = trig(Cond::All(vec![
        Cond::Kicked,
        Cond::Is(ObjRef::Source, Filter::Type(CardType::Creature)),
    ]));
    assert_eq!(pair.cond.kind, cond::ALL_OF);
    assert_eq!(pair.members[0].kind, cond::KICKED);
    assert_eq!(pair.members[1].kind, cond::SOURCE);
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
