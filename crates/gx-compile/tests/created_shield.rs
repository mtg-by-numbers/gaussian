//! Compiling a shield a resolution creates (CR 615.1, 615.3): the `SHIELD` op
//! stages a body shield row in the spell's routine, and the definition the
//! program serves by that routine carries the shield's combat qualifier and
//! its source clause — creatures that are not `Spider`, the subtype id in the
//! routine's argument. An ability that is not a spell's cannot serve one, so
//! it refuses.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::replace::{self, filter, flags, qual, routine};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, Zone};
use gx_ir::shield::CreatedShield;
use gx_prog::op::disassemble;

fn shield(combat_only: bool) -> Effect {
    Effect::CreateShield(Box::new(CreatedShield {
        sources: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Not(Box::new(Filter::Subtype("Spider".to_owned()))),
        ]),
        combat_only,
        gain_prevented: false,
    }))
}

fn spell(body: Vec<Effect>) -> Card {
    Card {
        types: vec![CardType::Instant],
        cost: Some(ManaCost {
            generic: 0,
            ..ManaCost::default()
        }),
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects: body,
            ..Default::default()
        })],
        ..Card::default()
    }
}

/// The compiled definition of the spell's created shield.
#[test]
fn a_spells_shield_compiles_to_the_op_and_its_definition() {
    let st = Subtypes::default();
    // The card's own subtypes number first, as a real face's do.
    st.id("Spider").expect("a subtype id");
    let row = layout::compile(&spell(vec![shield(true)]), &st).expect("the shield compiles");
    let mut text = String::new();
    disassemble(&row.ops, &mut text).expect("the routine disassembles");
    assert!(
        text.contains("SHIELD #0, #65535"),
        "the row is all of the event, for the definition's recipients: {text}"
    );
    let [def] = row.created.as_slice() else {
        panic!("one created shield, got {:?}", row.created);
    };
    assert_eq!(def.kind, replace::kind::DAMAGE_DEALT);
    assert_eq!(def.qualifier, qual::COMBAT, "combat damage only");
    assert_eq!(def.flags, flags::PREVENTION);
    assert_eq!(def.affected, filter::ANY, "every recipient");
    assert_eq!(def.source, filter::NON_SUBTYPE_CREATURE);
    assert_eq!(def.routine >> 12, u16::from(routine::SHIELD));
    assert_eq!(
        def.routine & routine::ALL,
        st.lookup("Spider"),
        "the routine's argument is the subtype the sources must lack"
    );
}

/// "Prevent all damage", without the combat qualifier and without a source
/// clause, is the same row with `ANY` in both places.
#[test]
fn every_damage_and_every_source_is_the_plain_row() {
    let row = layout::compile(
        &spell(vec![Effect::CreateShield(Box::new(CreatedShield {
            sources: Filter::Any,
            combat_only: false,
            gain_prevented: false,
        }))]),
        &Subtypes::default(),
    )
    .expect("the shield compiles");
    let [def] = row.created.as_slice() else {
        panic!("one created shield, got {:?}", row.created);
    };
    assert_eq!(def.qualifier, qual::ANY);
    assert_eq!(def.source, filter::ANY);
}

/// A spell that creates two shields lists both, in instruction order.
#[test]
fn a_spell_that_makes_two_shields_lists_both() {
    let row = layout::compile(
        &spell(vec![shield(true), shield(false)]),
        &Subtypes::default(),
    )
    .expect("both shields compile");
    assert_eq!(row.created.len(), 2);
    assert_eq!(row.created[0].qualifier, qual::COMBAT);
    assert_eq!(row.created[1].qualifier, qual::ANY);
}

/// An ability's routine is not a card's, so `Program::repl_routine` cannot
/// serve its definition: the shape refuses by name instead of staging a row
/// nothing serves.
#[test]
fn an_abilitys_shield_refuses() {
    let card = Card {
        types: vec![CardType::Artifact],
        cost: Some(ManaCost {
            generic: 0,
            ..ManaCost::default()
        }),
        abilities: vec![Ability::Activated {
            cost: gx_ir::cost::Cost::default(),
            limits: gx_ir::ability::Limits::default(),
            body: Body {
                targets: Vec::new(),
                effects: vec![shield(true)],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    let err = layout::compile(&card, &Subtypes::default()).expect_err("refused");
    assert_eq!(err, "engine:created shield outside a spell");
}

fn creature_target() -> Target {
    Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    }
}

fn targeted(sources: Filter) -> Card {
    let mut card = spell(vec![Effect::CreateShield(Box::new(CreatedShield {
        sources,
        combat_only: true,
        gain_prevented: false,
    }))]);
    if let Some(Ability::Spell(b)) = card.abilities.first_mut() {
        b.targets = vec![creature_target()];
    }
    card
}

/// CR 615.1, 611.2c, 608.2b: "prevent all combat damage target creature would
/// deal": the row's recipient operand is the target, recorded as the shield is
/// made, and the definition's source clause is the row's own object.
#[test]
fn a_shield_from_the_spells_target_records_the_target() {
    let row = layout::compile(
        &targeted(Filter::SameObject(ObjRef::Target(0))),
        &Subtypes::default(),
    )
    .expect("the target shield compiles");
    let mut text = String::new();
    disassemble(&row.ops, &mut text).expect("the routine disassembles");
    assert!(
        text.contains("SHIELD r0, #65535"),
        "the target is the row's recorded object: {text}"
    );
    let [def] = row.created.as_slice() else {
        panic!("one created shield, got {:?}", row.created);
    };
    assert_eq!(
        def.source,
        filter::SELF,
        "only the recorded object's damage"
    );
    assert_eq!(def.qualifier, qual::COMBAT);
    assert_eq!(def.affected, filter::ANY);
}

/// Any other object reference, and any other shape, stays refused by name.
#[test]
fn another_source_object_still_refuses() {
    for sources in [
        Filter::SameObject(ObjRef::Source),
        Filter::Not(Box::new(Filter::SameObject(ObjRef::Target(0)))),
    ] {
        let err = layout::compile(&targeted(sources), &Subtypes::default()).expect_err("refused");
        assert_eq!(err, "engine:created shield sources");
    }
}
