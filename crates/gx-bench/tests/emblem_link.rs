// card-data: none (hand-built cards)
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

/// The `DESIGNATE seat, RING_TEMPT_STEP, #emblem` of `row`: its third operand.
fn ring_emblems(row: &Row) -> Vec<u16> {
    let step = gx_compile::routine::keyword_act::RING_TEMPT_STEP;
    row.ops
        .iter()
        .filter_map(|o| Instr::decode(*o).ok())
        .filter(|i| i.op == Opcode::Designate && i.args[1] == Arg::Imm(u16::from(step)))
        .map(|i| match i.args[2] {
            Arg::Imm(n) => n,
            a => panic!("not an immediate: {a:?}"),
        })
        .collect()
}

fn tempt() -> Effect {
    use gx_front::ir::effect::KeywordAct;
    Effect::KeywordAct(Box::new(KeywordAct::RingTempts(PlayerRef::You)))
}

/// CR 701.54c, 114.1: a card that tempts links the Ring's emblem face past the
/// cards, into operand 2 of the one `DESIGNATE` with `RING_TEMPT_STEP` and no
/// other op; the face has no ability (an emblem linked as any card would have
/// that card's abilities), no name, and one row serves every tempt.
#[test]
fn the_rings_emblem_is_its_own_row_with_no_abilities() {
    let mut rows = vec![card(vec![tempt(), tempt()]), card(vec![tempt()])];
    let mut backs = Vec::new();
    let linked = link(&mut rows, &mut backs).expect("links");
    assert_eq!(rows.len(), 3, "two cards and one emblem row");
    assert_eq!(ring_emblems(&rows[0]), vec![3, 3]);
    assert_eq!(ring_emblems(&rows[1]), vec![3]);
    let emblem = &rows[2];
    assert!(emblem.abilities.is_empty() && emblem.triggers.is_empty() && emblem.statics.is_empty());
    assert_eq!(linked.names[0], 0, "an emblem has no name (CR 114.3)");
}

/// CR 111.3, 114.4: what a token's or an emblem's own ability makes is a row too, numbered after
/// the faces the cards make, once for the same recipe wherever it is made.
#[test]
fn a_face_made_by_a_made_face_is_linked() {
    let upkeep = |e: Effect| Ability::Triggered {
        event: gx_front::ir::ability::TriggerEvent::Attacks(gx_front::ir::filter::Filter::Any),
        body: Body {
            effects: vec![e],
            ..Default::default()
        },
    };
    let inner = || token_with(vec![pump()]);
    let mut rows = vec![card(vec![
        token_with(vec![upkeep(inner())]),
        Effect::CreateEmblem(Box::new(upkeep(inner()))),
    ])];
    let linked = link(&mut rows, &mut Vec::new()).expect("links");
    assert_eq!((rows.len(), linked.names.len()), (4, 3));
    let made = |r: &Row| {
        let ops = r.triggers.iter().flat_map(|t| &t.ops);
        ops.filter_map(|o| Instr::decode(*o).ok())
            .find(|i| i.op == Opcode::CreateToken)
            .map(|i| i.args[1])
    };
    assert_eq!(made(&rows[1]), Some(Arg::Imm(4)), "the token's token");
    assert_eq!(made(&rows[2]), Some(Arg::Imm(4)), "the emblem's token");
    assert_eq!(
        linked.printed[1],
        Vec::<String>::new(),
        "an emblem has no name"
    );
    assert_eq!(linked.printed[2], ["Husk Token"], "CR 111.4");
}
