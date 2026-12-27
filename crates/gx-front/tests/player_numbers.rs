//! Numbers read from one player that count objects (`lower::players::object_count`)
//! and the active player (CR 102.1). No compiled card reads the permanents count or
//! the active player yet, so the samples are written by hand in the parser's shape.

gx_alloc::install!();

use gx_front::ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_front::ir::value::Value;
use gx_front::json::parse;
use gx_front::lower::filter::{number, player_ref};

fn read(player: &str, what: &str) -> Result<Value, String> {
    let s = format!(
        r#"{{"kind":"PlayerNumber","args":{{"number":{what},"player":{player}}}}}"#
    );
    number(&parse(s.as_bytes()).expect("sample JSON parses"))
}

const CREATURES: &str = r#"{"Permanents":{"kind":"CardType","args":"Creature"}}"#;
const TARGET: &str =
    r#"{"kind":"Target","args":{"slot":0,"index":0}}"#;

#[test]
fn permanents_are_the_ones_the_player_controls() {
    let want = Filter::AllOf(vec![
        Filter::Permanent,
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::TargetPlayer(0)),
    ]);
    assert_eq!(
        read(TARGET, CREATURES),
        Ok(Value::Count(Box::new(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: want,
        })))
    );
}

#[test]
fn a_hand_is_the_players_own() {
    let owner = r#"{"kind":"OwnerOf","args":{"kind":"Source"}}"#;
    assert_eq!(
        read(owner, r#""CardsInHand""#),
        Ok(Value::Count(Box::new(ObjSet::Zone {
            zone: Zone::Hand,
            players: Some(PlayerSet::One(PlayerRef::OwnerOf(ObjRef::Source))),
            filter: Filter::Any,
        })))
    );
}

#[test]
fn permanents_of_a_player_no_relation_names_refuse() {
    let owner = r#"{"kind":"OwnerOf","args":{"kind":"Source"}}"#;
    assert_eq!(read(owner, CREATURES).err().as_deref(), Some("shape:relation"));
}

#[test]
fn the_active_player() {
    let p = parse(br#"{"kind":"Active"}"#).expect("sample JSON parses");
    assert_eq!(player_ref(&p), Ok(PlayerRef::ActivePlayer));
}
