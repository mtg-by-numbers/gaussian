//! The real-card program's link step for emblems (CR 114.1, 114.3): a hand-built
//! card whose spell creates a token and then an emblem gets a card id past the
//! cards for each, written over `CREATE_TOKEN`'s argument 1 and
//! `CREATE_EMBLEM`'s argument 0; an emblem and a token never share a row, even
//! when their abilities are the same; the emblem's name id is 0; two cards that
//! create the same emblem share one row. Needs no card data.

gx_alloc::install!();

use gx_bench::real::tokens::link;
use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_front::ir::ability::Ability;
use gx_front::ir::card::Card;
use gx_front::ir::change::{Amount, Change};
use gx_front::ir::effect::{Body, Effect};
use gx_front::ir::filter::{CardType, PlayerRef};
use gx_front::ir::statics::{Scope, StaticAbility};
use gx_front::ir::tokens::{CreateTokens, TokenFace};
use gx_front::ir::value::Value;
use gx_prog::op::{Arg, Instr, Opcode};

fn pump() -> Ability {
    Ability::Static(StaticAbility {
        scope: Scope::This,
        changes: vec![Change::Pump {
            power: Amount::Fixed(1),
            toughness: Amount::Fixed(1),
        }],
        cond: None,
    })
}

fn token_with(abilities: Vec<Ability>) -> Effect {
    Effect::CreateTokens(Box::new(CreateTokens {
        count: Value::Fixed(1),
        who: PlayerRef::You,
        face: TokenFace {
            types: vec![CardType::Artifact],
            subtypes: vec!["Husk".into()],
            abilities,
            ..TokenFace::default()
        },
    }))
}

fn card(effects: Vec<Effect>) -> Row {
    let c = Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(Body {
            effects,
            ..Default::default()
        })],
        ..Card::default()
    };
    layout::compile(&c, &Subtypes::default()).expect("compiles")
}

/// The immediate at `arg` of every `op` in `row`'s spell routine.
fn imms(row: &Row, op: Opcode, arg: usize) -> Vec<u16> {
    row.ops
        .iter()
        .filter_map(|o| Instr::decode(*o).ok())
        .filter(|i| i.op == op)
        .map(|i| match i.args[arg] {
            Arg::Imm(n) => n,
            a => panic!("not an immediate: {a:?}"),
        })
        .collect()
}

/// CR 114.1: a token and an emblem of the same ability are two rows; the ids
/// follow the cards, each in its own argument; the emblem is nameless.
#[test]
fn an_emblem_and_a_token_never_share_a_row() {
    let mut rows = vec![card(vec![
        token_with(vec![pump()]),
        Effect::CreateEmblem(Box::new(pump())),
    ])];
    let mut backs = Vec::new();
    let linked = link(&mut rows, &mut backs).expect("links");
    assert_eq!(rows.len(), 3, "one card, one token, one emblem");
    assert_eq!(imms(&rows[0], Opcode::CreateToken, 1), vec![2]);
    assert_eq!(imms(&rows[0], Opcode::CreateEmblem, 0), vec![3]);
    assert_ne!(linked.names[0], 0);
    assert_eq!(linked.names[1], 0, "an emblem has no name (CR 114.3)");
}

/// Two cards that make the same emblem link one row.
#[test]
fn the_same_emblem_is_one_row() {
    let e = || card(vec![Effect::CreateEmblem(Box::new(pump()))]);
    let mut rows = vec![e(), e()];
    let mut backs = Vec::new();
    link(&mut rows, &mut backs).expect("links");
    assert_eq!(rows.len(), 3);
    assert_eq!(imms(&rows[0], Opcode::CreateEmblem, 0), vec![3]);
    assert_eq!(imms(&rows[1], Opcode::CreateEmblem, 0), vec![3]);
}
