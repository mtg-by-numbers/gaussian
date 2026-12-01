//! "Target opponent" is not "target player" (CR 102.2, 115.1c; issue 718): a target that
//! names the controller's opponents lowers to a target that carries `Players::Opponents`;
//! any other player set still refuses. Invented sources only.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::Players;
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

/// The lowered target's players.
fn lowered(a: &Value) -> Players {
    let Ok(Ability::Spell(body)) = ability::ability(a) else {
        panic!("lowers to a spell")
    };
    body.targets[0].players
}

/// "Target opponent or planeswalker" and "target opponent or creature": opponents only.
#[test]
fn opponent_forms_lower_to_opponents() {
    for filter in [PLANESWALKER, ANY] {
        let a = spell("DamageRecipient", OPPONENTS, filter);
        assert_eq!(lowered(&a), Players::Opponents, "{filter}");
    }
}

/// "Target opponent" (a player target) likewise.
#[test]
fn target_opponent_lowers_to_opponents() {
    let a = spell("Player", OPPONENTS, ANY);
    assert_eq!(lowered(&a), Players::Opponents);
}

/// Another player set (here the controller's own seat) still refuses.
#[test]
fn other_player_sets_still_refuse() {
    let you = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;
    for kind in ["Player", "DamageRecipient"] {
        let a = spell(kind, you, ANY);
        assert_eq!(
            ability::ability(&a).err().unwrap_or_default(),
            "shape:player target"
        );
    }
}

/// "Any target" and "target player or planeswalker" (every player may be named,
/// CR 115.4) still lower.
#[test]
fn every_player_still_lowers() {
    for players in ["null", r#"{"kind":"All"}"#] {
        let a = spell("DamageRecipient", players, PLANESWALKER);
        assert_eq!(lowered(&a), Players::All, "players {players}");
    }
}
