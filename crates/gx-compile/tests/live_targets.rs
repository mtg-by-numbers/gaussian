//! "Target creature and target creature can't block this turn", read live,
//! compiles as its snapshot form does (CR 611.2c, 509.1b): the two targets
//! are fixed as the spell is cast (CR 115.1, 601.2c), so both readings name
//! the same objects and the effect table holds one rule part per target.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::rule::CANT_BLOCK;
use gx_compile::statics::Op;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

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

fn target(slot: u8) -> String {
    format!(
        r#"{{"slot": {slot}, "count": {{"Exactly": {{"kind": "Constant", "args": 1}}}},
        "kind": {{"Object": {{"kind": "Permanent", "zones": ["Battlefield"]}}}},
        "filter": {{"kind": "CardType", "args": "Creature"}},
        "chooser": null, "constraints": [], "distribute": null, "players": null}}"#
    )
}

/// An instant: "target creature and target creature can't block this turn",
/// its evaluation `evaluation`.
fn spell(evaluation: &str) -> FaceRec {
    let (t0, t1) = (target(0), target(1));
    face_rec(&format!(
        r#"{{
            "characteristics": {{"card_types": ["Instant"], "supertypes": [], "subtypes": [],
                "mana_cost": [{{"Color": "Red"}}]}},
            "abilities": [{{"kind": "Spell", "args": {{
                "announcement": {{"modes": null, "targets": [{t0}, {t1}]}},
                "body": {{"instructions": [{{"kind": "Effect", "args": {{"operation": {{
                    "kind": "CreateContinuousEffect",
                    "args": {{
                        "source": {{"kind": "Source"}},
                        "duration": "EndOfTurn",
                        "evaluation": "{evaluation}",
                        "affected": {{"Objects": {{"kind": "Union", "args": [
                            {{"kind": "One", "args": {{"kind": "Target",
                                "args": {{"slot": 0, "index": 0}}}}}},
                            {{"kind": "One", "args": {{"kind": "Target",
                                "args": {{"slot": 1, "index": 0}}}}}}]}}}},
                        "changes": [{{"kind": "Rule",
                            "args": {{"Prohibit": {{"Block": {{"kind": "Any"}}}}}}}}]
                    }}}}}}}}]}}
            }}}}]
        }}"#
    ))
}

fn ops(evaluation: &str) -> Vec<Op> {
    let card = lower::lower(&spell(evaluation)).expect("lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("compiles");
    row.effects.spell.iter().flatten().map(|p| p.op).collect()
}

#[test]
fn a_live_union_of_targets_compiles_as_the_snapshot_does() {
    let snap = ops("Snapshot");
    assert_eq!(snap, vec![Op::Rule(CANT_BLOCK), Op::Rule(CANT_BLOCK)]);
    assert_eq!(ops("LiveObjects"), snap);
}
