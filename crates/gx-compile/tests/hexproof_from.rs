//! Compilation of `Keyword::HexproofFrom` (CR 702.11d, 702.11e) into the
//! signature bit and the face's colour and card-type masks; a quality those
//! masks cannot hold refuses by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{compile, types};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::filter::{CardType, Colour, Filter};
use gx_ir::keyword::Keyword;
use gx_prog::op::d02_ir_program_filters::signature_keywords as kw;

fn compiled(quality: Filter) -> Result<gx_compile::layout::Row, String> {
    let card = Card {
        types: vec![CardType::Creature],
        pt: Some((2, 2)),
        abilities: vec![Ability::Keyword(Keyword::HexproofFrom(Box::new(quality)))],
        ..Card::default()
    };
    compile(&card, &Subtypes::default())
}

/// CR 702.11d: a colour quality is a bit of the colour mask.
#[test]
fn a_colour_quality_sets_the_colour_mask() {
    let row = compiled(Filter::Colour(Colour::B)).expect("compiles");
    assert_ne!(row.keywords & kw::HEXPROOF_FROM, 0);
    assert_eq!(row.keywords & kw::HEXPROOF, 0);
    assert_eq!(row.mech.hexproof_colours, 1 << 2);
    assert_eq!(row.mech.hexproof_types, 0);
}

/// CR 702.11d: "from red and from blue" is the union of the qualities.
#[test]
fn several_qualities_union() {
    let row = compiled(Filter::AnyOf(vec![
        Filter::Colour(Colour::R),
        Filter::Colour(Colour::U),
    ]))
    .expect("compiles");
    assert_eq!(row.mech.hexproof_colours, (1 << 3) | (1 << 1));
}

/// CR 702.11d: "hexproof from instants" is a card-type quality.
#[test]
fn a_card_type_quality_sets_the_type_mask() {
    let row = compiled(Filter::Type(CardType::Instant)).expect("compiles");
    assert_eq!(row.mech.hexproof_types, types::INSTANT);
    assert_eq!(row.mech.hexproof_colours, 0);
}

/// CR 702.11d, 105.2a-c: monocoloured, multicoloured and colourless qualities
/// sit in bits 5..=7 of the colour mask.
#[test]
fn colour_count_qualities_set_high_colour_bits() {
    let mono = compiled(Filter::AllOf(vec![
        Filter::Not(Box::new(Filter::Multicoloured)),
        Filter::Not(Box::new(Filter::Colourless)),
    ]))
    .expect("monocoloured compiles");
    assert_eq!(mono.mech.hexproof_colours, 1 << 7);
    assert_eq!(mono.mech.hexproof_types, 0);

    let multi = compiled(Filter::Multicoloured).expect("multicoloured compiles");
    assert_eq!(multi.mech.hexproof_colours, 1 << 6);

    let none = compiled(Filter::Colourless).expect("colourless compiles");
    assert_eq!(none.mech.hexproof_colours, 1 << 5);
}

/// A quality the masks cannot hold refuses instead of being dropped.
#[test]
fn another_quality_refuses() {
    let got = compiled(Filter::Subtype("Wall".into())).err();
    assert_eq!(got.as_deref(), Some("engine:hexproof quality"));
}
