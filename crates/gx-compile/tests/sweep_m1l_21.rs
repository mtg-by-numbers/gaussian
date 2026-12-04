//! M1L-21 compile: a token created tapped (CR 111.1, 614.1d).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::tokens;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Colour, PlayerRef};
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::Value;
use gx_prog::enter::flags;

/// A 2/2 black Zombie token recipe.
fn zombie() -> TokenFace {
    TokenFace {
        types: vec![CardType::Creature],
        subtypes: vec!["Zombie".into()],
        colours: vec![Colour::B],
        pt: Some((2, 2)),
        ..TokenFace::default()
    }
}

fn make(count: i32) -> Box<CreateTokens> {
    Box::new(CreateTokens {
        count: Value::Fixed(count),
        who: PlayerRef::You,
        face: zombie(),
    })
}

/// A sorcery whose spell is `effects`.
fn sorcery(effects: Vec<Effect>) -> Card {
    Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects,
        })],
        ..Card::default()
    }
}

/// CR 614.1d: a tapped creation's token face enters tapped.
#[test]
fn a_tapped_creation_makes_a_tapped_face() {
    let card = sorcery(vec![Effect::CreateTokensTapped(make(13))]);
    let faces = tokens::rows(&card, &Subtypes::default()).expect("the tapped creation compiles");
    let [face] = faces.spell.as_slice() else {
        panic!("one face, got {}", faces.spell.len());
    };
    assert!(face.tapped);
    assert_eq!(face.row.enter.entry().flags & flags::TAPPED, flags::TAPPED);
    layout::compile(&card, &Subtypes::default()).expect("the whole card compiles");
}

/// An untapped creation of the same recipe has no entry: the two are two faces.
#[test]
fn a_tapped_and_an_untapped_creation_are_two_faces() {
    let card = sorcery(vec![
        Effect::CreateTokens(make(1)),
        Effect::CreateTokensTapped(make(1)),
    ]);
    let faces = tokens::rows(&card, &Subtypes::default()).expect("compiles");
    let [plain, tapped] = faces.spell.as_slice() else {
        panic!("two faces, got {}", faces.spell.len());
    };
    assert_eq!(plain.key, tapped.key);
    assert!(!plain.tapped && tapped.tapped);
    assert_eq!(plain.row.enter.entry().flags & flags::TAPPED, 0);
    assert_eq!(
        tapped.row.enter.entry().flags & flags::TAPPED,
        flags::TAPPED
    );
}

/// A count of 0 makes no token and no face, tapped or not.
#[test]
fn a_tapped_creation_of_none_has_no_face() {
    let card = sorcery(vec![Effect::CreateTokensTapped(make(0))]);
    let faces = tokens::rows(&card, &Subtypes::default()).expect("compiles");
    assert!(faces.spell.is_empty());
}
