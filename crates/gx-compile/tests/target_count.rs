//! A target word whose number is not a constant (CR 115.1d, 601.2c, 107.3a):
//! "X target ...", "up to X target ...", "any number of target ..." in a spell
//! lower to the places the other targets leave of eight, and the row keeps the
//! count mask the announce step reads (`Program::target_counts`). Samples are
//! written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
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
        card: v,
    }
}

const EXACT_X: &str = r#"{"Exactly": {"kind": "AnnouncedX"}}"#;
const UP_TO_X: &str = r#"{"UpTo": {"kind": "AnnouncedX"}}"#;
const ANY: &str = r#""AnyNumber""#;

fn spec(slot: u8, count: &str) -> String {
    format!(
        r#"{{"chooser": null, "constraints": [], "count": {count},
            "distribute": null, "filter": {{"args": "Artifact", "kind": "CardType"}},
            "kind": {{"Object": {{"kind": "Permanent", "zones": ["Battlefield"]}}}},
            "players": null, "slot": {slot}}}"#
    )
}

fn destroy(slot: u8) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Destroy","args":{{"objects":{{"args":{slot},"kind":"Targets"}},"regeneration":true}}}}}}}}"#
    )
}

fn card(kind: &str, cost: &str, specs: &[String], body: &[String]) -> String {
    format!(
        r#"{{"characteristics": {{"card_types": ["Sorcery"], "supertypes": [], "subtypes": [],
            "mana_cost": [{cost}], "power_toughness": null, "loyalty": null}},
            "abilities": [{{"kind": "{kind}", "args": {{
                "announcement": {{"modes": null, "targets": [{}]}},
                "body": {{"instructions": [{}]}}}}}}]}}"#,
        specs.join(","),
        body.join(",")
    )
}

fn compile(face: &str) -> Result<layout::Row, String> {
    let card = lower::lower(&face_rec(face))?;
    layout::compile(&card, &Subtypes::default())
}

fn spell(specs: &[String], body: &[String]) -> Result<layout::Row, String> {
    compile(&card("Spell", r#""X", {"Generic": 1}"#, specs, body))
}

/// "Up to X" and "X target" spread over eight places continuing one word: each
/// capped at X, and for "X target" floored at X too. "Any number" has no mask.
#[test]
fn a_variable_word_is_eight_places_and_a_count_mask() {
    for (count, mask) in [(UP_TO_X, 0x00FF), (EXACT_X, 0xFFFF)] {
        let row = spell(&[spec(0, count)], &[destroy(0)]).expect("compiles");
        assert_eq!((row.targets.len(), row.up_to, row.counts), (8, 0xFEFF, mask));
    }
    let any = compile(&card("Spell", r#"{"Generic": 1}"#, &[spec(0, ANY)], &[destroy(0)]));
    let any = any.expect("compiles");
    assert_eq!((any.targets.len(), any.counts), (8, 0));
}

/// Two variable words, and an "X target" without `{X}` in the cost, refuse.
#[test]
fn what_is_not_lowered_keeps_its_refusal() {
    let two = spell(&[spec(0, EXACT_X), spec(1, UP_TO_X)], &[destroy(0), destroy(1)]);
    assert!(two.is_err(), "two words: {two:?}");
    let free = compile(&card("Spell", r#"{"Generic": 1}"#, &[spec(0, EXACT_X)], &[destroy(0)]));
    assert!(free.is_err(), "no {{X}}: {free:?}");
}
