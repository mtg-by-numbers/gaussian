//! "Creatures your opponents control attack this turn if able", read live,
//! compiles to an effect part that carries its scope and an `ADD_EFFECT` with
//! no locked set (CR 611.2c, 508.1d): the layer walk tests the creatures each
//! refresh, so one that comes later is reached. Invented shape only.

gx_alloc::install!();

use gx_compile::effects::LIVE_SCOPE;
use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::rule::MUST_ATTACK;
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
