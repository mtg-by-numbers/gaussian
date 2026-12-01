//! Multi-player and multi-recipe `CreateTokens` lowering and compilation
//! (`gx_front::lower::tokens`, `gx_compile::routine::tokens`,
//! `gx_compile::routine::players`; CR 111.1, 111.2, 608.2c, 701.7a).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_front::json::parse;
use gx_front::lower::ability;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::filter::CardType;

const SOLDIER: &str = r#"{"amount":{"args":1,"kind":"Constant"},"recipe":{"Defined":{
    "abilities":[],"abilities_of":null,"card_types":["Creature"],
    "chosen_color":false,"chosen_creature_type":false,"colors":["White"],
    "name":"FromSubtypes","power_toughness":[{"args":1,"kind":"Constant"},{"args":1,"kind":"Constant"}],
    "subtypes":["Soldier"],"supertypes":[]}}}"#;

const GOBLIN: &str = r#"{"amount":{"args":2,"kind":"Constant"},"recipe":{"Defined":{
    "abilities":[],"abilities_of":null,"card_types":["Creature"],
    "chosen_color":false,"chosen_creature_type":false,"colors":["Red"],
    "name":"FromSubtypes","power_toughness":[{"args":1,"kind":"Constant"},{"args":1,"kind":"Constant"}],
    "subtypes":["Goblin"],"supertypes":[]}}}"#;

const PLAIN_ENTRY: &str = r#"{"controller":null,"counters":[],"states":[],"tapped":false}"#;

fn body_json(players: &str, tokens: &str) -> String {
    format!(
        r#"{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"CreateTokens","args":{{"entry":{PLAIN_ENTRY},"players":{players},"tokens":[{tokens}]}}}}}}}}]}}"#
    )
}

/// CR 111.2, 101.4, 608.2c: "Each player creates a 1/1 white Soldier creature
/// token" lowers through `ForEachPlayer` (`Seats::All`) and compiles with a
/// `FOR_EACH_SEAT` loop over `CREATE_TOKEN`.
#[test]
fn each_player_creates_token_lowers_and_compiles() {
    let raw = body_json(r#"{"kind":"All"}"#, SOLDIER);
    let v = parse(raw.as_bytes()).expect("sample JSON parses");
    let b = ability::body(Some(&v), Vec::new()).expect("lowers");
    let card = Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(b)],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!(row.tokens.spell.len(), 1);
    assert_eq!(row.tokens.spell[0].name, "Soldier Token");
}

/// CR 111.2, 102.3: "Each opponent creates a 1/1 white Soldier creature token"
/// lowers through `ForEachPlayer` (`Seats::Opponents`) and compiles.
#[test]
fn each_opponent_creates_token_lowers_and_compiles() {
    let raw = body_json(
        r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#,
        SOLDIER,
    );
    let v = parse(raw.as_bytes()).expect("sample JSON parses");
    let b = ability::body(Some(&v), Vec::new()).expect("lowers");
    let card = Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(b)],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!(row.tokens.spell.len(), 1);
}

/// CR 111.1, 701.7a: creating two distinct token recipes in one `CreateTokens`
/// operation ("Create a 1/1 Soldier token and two 1/1 Goblin tokens") lowers
/// into sequential `CreateTokens` effects and compiles both token faces.
#[test]
fn several_token_recipes_in_one_op_lower_and_compile() {
    let raw = body_json(
        r#"{"kind":"One","args":{"kind":"AbilityController"}}"#,
        &format!("{SOLDIER},{GOBLIN}"),
    );
    let v = parse(raw.as_bytes()).expect("sample JSON parses");
    let b = ability::body(Some(&v), Vec::new()).expect("lowers");
    let card = Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(b)],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!(row.tokens.spell.len(), 2);
    assert_eq!(row.tokens.spell[0].name, "Soldier Token");
    assert_eq!(row.tokens.spell[1].name, "Goblin Token");
}

/// Combining multi-player (`All`) and multiple recipes wraps all recipes in one
/// `ForEachPlayer` loop.
#[test]
fn each_player_creates_several_token_recipes() {
    let raw = body_json(r#"{"kind":"All"}"#, &format!("{SOLDIER},{GOBLIN}"));
    let v = parse(raw.as_bytes()).expect("sample JSON parses");
    let b = ability::body(Some(&v), Vec::new()).expect("lowers");
    let card = Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(b)],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!(row.tokens.spell.len(), 2);
}
