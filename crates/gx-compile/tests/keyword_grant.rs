//! Limitation `engine:keyword bit`: granting a keyword without a signature bit
//! refuses rather than emitting a no-op `AddKeywords(0)`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_compile::statics::{self, Op};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::continuous::Continuous;
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{CardType, ObjRef, ObjSet};
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope, StaticAbility};
use gx_prog::op::d02_ir_program_filters::signature_keywords as kw;

fn spell_grant(keyword: Keyword) -> Card {
    Card {
        types: vec![CardType::Instant],
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects: vec![Effect::Continuous(Continuous {
                duration: gx_ir::continuous::Duration::EndOfTurn,
                changes: vec![Change::GrantKeyword(keyword)],
                on: Recipient::Objects(ObjSet::One(ObjRef::Source)),
            })],
            ..Default::default()
        })],
        ..Card::default()
    }
}

fn static_grant(keyword: Keyword) -> StaticAbility {
    StaticAbility {
        scope: Scope::Objects(ObjSet::One(ObjRef::Source)),
        changes: vec![Change::GrantKeyword(keyword)],
        cond: None,
    }
}

/// Limitation `engine:keyword bit`: a spell effect granting a keyword with no
/// signature bit refuses rather than emitting `AddKeywords(0)`.
#[test]
fn spell_grant_without_signature_bit_refuses() {
    let e = compile(
        &spell_grant(Keyword::TrampleOverPlaneswalkers),
        &Subtypes::default(),
    )
    .expect_err("keyword without signature bit must refuse");
    assert_eq!(e, "engine:keyword bit");
}

/// Limitation `engine:keyword bit`: a static ability granting a keyword with no
/// signature bit refuses rather than emitting `AddKeywords(0)`.
#[test]
fn static_grant_without_signature_bit_refuses() {
    let e = statics::row(
        &static_grant(Keyword::TrampleOverPlaneswalkers),
        &Subtypes::default(),
        &mut Vec::new(),
    )
    .expect_err("keyword without signature bit must refuse");
    assert_eq!(e, "engine:keyword bit");
}

/// Guard: a spell effect granting a signature keyword compiles to `AddKeywords`.
#[test]
fn spell_grant_with_signature_bit_compiles() {
    let row = compile(&spell_grant(Keyword::Flying), &Subtypes::default()).expect("compiles");
    let ops: Vec<Op> = row.effects.spell[0].iter().map(|p| p.op).collect();
    assert_eq!(ops, [Op::AddKeywords(kw::FLYING)]);
}

/// Guard: a static ability granting a signature keyword compiles to `AddKeywords`.
#[test]
fn static_grant_with_signature_bit_compiles() {
    let row = statics::row(
        &static_grant(Keyword::Flying),
        &Subtypes::default(),
        &mut Vec::new(),
    )
    .expect("compiles");
    let ops: Vec<Op> = row.parts.iter().map(|p| p.op).collect();
    assert_eq!(ops, [Op::AddKeywords(kw::FLYING)]);
}

/// CR 702.16a, 613.1f: a spell effect granting protection from red carries
/// the red bit at `PROTECTION_ARG` beside the keyword bit.
#[test]
fn spell_grant_of_protection_carries_its_colours() {
    let row = compile(
        &spell_grant(Keyword::Protection(1 << 3)),
        &Subtypes::default(),
    )
    .expect("compiles");
    let ops: Vec<Op> = row.effects.spell[0].iter().map(|p| p.op).collect();
    let red = kw::PROTECTION | 8 << gx_compile::layout::PROTECTION_ARG;
    assert_eq!(ops, [Op::AddKeywords(red)]);
}

/// CR 702.16a, 702.16g, 613.1f: a static granting protection from black and
/// from red carries both colour bits.
#[test]
fn static_grant_of_protection_carries_its_colours() {
    let row = statics::row(
        &static_grant(Keyword::Protection(4 | 8)),
        &Subtypes::default(),
        &mut Vec::new(),
    )
    .expect("compiles");
    let ops: Vec<Op> = row.parts.iter().map(|p| p.op).collect();
    let black_red = kw::PROTECTION | 12 << gx_compile::layout::PROTECTION_ARG;
    assert_eq!(ops, [Op::AddKeywords(black_red)]);
}

/// CR 702.14a, 613.1f: spell and static grants of landwalk carry the landwalk
/// mask / variant byte at `LANDWALK_ARG` beside `kw::LANDWALK`.
#[test]
fn spell_and_static_grants_of_landwalk_carry_their_byte() {
    let row = compile(
        &spell_grant(Keyword::Landwalk(1 << 4)),
        &Subtypes::default(),
    )
    .expect("spell landwalk grant compiles");
    let ops: Vec<Op> = row.effects.spell[0].iter().map(|p| p.op).collect();
    let forest = kw::LANDWALK | (1u64 << 4) << gx_compile::layout::LANDWALK_ARG;
    assert_eq!(ops, [Op::AddKeywords(forest)]);

    let row = statics::row(
        &static_grant(Keyword::Landwalk(1 << 1)),
        &Subtypes::default(),
        &mut Vec::new(),
    )
    .expect("static basic landwalk grant compiles");
    let ops: Vec<Op> = row.parts.iter().map(|p| p.op).collect();
    let island = kw::LANDWALK | (1u64 << 1) << gx_compile::layout::LANDWALK_ARG;
    assert_eq!(ops, [Op::AddKeywords(island)]);

    let row = statics::row(
        &static_grant(Keyword::Landwalk(7 << 5)),
        &Subtypes::default(),
        &mut Vec::new(),
    )
    .expect("static nonbasic landwalk grant compiles");
    let ops: Vec<Op> = row.parts.iter().map(|p| p.op).collect();
    let artifact = kw::LANDWALK | (7u64 << 5) << gx_compile::layout::LANDWALK_ARG;
    assert_eq!(ops, [Op::AddKeywords(artifact)]);
}

/// CR 702.14a, 702.14e: printed basic and non-basic landwalk combine in
/// `Mech::landwalk`, duplicate non-basic instances are idempotent, and two
/// distinct printed non-basic variants refuse.
#[test]
fn printed_landwalk_variant_packing() {
    let mut card = Card {
        types: vec![CardType::Creature],
        pt: Some((2, 2)),
        abilities: vec![
            Ability::Keyword(Keyword::Landwalk(1 << 1)),
            Ability::Keyword(Keyword::Landwalk(1 << 5)),
            Ability::Keyword(Keyword::Landwalk(1 << 5)),
        ],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("basic + nonbasic compiles");
    assert_eq!(row.mech.landwalk, (1 << 1) | (1 << 5));

    card.abilities
        .push(Ability::Keyword(Keyword::Landwalk(2 << 5)));
    assert_eq!(
        compile(&card, &Subtypes::default()).unwrap_err(),
        "engine:landwalk variant"
    );
}
