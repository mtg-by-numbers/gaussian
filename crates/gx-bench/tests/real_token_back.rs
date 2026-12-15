//! The real-card program serves a transforming token (CR 111.10i, 712.1,
//! 701.53b): its card id has the transforming layout and a face 1 that is its
//! own row, with the back face's characteristics and a name id of its own; two
//! cards that create it share one token id, and a card's own two faces are
//! still served beside it.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_front::ir::ability::Ability;
use gx_front::ir::card::{Card, Layout};
use gx_front::ir::effect::{Body, Effect};
use gx_front::ir::filter::{CardType, PlayerRef};
use gx_front::ir::tokens::{CreateTokens, TokenFace};
use gx_front::ir::value::Value;
use gx_front::lower::Lowered;
use gx_view::ce::part::Program;

fn creature(power: i16) -> Card {
    Card { types: vec![CardType::Creature], pt: Some((power, power)), ..Card::default() }
}

fn spell() -> Lowered {
    let back = TokenFace { types: vec![CardType::Creature], pt: Some((0, 0)), ..TokenFace::default() };
    let face = TokenFace {
        types: vec![CardType::Artifact],
        back: Some(Box::new(back)),
        ..TokenFace::default()
    };
    let make = Effect::CreateTokens(Box::new(CreateTokens { count: Value::Fixed(1), who: PlayerRef::You, face }));
    let body = Body { effects: vec![make], ..Default::default() };
    let card = Card { types: vec![CardType::Sorcery], abilities: vec![Ability::Spell(body)], ..Card::default() };
    Lowered { card, ..Lowered::default() }
}

#[test]
fn a_transforming_token_has_the_layout_and_a_back_row() {
    let two_faced = Lowered {
        card: creature(1),
        layout: Layout::Transforming,
        faces: vec![creature(3)],
        ..Lowered::default()
    };
    let (a, b) = (spell(), spell());
    let refs = [&two_faced, &a, &b];
    let book = RealBook::of(&refs).expect("compiles");
    assert_eq!(book.len(), 3);
    // One token for both cards: the first row past them.
    let token = 4;
    assert_eq!(book.layout(token), Layout::Transforming as u8);
    assert_eq!(book.layout(5), 0, "no second token");
    let (front, back) = (book.face(token, 0), book.face(token, 1));
    assert_ne!(front.types, back.types);
    assert_eq!((back.power, back.toughness, back.mana_value), (0, 0, 0));
    assert_ne!(front.name, back.name, "a name id of its own (CR 111.4)");
    // The card's own back face is served too, and is not the token's.
    assert_eq!((book.layout(1), book.face(1, 1).power), (Layout::Transforming as u8, 3));
    assert_ne!(book.face(1, 1).name, back.name);
    assert!(book.features().faces);
}
