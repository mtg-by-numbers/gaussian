//! A target word whose number is not a constant on an activated or a
//! triggered ability (CR 115.1d, 601.2c, 602.2b, 603.3d, 107.3a): "X target",
//! "up to X target" and "any number of target" spread over eight places ("X target"
//! alone is one place and a run word); an activated ability keeps the count mask the announce step reads
//! (`Program::target_counts`); a trigger's X is not announced, so it refuses
//! by name. Samples are written by hand in the parser's shape: no card text.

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
        meld: None,
        card: v,
    }
}

const EXACT_X: &str = r#"{"Exactly": {"kind": "AnnouncedX"}}"#;
const UP_TO_X: &str = r#"{"UpTo": {"kind": "AnnouncedX"}}"#;
const ANY: &str = r#""AnyNumber""#;

fn spec(count: &str) -> String {
    format!(
        r#"{{"chooser": null, "constraints": [], "count": {count},
            "distribute": null, "filter": {{"args": "Artifact", "kind": "CardType"}},
            "kind": {{"Object": {{"kind": "Permanent", "zones": ["Battlefield"]}}}},
            "players": null, "slot": 0}}"#
    )
}

const DESTROY: &str = r#"{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"Destroy","args":{"objects":{"args":0,"kind":"Targets"},"regeneration":true}}}}"#;

fn creature(ability: &str) -> String {
    format!(
        r#"{{"characteristics": {{"card_types": ["Artifact", "Creature"], "supertypes": [],
            "subtypes": [], "mana_cost": [{{"Generic": 3}}], "power_toughness": [2, 2],
            "loyalty": null}}, "abilities": [{ability}]}}"#
    )
}

/// An activated ability paying `cost` mana parts.
fn activated(cost: &str, count: &str) -> String {
    creature(&format!(
        r#"{{"kind":"Activated","args":{{"announcement":{{"modes":null,"targets":[{}]}},
        "cost":{{"parts":[{{"Mana":[{cost}]}}]}},
        "limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":[],
            "once":false,"once_each_turn":false,"sorcery":false}},"origin":"Ordinary",
        "body":{{"instructions":[{DESTROY}]}}}}}}"#,
        spec(count)
    ))
}

/// An enters trigger.
fn trigger(count: &str) -> String {
    creature(&format!(
        r#"{{"kind": "Triggered", "args": {{
            "announcement": {{"modes": null, "targets": [{}]}},
            "body": {{"instructions": [{DESTROY}]}},
            "event": {{"ZoneChange": {{"from": null, "objects": {{"args": {{"kind": "Source"}},
                "kind": "SameObject"}}, "to": "Battlefield"}}}},
            "intervening_if": null, "limits": {{"per_turn": null, "total": null}}}}}}"#,
        spec(count)
    ))
}

fn compile(face: &str) -> Result<layout::Row, String> {
    let card = lower::lower(&face_rec(face))?;
    layout::compile(&card, &Subtypes::default())
}

/// "Up to X" of an activated ability is eight optional places continuing one word,
/// capped at X; "X target" alone is one place and a run word whose picks start at
/// entry 1 (CR 601.2c, 602.2b, 107.3a).
#[test]
fn an_activated_word_is_eight_places_and_a_count_mask() {
    let row = compile(&activated(r#""X", {"Generic": 1}"#, UP_TO_X)).expect("compiles");
    let a = &row.abilities[0];
    assert_eq!((a.targets.len(), a.up_to, a.counts), (8, 0xFEFF, 0x00FF));
    let row = compile(&activated(r#""X", {"Generic": 1}"#, EXACT_X)).expect("compiles");
    let a = &row.abilities[0];
    let shape = (a.targets.len(), a.up_to, a.counts, a.run_word);
    assert_eq!(shape, (1, 0x0001, 0x0101, 2));
}

/// "Any number of" needs no X: eight optional places, no mask, on an activated
/// and on a triggered ability.
#[test]
fn any_number_has_no_mask_on_an_activated_or_a_triggered_ability() {
    let row = compile(&activated(r#"{"Generic": 1}"#, ANY)).expect("activated compiles");
    assert_eq!((row.abilities[0].targets.len(), row.abilities[0].counts), (8, 0));
    let row = compile(&trigger(ANY)).expect("trigger compiles");
    assert_eq!((row.triggers[0].targets.len(), row.triggers[0].up_to), (8, 0xFEFF));
}

/// An "X target" on an ability whose cost has no `{X}` refuses; so does a
/// trigger's "X target" and "up to X target", whose X is not announced.
#[test]
fn what_is_not_proven_keeps_its_refusal() {
    let free = compile(&activated(r#"{"Generic": 1}"#, EXACT_X));
    assert!(free.is_err(), "no {{X}} in the cost: {free:?}");
    for count in [EXACT_X, UP_TO_X] {
        let t = compile(&trigger(count));
        assert!(t.is_err(), "a trigger's X: {t:?}");
    }
}
