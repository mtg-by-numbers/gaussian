//! Compilation of `Keyword::Changeling` (CR 702.73a, 604.3) into the face's
//! signature bit, which layer 4 reads in every zone.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{compile, keyword_bit};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::filter::CardType;
use gx_ir::keyword::Keyword;
use gx_prog::op::d02_ir_program_filters::signature_keywords as kw;

/// CR 702.73a: a changeling creature carries the bit; one without does not.
#[test]
fn changeling_compiles_to_its_signature_bit() {
    let card = |abilities| Card {
        types: vec![CardType::Creature],
        pt: Some((2, 2)),
        abilities,
        ..Card::default()
    };
    assert_eq!(keyword_bit(Keyword::Changeling), kw::CHANGELING);
    let st = Subtypes::default();
    let row = compile(&card(vec![Ability::Keyword(Keyword::Changeling)]), &st)
        .expect("a changeling creature compiles");
    assert_ne!(row.keywords & kw::CHANGELING, 0);
    let plain = compile(&card(vec![]), &st).expect("a vanilla creature compiles");
    assert_eq!(plain.keywords & kw::CHANGELING, 0);
}
