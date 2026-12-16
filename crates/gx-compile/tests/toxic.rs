//! Printed `Keyword::Toxic(n)` compiles into `kw::TOXIC` and sums into
//! `row.mech.toxic` (CR 702.164a-b); granted `Keyword::Toxic(n)` in a static
//! ability or continuous effect compiles to `Op::AddKeywords(kw::TOXIC | n << 56)`
//! (CR 702.164a-b, 613.1f).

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
fn granted_toxic_compiles_in_effect_and_static() {
    use gx_compile::statics::Op;
    let st = Subtypes::default();
    let effect_card = Card {
        types: vec![CardType::Instant],
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects: vec![Effect::Continuous(Continuous {
                duration: gx_ir::continuous::Duration::EndOfTurn,
                changes: vec![
                    Change::GrantKeyword(Keyword::Flying),
                    Change::GrantKeyword(Keyword::Toxic(1)),
                ],
                on: Recipient::Objects(ObjSet::One(ObjRef::Source)),
            })],
            ..Default::default()
        })],
        ..Card::default()
    };
    let row = compile(&effect_card, &st).expect("effect granting toxic compiles");
    let ops: Vec<Op> = row.effects.spell[0].iter().map(|p| p.op).collect();
    assert_eq!(
        ops,
        [
            Op::AddKeywords(kw::FLYING),
            Op::AddKeywords(kw::TOXIC | 1u64 << gx_compile::layout::TOXIC_ARG),
        ]
    );

    let static_card = creature_with(vec![Ability::Static(StaticAbility {
        scope: Scope::This,
        changes: vec![Change::GrantKeyword(Keyword::Toxic(2))],
        cond: None,
    })]);
    let row = compile(&static_card, &st).expect("static granting toxic compiles");
    let ops: Vec<Op> = row.statics[0].parts.iter().map(|p| p.op).collect();
    assert_eq!(
        ops,
        [Op::AddKeywords(
            kw::TOXIC | 2u64 << gx_compile::layout::TOXIC_ARG
        )]
    );

    gx_compile::toggle::with(Some("granted-toxic-no-value"), || {
        let row = compile(&static_card, &st).expect("toggle compiles");
        let ops: Vec<Op> = row.statics[0].parts.iter().map(|p| p.op).collect();
        assert_eq!(ops, [Op::AddKeywords(kw::TOXIC)]);
    });

    let zero_static = creature_with(vec![Ability::Static(StaticAbility {
        scope: Scope::This,
        changes: vec![Change::GrantKeyword(Keyword::Toxic(0))],
        cond: None,
    })]);
    assert_eq!(
        compile(&zero_static, &st).unwrap_err(),
        "engine:keyword bit"
    );
}
