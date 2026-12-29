//! `CreateTokens` whose `entry.states` is one `AttachedTo` lowers to
//! `EnterState::AttachedTo` (CR 303.4f, 303.7, 701.7a); any other state,
//! two states, counters beside it, or several players keep the refusal
//! `engine:token entry` or `engine:token controller`. The samples are written
//! by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{ObjRef, PlayerRef};
use gx_front::ir::tokens::EnterState;
use gx_front::json::{Value, parse};
use gx_front::lower::ability::effects_of;

const ROLE: &str = r#"{"amount":{"args":1,"kind":"Constant"},"recipe":{"Defined":{
    "abilities":[],"abilities_of":null,"card_types":["Enchantment"],"chosen_color":false,
    "chosen_creature_type":false,"colors":["Blue"],"name":{"Explicit":"Sample Role"},
    "power_toughness":null,"subtypes":["Aura","Role"],"supertypes":[]}},
    "words":"CreatingEffect"}"#;

const ONE: &str = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;

fn op(states: &str, counters: &str, tapped: bool, players: &str) -> Value {
    let s = format!(
        r#"{{"kind":"CreateTokens","args":{{"entry":{{"controller":null,"counters":{counters},
        "states":{states},"tapped":{tapped}}},"players":{players},"tokens":[{ROLE}]}}}}"#
    );
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn attached(host: &str) -> String {
    format!(r#"[{{"AttachedTo":{host}}}]"#)
}

const TARGET0: &str = r#"{"args":{"index":0,"slot":0},"kind":"Target"}"#;
const TARGET1: &str = r#"{"args":{"index":0,"slot":1},"kind":"Target"}"#;
const SOURCE: &str = r#"{"kind":"Source"}"#;

fn host_of(v: &Value) -> Result<(ObjRef, bool), String> {
    match effects_of(v)?.as_slice() {
        [Effect::TokensEnter(x)] => match x.state {
            EnterState::AttachedTo(h) => Ok((
                h,
                matches!(&x.make, Effect::CreateTokens(k) if k.face.tapped),
            )),
            s => Err(format!("{s:?}")),
        },
        x => Err(format!("{x:?}")),
    }
}

/// Red on origin/main: `entry` refused every state.
#[test]
fn a_token_entering_attached_to_a_target_lowers() {
    let v = op(&attached(TARGET0), "[]", false, ONE);
    assert_eq!(host_of(&v), Ok((ObjRef::Target(0), false)));
    let v = op(&attached(TARGET1), "[]", false, ONE);
    assert_eq!(host_of(&v), Ok((ObjRef::Target(1), false)));
}

#[test]
fn a_token_entering_attached_to_the_source_lowers() {
    let v = op(&attached(SOURCE), "[]", false, ONE);
    assert_eq!(host_of(&v), Ok((ObjRef::Source, false)));
}

#[test]
fn the_tapped_bit_rides_with_the_host() {
    let v = op(&attached(TARGET0), "[]", true, ONE);
    assert_eq!(host_of(&v), Ok((ObjRef::Target(0), true)));
}

#[test]
fn a_second_state_still_refuses_the_entry() {
    let two = format!(r#"[{{"AttachedTo":{TARGET0}}},{{"AttachedTo":{SOURCE}}}]"#);
    assert_eq!(
        effects_of(&op(&two, "[]", false, ONE)),
        Err("engine:token entry".to_owned())
    );
    assert_eq!(
        effects_of(&op(r#"[{"Attacking":null}]"#, "[]", false, ONE)),
        Err("engine:token entry".to_owned())
    );
}

#[test]
fn a_counter_beside_the_host_still_refuses_the_entry() {
    let counters = r#"[{"amount":{"args":1,"kind":"Constant"},"kind":{"PowerToughness":[1,1]}}]"#;
    assert_eq!(
        effects_of(&op(&attached(TARGET0), counters, false, ONE)),
        Err("engine:token entry".to_owned())
    );
}

/// CR 702.5d: the host of a Curse is a player; only one the effect targets is read.
#[test]
fn a_token_entering_attached_to_a_target_player_lowers() {
    let on = |p: &str| {
        let states = format!(r#"[{{"AttachedToPlayer":{p}}}]"#);
        effects_of(&op(&states, "[]", false, ONE))
    };
    let made = on(TARGET0).expect("a target player");
    let [Effect::TokensEnter(x)] = made.as_slice() else {
        panic!("{made:?}")
    };
    assert_eq!(x.state, EnterState::AttachedToPlayer(PlayerRef::Target(0)));
    assert_eq!(
        on(r#"{"kind":"AbilityController"}"#),
        Err("engine:token entry".to_owned())
    );
}

#[test]
fn several_players_with_one_host_refuse() {
    let all = r#"{"kind":"All"}"#;
    assert_eq!(
        effects_of(&op(&attached(TARGET0), "[]", false, all)),
        Err("engine:token controller".to_owned())
    );
}
