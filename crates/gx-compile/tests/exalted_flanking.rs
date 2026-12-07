//! Compilation of `Keyword::Exalted` (CR 702.83a) and `Keyword::Flanking`
//! (CR 702.25a) into signature bits, and refusal when a face has multiple
//! instances of either (CR 702.83b, 702.25b).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{compile, keyword_bit};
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
fn exalted_compiles_to_signature_bit() {
    let st = Subtypes::default();
    assert_eq!(keyword_bit(Keyword::Exalted), kw::EXALTED);
    let row = compile(
        &creature_with(vec![Ability::Keyword(Keyword::Exalted)]),
        &st,
    )
    .expect("exalted creature compiles");
    assert_ne!(row.keywords & kw::EXALTED, 0);
    assert_eq!(row.keywords & kw::FLANKING, 0);
}

#[test]
fn flanking_compiles_to_signature_bit() {
    let st = Subtypes::default();
    assert_eq!(keyword_bit(Keyword::Flanking), kw::FLANKING);
    let row = compile(
        &creature_with(vec![Ability::Keyword(Keyword::Flanking)]),
        &st,
    )
    .expect("flanking creature compiles");
    assert_ne!(row.keywords & kw::FLANKING, 0);
    assert_eq!(row.keywords & kw::EXALTED, 0);
}

#[test]
fn exalted_and_flanking_together_set_both_bits() {
    let st = Subtypes::default();
    let row = compile(
        &creature_with(vec![
            Ability::Keyword(Keyword::Exalted),
            Ability::Keyword(Keyword::Flanking),
        ]),
        &st,
    )
    .expect("creature with both exalted and flanking compiles");
    assert_ne!(row.keywords & kw::EXALTED, 0);
    assert_ne!(row.keywords & kw::FLANKING, 0);
}

#[test]
fn two_exalted_instances_refuse() {
    let st = Subtypes::default();
    let card = creature_with(vec![
        Ability::Keyword(Keyword::Exalted),
        Ability::Keyword(Keyword::Exalted),
    ]);
    assert_eq!(compile(&card, &st).unwrap_err(), "engine:keyword instances");
}

#[test]
fn two_flanking_instances_refuse() {
    let st = Subtypes::default();
    let card = creature_with(vec![
        Ability::Keyword(Keyword::Flanking),
        Ability::Keyword(Keyword::Flanking),
    ]);
    assert_eq!(compile(&card, &st).unwrap_err(), "engine:keyword instances");
}

/// CR 702.83a, 702.25a: dynamically granting exalted or flanking via a static
/// ability or continuous effect compiles: both triggers read the Layer 6
/// characteristics of the creature that attacks or blocks, so a granted bit
/// fires like a printed one.
#[test]
fn granted_exalted_and_flanking_compile_in_static_and_effect() {
    let st = Subtypes::default();
    for kw in [Keyword::Exalted, Keyword::Flanking] {
        let static_card = creature_with(vec![Ability::Static(StaticAbility {
            scope: Scope::This,
            changes: vec![Change::GrantKeyword(kw.clone())],
            cond: None,
        })]);
        assert!(
            compile(&static_card, &st).is_ok(),
            "a static grant of {kw:?} compiles"
        );

        let effect_card = Card {
            types: vec![CardType::Instant],
            abilities: vec![Ability::Spell(Body {
                targets: Vec::new(),
                effects: vec![Effect::Continuous(Continuous {
                    duration: gx_ir::continuous::Duration::EndOfTurn,
                    changes: vec![Change::GrantKeyword(kw.clone())],
                    on: Recipient::Objects(ObjSet::One(ObjRef::Source)),
                })],
                ..Default::default()
            })],
            ..Card::default()
        };
        assert!(
            compile(&effect_card, &st).is_ok(),
            "an effect grant of {kw:?} compiles"
        );
    }
}
