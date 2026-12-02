//! A token face with devoid is colourless (CR 702.114a, 604.3, 613.3): the
//! recipe's colours do not come back after the card path zeroes them.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::tokens;
use gx_ir::ability::Ability;
use gx_ir::filter::{CardType, Colour};
use gx_ir::keyword::Keyword;
use gx_ir::tokens::TokenFace;

fn spirit(abilities: Vec<Ability>) -> TokenFace {
    TokenFace {
        types: vec![CardType::Creature],
        supertypes: vec![],
        subtypes: vec!["Spirit".into()],
        colours: vec![Colour::R],
        pt: Some((1, 1)),
        abilities,
    }
}

#[test]
fn a_devoid_token_face_is_colourless() {
    let f = spirit(vec![Ability::Keyword(Keyword::Devoid)]);
    let row = tokens::face(&f, &Subtypes::default())
        .expect("compiles")
        .row;
    assert_eq!(row.colours, 0);
}

#[test]
fn a_token_face_without_devoid_keeps_its_colour() {
    let row = tokens::face(&spirit(vec![]), &Subtypes::default())
        .expect("compiles")
        .row;
    assert_eq!(row.colours, 1 << 3);
}
