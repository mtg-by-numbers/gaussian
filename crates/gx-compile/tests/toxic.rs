//! Printed `Keyword::Toxic(n)` compiles into `kw::TOXIC` and sums into
//! `row.mech.toxic` (CR 702.164a-b); granting `Keyword::Toxic` via an effect
//! or static ability refuses as `engine:granted toxic`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::continuous::Continuous;
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{CardType, ObjRef, ObjSet};
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope, StaticAbility};
use gx_prog::op::d02_ir_program_filters::signature_keywords as kw;

fn creature_with(abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Creature],
        pt: Some((2, 2)),
        abilities,
        ..Card::default()
    }
}

#[test]
fn printed_toxic_instances_add_and_set_keyword_bit() {
    let st = Subtypes::default();
    let card = creature_with(vec![
        Ability::Keyword(Keyword::Toxic(1)),
        Ability::Keyword(Keyword::Toxic(2)),
    ]);
    let row = compile(&card, &st).expect("toxic creature compiles");
    assert_ne!(row.keywords & kw::TOXIC, 0);
    assert_eq!(row.mech.toxic, 3);
}

/// CR 702.164b: two equal printed toxic 1 instances total 2 (the guard for
/// gx-front keeping both, review #1339 item 12).
#[test]
fn two_toxic_one_instances_total_two() {
    let st = Subtypes::default();
    let card = creature_with(vec![Ability::Keyword(Keyword::Toxic(1)); 2]);
    let row = compile(&card, &st).expect("toxic creature compiles");
    assert_ne!(row.keywords & kw::TOXIC, 0);
    assert_eq!(row.mech.toxic, 2);
}

#[test]
fn granted_toxic_refuses_in_effect_and_static() {
    let st = Subtypes::default();
    let effect_card = Card {
        types: vec![CardType::Instant],
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects: vec![Effect::Continuous(Continuous {
                duration: gx_ir::continuous::Duration::EndOfTurn,
                changes: vec![Change::GrantKeyword(Keyword::Toxic(1))],
                on: Recipient::Objects(ObjSet::One(ObjRef::Source)),
            })],
            ..Default::default()
        })],
        ..Card::default()
    };
    assert_eq!(
        compile(&effect_card, &st).unwrap_err(),
        "engine:granted toxic"
    );

    let static_card = creature_with(vec![Ability::Static(StaticAbility {
        scope: Scope::This,
        changes: vec![Change::GrantKeyword(Keyword::Toxic(1))],
        cond: None,
    })]);
    assert_eq!(
        compile(&static_card, &st).unwrap_err(),
        "engine:granted toxic"
    );
}
