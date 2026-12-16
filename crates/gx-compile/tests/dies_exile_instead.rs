//! "If a nontoken creature an opponent controls would die, instead exile it and
//! create a token" compiles (CR 614.1a, 614.6, 111.1): one zone-move row of the
//! `Die` class with the `EXILE_RIDER` routine, whose rider index names the
//! face's token face (`Rows::repl`), in printed order. A filter other than the
//! one the engine tests refuses.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_compile::replace::{DIE, class, filter, kind, qual, routine};
use gx_ir::ability::{Ability, Repl};
use gx_ir::card::Card;
use gx_ir::filter::{CardType, Colour, Filter, PlayerRef, Relation};
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::Value;

fn objects(r: Relation) -> Filter {
    Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(r),
        Filter::Not(Box::new(Filter::Token)),
    ])
}

fn repl(objects: Filter, subtype: &str) -> Ability {
    Ability::Replacement(Repl::DiesExileInstead {
        objects,
        token: Box::new(CreateTokens {
            count: Value::Fixed(1),
            who: PlayerRef::You,
            face: TokenFace {
                types: vec![CardType::Creature],
                subtypes: vec![subtype.to_owned()],
                colours: vec![Colour::B],
                pt: Some((2, 2)),
                ..TokenFace::default()
            },
        }),
    })
}

fn card(abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Creature],
        pt: Some((2, 2)),
        abilities,
        ..Card::default()
    }
}

#[test]
fn compiles_to_a_die_row_with_a_rider() {
    let row = compile(
        &card(vec![
            repl(objects(Relation::Opponent), "Zombie"),
            repl(objects(Relation::Opponent), "Spirit"),
        ]),
        &Subtypes::default(),
    )
    .expect("compiles");
    assert_eq!(row.repl.len(), 2);
    for (i, d) in row.repl.iter().enumerate() {
        assert_eq!(d.kind, kind::ZONE_MOVE);
        assert_eq!(d.zq, DIE);
        assert_eq!(d.qualifier, qual::ANY);
        assert_eq!(d.class, class::OTHER);
        assert_eq!(d.affected, filter::OPPONENT_NONTOKEN_CREATURE);
        assert_eq!(d.routine, routine::code(routine::EXILE_RIDER, i as u16));
    }
    let names: Vec<_> = row.tokens.repl.iter().map(|f| f.name.clone()).collect();
    assert_eq!(names, ["Zombie Token", "Spirit Token"]);
}

#[test]
fn another_filter_refuses() {
    let err = compile(
        &card(vec![repl(objects(Relation::You), "Zombie")]),
        &Subtypes::default(),
    )
    .expect_err("refuses");
    assert!(err.contains("replacement objects"), "{err}");
}

/// A creature an opponent controls, a token too: the engine's opponent-creature code.
#[test]
fn a_filter_with_tokens_uses_the_opponent_creature_code() {
    let any = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::Opponent),
    ]);
    let row = compile(&card(vec![repl(any, "Wolf")]), &Subtypes::default()).expect("compiles");
    assert_eq!(row.repl.len(), 1);
    assert_eq!(row.repl[0].affected, filter::OPPONENT_CREATURE);
    assert_eq!(row.repl[0].routine, routine::code(routine::EXILE_RIDER, 0));
}
