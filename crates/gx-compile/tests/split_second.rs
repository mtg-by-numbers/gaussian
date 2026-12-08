//! Compilation of `Keyword::SplitSecond` (CR 702.61) into its signature bit.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{compile, keyword_bit};
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::filter::CardType;
use gx_ir::keyword::Keyword;
use gx_prog::op::d02_ir_program_filters::signature_keywords as kw;

/// Real instant with split second: destroy target artifact or enchantment (CR 702.61a).
const SPLIT_SECOND_INSTANT: &str = "3e39224c-72ce-4ecc-aa17-12c071ea1f3e";

fn instant_with(abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Instant],
        abilities,
        ..Card::default()
    }
}

#[test]
fn split_second_compiles_to_signature_bit() {
    let st = Subtypes::default();
    assert_eq!(keyword_bit(Keyword::SplitSecond), kw::SPLIT_SECOND);
    let row = compile(
        &instant_with(vec![Ability::Keyword(Keyword::SplitSecond)]),
        &st,
    )
    .expect("split second instant compiles");
    assert_ne!(row.keywords & kw::SPLIT_SECOND, 0);
}

#[test]
fn real_split_second_face_compiles_with_signature_bit() {
    let Some(dir) = ogram::default_dir() else {
        println!("split_second: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    let st = Subtypes::default();
    let lowered = ix
        .lower_one(SPLIT_SECOND_INSTANT)
        .expect("lower_one succeeds")
        .expect("split second face lowers");
    let row = compile(&lowered.card, &st).expect("split second face compiles");
    assert_ne!(row.keywords & kw::SPLIT_SECOND, 0);
}
