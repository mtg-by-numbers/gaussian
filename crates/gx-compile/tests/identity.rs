//! Colour identity computed at compile (CR 903.4, 903.4c, 903.4d): the mana
//! cost's colours, the rules text's mana symbols, never a basic land type's
//! intrinsic ability (reminder text), and the union over faces.

gx_alloc::install!();

use gx_compile::poc::{compile, identity};
use gx_ir::poc::{Card, CardType, Cost, Mana};

fn card(types: Vec<CardType>, pips: [u8; 6], taps_for: Vec<Mana>, text: u8) -> Card {
    Card {
        types,
        basic: false,
        legendary: false,
        cost: Some(Cost { pips, generic: 1 }),
        pt: Some((1, 1)),
        keywords: Vec::new(),
        taps_for,
        spell: None,
        text_colours: text,
    }
}

/// CR 903.4: the mana cost's coloured symbols; generic adds none.
#[test]
fn cost_colours_are_the_identity() {
    let c = card(vec![CardType::Creature], [1, 0, 0, 2, 0, 0], vec![], 0);
    assert_eq!(compile(&c).unwrap().identity, 0b0_1001, "W and R");
}

/// CR 903.4: a printed mana symbol in the rules text counts; colourless
/// mana adds no colour.
#[test]
fn rules_text_mana_symbols_count() {
    let c = card(
        vec![CardType::Creature],
        [0, 0, 0, 0, 1, 0],
        vec![Mana::B],
        1 << 2,
    );
    assert_eq!(compile(&c).unwrap().identity, 0b1_0100, "G cost, B in text");
}

/// CR 903.4c: a basic land's intrinsic ability is reminder text: a Forest is
/// colourless in identity though it taps for green.
#[test]
fn basic_land_type_adds_no_identity() {
    let mut c = card(vec![CardType::Land], [0; 6], vec![Mana::G], 0);
    c.cost = None;
    c.pt = None;
    c.basic = true;
    assert_eq!(compile(&c).unwrap().identity, 0);
}

/// CR 903.4d: a card's identity is the union over its faces.
#[test]
fn identity_is_the_union_over_faces() {
    let front = compile(&card(
        vec![CardType::Creature],
        [0, 1, 0, 0, 0, 0],
        vec![],
        0,
    ))
    .unwrap();
    let back = compile(&card(
        vec![CardType::Creature],
        [0, 0, 0, 0, 0, 0],
        vec![],
        1 << 3,
    ))
    .unwrap();
    assert_eq!(
        identity(&[front, back]),
        0b0_1010,
        "U front, R indicator or text on the back"
    );
}
