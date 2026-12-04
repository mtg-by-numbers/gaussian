//! The real-card program serves the exile-instead replacement and its token
//! (CR 614.1a, 614.6, 111.1): the `ZoneMove` row of the `Die` class, and the
//! card id of the token face the rider creates (`Program::repl_token`), a row
//! past the cards with the recipe's characteristics. A card with no rider
//! answers `0`.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_front::ir::ability::{Ability, Repl};
use gx_front::ir::card::Card;
use gx_front::ir::filter::{CardType, Colour, Filter, PlayerRef, Relation};
use gx_front::ir::tokens::{CreateTokens, TokenFace};
use gx_front::ir::value::Value;
use gx_front::lower::Lowered;
use gx_state::event::EventKind;
use gx_view::ce::part::Program;
use gx_view::repl_index::{filter, routine};

fn lowered(abilities: Vec<Ability>) -> Lowered {
    Lowered {
        card: Card {
            types: vec![CardType::Creature],
            pt: Some((2, 2)),
            abilities,
            ..Card::default()
        },
        ..Lowered::default()
    }
}

#[test]
fn the_rider_token_is_served() {
    let lord = lowered(vec![Ability::Replacement(Repl::DiesExileInstead {
        objects: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::Opponent),
            Filter::Not(Box::new(Filter::Token)),
        ]),
        token: Box::new(CreateTokens {
            count: Value::Fixed(1),
            who: PlayerRef::You,
            face: TokenFace {
                types: vec![CardType::Creature],
                subtypes: vec!["Zombie".to_owned()],
                colours: vec![Colour::B],
                pt: Some((2, 2)),
                ..TokenFace::default()
            },
        }),
    })]);
    let plain = lowered(Vec::new());
    let refs = [&lord, &plain];
    let b = RealBook::of(&refs).expect("compiles");
    let defs = b.repl_defs(1, 0);
    assert_eq!(defs.len(), 1);
    assert_eq!(defs[0].kind, EventKind::ZoneMove);
    assert_eq!(defs[0].affected, filter::OPPONENT_NONTOKEN_CREATURE);
    assert_eq!(defs[0].routine, routine::code(routine::EXILE_RIDER, 0));
    let token = b.repl_token(1, 0);
    assert!(token > 2, "a token row past the cards: {token}");
    let face = b.face(token, 0);
    assert_eq!((face.power, face.toughness), (2, 2));
    assert_eq!(b.repl_token(1, 1), 0);
    assert_eq!(b.repl_token(2, 0), 0);
}
