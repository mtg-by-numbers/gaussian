//! Compilation of `Keyword::Phasing` (CR 702.26) into its signature bit.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{compile, keyword_bit};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::filter::CardType;
use gx_ir::keyword::Keyword;
use gx_prog::op::d02_ir_program_filters::signature_keywords as kw;

fn creature_with(abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Creature],
        pt: Some((4, 4)),
        abilities,
        ..Card::default()
    }
}

#[test]
fn phasing_compiles_to_signature_bit() {
    let st = Subtypes::default();
    assert_eq!(keyword_bit(Keyword::Phasing), kw::PHASING);
    let row = compile(
        &creature_with(vec![Ability::Keyword(Keyword::Phasing)]),
        &st,
    )
    .expect("phasing creature compiles");
    assert_ne!(row.keywords & kw::PHASING, 0);
}
