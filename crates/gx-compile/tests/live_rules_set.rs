//! "Creatures your opponents control attack this turn if able", read live,
//! compiles to an effect part that carries its scope and an `ADD_EFFECT` with
//! no locked set (CR 611.2c, 508.1d): the layer walk tests the creatures each
//! refresh, so one that comes later is reached. Invented shape only.

gx_alloc::install!();

use gx_compile::effects::LIVE_SCOPE;
use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::rule::{CANT_ATTACK, CANT_BLOCK, LIVE_EXCLUDE, LIVE_SEAT, MUST_ATTACK};
use gx_compile::statics::{Op, Rel};
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_prog::op::disassemble;

fn face_rec(card_json: &str) -> FaceRec {
    let v = json::parse(card_json.as_bytes()).expect("valid json");
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: v,
    }
}

/// An instant whose effect affects `filter`, evaluated `evaluation`.
fn spell(evaluation: &str, filter: &str) -> FaceRec {
    face_rec(&format!(
        r#"{{
            "characteristics": {{"card_types": ["Instant"], "supertypes": [], "subtypes": [],
                "mana_cost": [{{"Color": "Red"}}]}},
            "abilities": [{{"kind": "Spell", "args": {{
                "announcement": {{"modes": null, "targets": []}},
                "body": {{"instructions": [{{"kind": "Effect", "args": {{"operation": {{
                    "kind": "CreateContinuousEffect",
                    "args": {{
                        "source": {{"kind": "Source"}},
                        "duration": "EndOfTurn",
                        "evaluation": "{evaluation}",
                        "affected": {{"Objects": {{"kind": "Zone", "args": {{
                            "scope": {{"Shared": "Battlefield"}}, "kind": "Permanent",
                            "filter": {filter}}}}}}},
                        "changes": [{{"kind": "Rule", "args": {{"RequireCombat": {{
                            "action": {{"Attack": "Any"}},
                            "amount": {{"AtLeast": {{"kind": "Constant", "args": 1}}}}}}}}}}]
                    }}}}}}}}]}}
            }}}}]
        }}"#
    ))
}

const OPPONENTS_CREATURES: &str = r#"{"kind": "AllOf", "args": [
    {"kind": "CardType", "args": "Creature"},
    {"kind": "ControlledBy", "args": {"kind": "OpponentsOf",
        "args": {"kind": "AbilityController"}}}]}"#;

#[test]
fn a_live_rules_effect_carries_its_scope_and_makes_no_locked_set() {
    let card = lower::lower(&spell("LiveObjects", OPPONENTS_CREATURES)).expect("lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("compiles");
    let parts: Vec<_> = row.effects.spell.iter().flatten().collect();
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].op, Op::Rule(MUST_ATTACK));
    let sc = parts[0].live.expect("a live part carries its scope");
    assert_eq!(sc.ctl, Rel::Opponent);
    assert_ne!(sc.types_any, 0);
    assert!(sc.prog.is_none());
    // `ADD_EFFECT` names the live scope and fills no set register.
    let mut text = String::new();
    disassemble(&row.ops, &mut text).expect("the routine disassembles");
    let want = format!("ADD_EFFECT #{LIVE_SCOPE}, ctx.self, #1");
    assert!(text.contains(&want), "{text}");
    assert!(!text.contains("SET_ADD"), "{text}");
}

/// The snapshot reading of the same text locks its set: no scope on the part.
#[test]
fn the_snapshot_reading_keeps_a_locked_set() {
    let card = lower::lower(&spell("Snapshot", OPPONENTS_CREATURES)).expect("lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("compiles");
    assert!(row.effects.spell.iter().flatten().all(|p| p.live.is_none()));
    let mut text = String::new();
    disassemble(&row.ops, &mut text).expect("the routine disassembles");
    assert!(text.contains("SET_ADD"), "{text}");
}

/// A live rules-only spell with `targets` and `instructions` JSON arrays.
fn live_spell(targets: &str, instructions: &str) -> FaceRec {
    face_rec(&format!(
        r#"{{"characteristics":{{"card_types":["Instant"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Color":"Red"}}]}},
            "abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[{targets}]}},
            "body":{{"instructions":[{instructions}]}}}}}}]}}"#
    ))
}

fn live_ce(filter: &str, rule_change: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"CreateContinuousEffect","args":{{
            "source":{{"kind":"Source"}},"duration":"EndOfTurn","evaluation":"LiveObjects",
            "affected":{{"Objects":{{"kind":"Zone","args":{{"scope":{{"Shared":"Battlefield"}},"kind":"Permanent","filter":{filter}}}}}}},
            "changes":[{{"kind":"Rule","args":{rule_change}}}]}}}}}}}}"#
    )
}

const TGT_PLAYER: &str = r#"{"slot":0,"kind":"Player","players":{"kind":"All"},"filter":{"kind":"Any"},
    "constraints":[],"count":{"Exactly":{"kind":"Constant","args":1}},"chooser":null,"distribute":null}"#;
const TGT_OPP: &str = r#"{"slot":0,"kind":"Player","players":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}},
    "filter":{"kind":"Any"},"constraints":[],"count":{"Exactly":{"kind":"Constant","args":1}},"chooser":null,"distribute":null}"#;
const TGT_CREATURE: &str = r#"{"slot":0,"kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},
    "players":null,"filter":{"kind":"CardType","args":"Creature"},"constraints":[],
    "count":{"Exactly":{"kind":"Constant","args":1}},"chooser":null,"distribute":null}"#;
const CTL_TGT0: &str =
    r#"{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"Target","args":{"slot":0,"index":0}}}}"#;

fn check_live(rec: &FaceRec, want_op: u16, want_op_text: &str) {
    let card = lower::lower(rec).expect("lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("compiles");
    let parts: Vec<_> = row.effects.spell.iter().flatten().collect();
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].op, Op::Rule(want_op));
    assert!(parts[0].live.is_some());
    let mut text = String::new();
    disassemble(&row.ops, &mut text).expect("disassembles");
    assert!(text.contains(want_op_text), "{text}");
}

/// CR 611.2c, 508.1d, 115.1: creatures controlled by a target player attack if able.
#[test]
fn live_rules_effect_for_target_player_compiles() {
    let f = format!(r#"{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Creature"}},{CTL_TGT0}]}}"#);
    let r = r#"{"RequireCombat":{"action":{"Attack":"Any"},"amount":{"AtLeast":{"kind":"Constant","args":1}}}}"#;
    check_live(&live_spell(TGT_PLAYER, &live_ce(&f, r)), MUST_ATTACK | LIVE_SEAT, &format!("ADD_EFFECT #{LIVE_SCOPE}, r0, #1"));
}

/// CR 611.2c, 508.1c, 400.7: creatures other than a targeted creature can't attack.
#[test]
fn live_rules_effect_excluding_target_creature_compiles() {
    let f = r#"{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Target","args":{"slot":0,"index":0}}}}]}"#;
    let r = r#"{"Prohibit":{"Attack":"Any"}}"#;
    check_live(&live_spell(TGT_CREATURE, &live_ce(f, r)), CANT_ATTACK | LIVE_EXCLUDE, &format!("ADD_EFFECT #{LIVE_SCOPE}, r0, #1"));
}

/// CR 611.2c, 509.1b, 608.2d: target opponent picks a creature; their other creatures can't block.
#[test]
fn live_rules_effect_for_target_player_excluding_picked_compiles() {
    let pick = format!(
        r#"{{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"ChooseObjects","args":{{
            "player":{{"kind":"Target","args":{{"slot":0,"index":0}}}},
            "count":{{"AsManyAsCan":{{"kind":"Constant","args":1}}}},"constraints":[],
            "objects":{{"kind":"Zone","args":{{"scope":{{"Shared":"Battlefield"}},"kind":"Permanent",
                "filter":{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Creature"}},{CTL_TGT0}]}}}}}}}}}}}}}}"#
    );
    let f = format!(
        r#"{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Creature"}},
            {{"kind":"Not","args":{{"kind":"SameObject","args":{{"kind":"Result","args":{{"result":0,"phase":"After","index":0}}}}}}}},{CTL_TGT0}]}}"#
    );
    let ce = live_ce(&f, r#"{"Prohibit":{"Block":{"kind":"Any"}}}"#);
    check_live(&live_spell(TGT_OPP, &format!("{pick},{ce}")), CANT_BLOCK | LIVE_SEAT | LIVE_EXCLUDE, &format!("ADD_EFFECT #{LIVE_SCOPE}, r1, #1"));
}
