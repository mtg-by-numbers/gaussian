//! "Each of those tokens fights a different one of those creatures": the
//! `FightEach` operation over `Created(i)` lowers to `Effect::FightEach` when
//! the fighters are the tokens of one recipe the instruction just before it
//! created for one player (CR 701.14a, 111.1); any other fighters refuse
//! `shape:fight pairing`.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::ObjSet;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const OPPONENTS_CREATURES: &str = r#"{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}]}}}"#;

/// The create instruction: `tokens` recipes for `players`, bound to `result`.
fn create(players: &str, tokens: usize, result: u32) -> String {
    let one = format!(
        r#"{{"amount":{{"kind":"CountObjects","args":{OPPONENTS_CREATURES}}},"recipe":{{"Defined":{{"abilities":[],"abilities_of":null,"card_types":["Creature"],"chosen_color":false,"chosen_creature_type":false,"colors":["Green"],"name":"FromSubtypes","power_toughness":[{{"kind":"Constant","args":4}},{{"kind":"Constant","args":4}}],"subtypes":["Beast"],"supertypes":[]}}}},"words":"CreatingEffect"}}"#
    );
    let list = vec![one; tokens].join(",");
    format!(
        r#"{{"kind":"Effect","args":{{"operation":{{"kind":"CreateTokens","args":{{"entry":{{"controller":null,"counters":[],"states":[],"tapped":false}},"players":{players},"tokens":[{list}]}}}},"result":{result}}}}}"#
    )
}

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;

fn fight(fighters: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"operation":{{"kind":"FightEach","args":{{"fighters":{fighters},"others":{OPPONENTS_CREATURES}}}}},"result":4294967295}}}}"#
    )
}

fn card(instructions: &[String]) -> String {
    format!(
        r#"{{"characteristics":{{"card_types":["Sorcery"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic": 5}}]}},"abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{}]}}}}}}]}}"#,
        instructions.join(",")
    )
}

fn lowered(instructions: &[String]) -> Result<Vec<Effect>, String> {
    let f = FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json(&card(instructions)),
    };
    let card = lower::lower(&f)?;
    let Ability::Spell(body) = &card.abilities[0] else {
        panic!("expected a spell");
    };
    Ok(body.effects.clone())
}

#[test]
fn each_created_token_fights_the_creatures() {
    let created = r#"{"kind":"Created","args":0}"#;
    let e = lowered(&[create(YOU, 1, 0), fight(created)]).expect("the release body lowers");
    assert!(matches!(e[0], Effect::CreateTokens(_)));
    let Effect::FightEach { fighters, others } = &e[1] else {
        panic!("expected FightEach, got {:?}", e[1]);
    };
    assert_eq!(*fighters, ObjSet::Created(0));
    assert!(matches!(others, ObjSet::Zone { .. }));
    assert_eq!(e.len(), 2);
}

#[test]
fn fighters_that_are_not_one_recipe_one_player_refuse() {
    let created = r#"{"kind":"Created","args":0}"#;
    let pairing = Err("shape:fight pairing".to_owned());
    // Two recipes: the fighters are not identical tokens.
    assert_eq!(lowered(&[create(YOU, 2, 0), fight(created)]), pairing);
    // A set that names an instruction that did not create them.
    let other = r#"{"kind":"Created","args":3}"#;
    assert_eq!(lowered(&[create(YOU, 1, 0), fight(other)]), pairing);
    // Created tokens for several players.
    let all = r#"{"kind":"All"}"#;
    assert_eq!(lowered(&[create(all, 1, 0), fight(created)]), pairing);
    // No instruction before the fight.
    assert_eq!(lowered(&[fight(created)]), pairing);
}
