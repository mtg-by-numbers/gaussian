//! "Target opponent" is not "target player" (CR 102.2, 115.1c; issue 718): a target that
//! names the controller's opponents lowered to a target of every seat, the controller
//! included, because the lowering read no `players` of a damage recipient. The IR holds
//! no player restriction, so it now refuses; "any player" still lowers. Invented
//! sources only.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::ability;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// "Deal 1 damage to target X": a target of `kind` whose players read `players`
/// and whose objects must pass `filter`.
fn spell(kind: &str, players: &str, filter: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[
        {{"chooser":null,"constraints":[],"count":{{"Exactly":{{"args":1,"kind":"Constant"}}}},
        "distribute":null,"filter":{filter},"kind":"{kind}","players":{players},"slot":0}}]}},
        "body":{{"instructions":[{{"args":{{"operation":{{"args":{{
        "amount":{{"args":1,"kind":"Constant"}},"preventable":true,
        "recipients":{{"args":0,"kind":"Targets"}},"source":{{"kind":"Source"}}}},
        "kind":"DealDamage"}},"result":4294967295}},"kind":"Effect"}}]}}}}}}"#
    ))
}

const OPPONENTS: &str = r#"{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}"#;
const PLANESWALKER: &str = r#"{"args":"Planeswalker","kind":"CardType"}"#;
const ANY: &str = r#"{"kind":"Any"}"#;

/// "Target opponent or planeswalker": refused, not a target of every seat.
#[test]
fn opponent_or_planeswalker_does_not_lower_to_every_seat() {
    let a = spell("DamageRecipient", OPPONENTS, PLANESWALKER);
    assert_eq!(
        ability::ability(&a).err().unwrap_or_default(),
        "shape:player target"
    );
}

/// "Target opponent or creature" likewise, whatever the object filter.
#[test]
fn opponent_or_anything_does_not_lower_to_every_seat() {
    let a = spell("DamageRecipient", OPPONENTS, ANY);
    assert_eq!(
        ability::ability(&a).err().unwrap_or_default(),
        "shape:player target"
    );
}

/// "Target opponent" (a player target): refused as before.
#[test]
fn target_opponent_still_refuses() {
    let a = spell("Player", OPPONENTS, ANY);
    assert_eq!(
        ability::ability(&a).err().unwrap_or_default(),
        "shape:player target"
    );
}

/// "Any target" and "target player or planeswalker" (every player may be named,
/// CR 115.4) still lower.
#[test]
fn every_player_still_lowers() {
    for players in ["null", r#"{"kind":"All"}"#] {
        let a = spell("DamageRecipient", players, PLANESWALKER);
        assert!(ability::ability(&a).is_ok(), "players {players}");
    }
}
