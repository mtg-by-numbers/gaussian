//! A `CreateTokens` followed by `FightEach { fighters: Created(0), others }`
//! compiles to a collect of the creation batch, a snapshot of `others` less
//! the tokens, and one `FIGHT_EACH` (CR 701.14a, 111.1); a `FightEach` with
//! no such creation before it refuses `shape:fight pairing`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::Value;
use gx_prog::op::{Instr, Opcode};

fn creatures() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: Some(PlayerSet::Opponents(PlayerRef::You)),
        filter: Filter::Type(CardType::Creature),
    }
}

fn tokens() -> Effect {
    Effect::CreateTokens(Box::new(CreateTokens {
        count: Value::Fixed(3),
        who: PlayerRef::You,
        face: TokenFace::default(),
    }))
}

fn fight() -> Effect {
    Effect::FightEach {
        fighters: ObjSet::Created(0),
        others: creatures(),
    }
}

fn ops(effects: Vec<Effect>) -> Result<Vec<Opcode>, String> {
    let body = Body {
        targets: vec![],
        effects,
        ..Default::default()
    };
    let c = compile(&body, &Subtypes::default())?;
    Ok(c.ops
        .iter()
        .filter_map(|o| Instr::decode(*o).ok())
        .map(|i| i.op)
        .collect())
}

#[test]
fn the_tokens_are_collected_and_fight_the_snapshot() {
    let ops = ops(vec![tokens(), fight()]).expect("the body compiles");
    let at = |op| ops.iter().position(|o| *o == op);
    let collect = at(Opcode::CollectNext).expect("COLLECT_NEXT");
    let create = at(Opcode::CreateToken).expect("CREATE_TOKEN");
    let fight = at(Opcode::FightEach).expect("FIGHT_EACH");
    assert!(collect < create && create < fight, "{ops:?}");
    assert_eq!(
        ops.iter().filter(|o| **o == Opcode::CollectNext).count(),
        1,
        "{ops:?}"
    );
    assert!(
        ops.contains(&Opcode::SetAdd),
        "the others are snapshotted: {ops:?}"
    );
}

#[test]
fn a_fight_with_no_creation_before_it_is_refused() {
    assert_eq!(ops(vec![fight()]).unwrap_err(), "shape:fight pairing");
    let other = Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(1));
    assert_eq!(
        ops(vec![other, fight()]).unwrap_err(),
        "shape:fight pairing"
    );
}
