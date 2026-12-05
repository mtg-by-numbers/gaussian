//! `Change::GrantAbility` (CR 613.1f, 113.10) of an activated ability has no
//! routine to serve yet: a static refuses by name, `engine:granted ability
//! kind`, and an effect that grants one refuses the same.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_compile::statics::row;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::continuous::Continuous;
use gx_ir::cost::Cost;
use gx_ir::effect::{Body, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjSet, Zone};
use gx_ir::statics::{Scope, StaticAbility};

fn grant() -> Change {
    Change::GrantAbility(Box::new(Ability::Activated {
        cost: Cost::default(),
        limits: Limits::default(),
        body: Body::default(),
    }))
}

#[test]
fn a_static_grant_refuses_by_name() {
    let s = StaticAbility {
        scope: Scope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Type(CardType::Creature),
        }),
        changes: vec![grant()],
        cond: None,
    };
    let e = row(&s, &Subtypes::default(), &mut Vec::new()).expect_err("refused");
    assert_eq!(e, "engine:granted ability kind");
}

#[test]
fn an_effect_grant_refuses_by_name() {
    let card = Card {
        types: vec![CardType::Instant],
        abilities: vec![Ability::Spell(Body {
            targets: vec![Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: Filter::Type(CardType::Creature),
                players: Players::All,
            }],
            effects: vec![Effect::Continuous(Continuous {
                duration: gx_ir::continuous::Duration::EndOfTurn,
                changes: vec![grant()],
                on: Recipient::Target(0),
            })],
        })],
        ..Card::default()
    };
    let e = compile(&card, &Subtypes::default()).expect_err("refused");
    assert_eq!(e, "engine:granted ability kind");
}
