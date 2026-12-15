//! A target word read as a whole (`Targets(s)` of a fixed word of five to eight
//! targets, CR 115.1, 601.2c) compiles: the routine gathers the word into one
//! set register at its top, so the eight scalar registers are not all held by
//! the targets while the body runs.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine;
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};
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

fn spec(slot: u8, n: u8) -> String {
    format!(
        r#"{{"chooser": null, "constraints": [], "count": {{"Exactly": {{"args": {n}, "kind": "Constant"}}}},
            "distribute": null, "filter": {{"args": "Artifact", "kind": "CardType"}},
            "kind": {{"Object": {{"kind": "Permanent", "zones": ["Battlefield"]}}}},
            "players": null, "slot": {slot}}}"#
    )
}

fn targets(slot: u8) -> String {
    format!(r#"{{"args": {slot}, "kind": "Targets"}}"#)
}

fn exile(objects: &str) -> String {
    format!(
        r#"{{"kind": "Effect", "args": {{"result": 4294967295, "operation": {{"kind": "Move",
            "args": {{"destination": {{"Exile": {{"arrival": {{"counters": [], "states": []}},
            "visibility": "FaceUp"}}}}, "objects": {objects}, "qualifiers": []}}}}}}}}"#
    )
}

fn destroy(objects: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Destroy","args":{{"objects":{objects},"regeneration":true}}}}}}}}"#
    )
}

fn sorcery(specs: &[String], body: &[String]) -> String {
    format!(
        r#"{{"characteristics": {{"card_types": ["Sorcery"], "supertypes": [], "subtypes": [],
            "mana_cost": [{{"Generic": 1}}], "power_toughness": null, "loyalty": null}},
            "abilities": [{{"kind": "Spell", "args": {{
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

/// A word of `n` targets read twice as a whole, after one more target.
#[test]
fn a_fixed_word_of_five_to_eight_read_as_a_set_compiles() {
    for n in 5..=8u8 {
        let body = [exile(&targets(0)), destroy(&targets(0))];
        let row = compile(&sorcery(&[spec(0, n)], &body))
            .unwrap_or_else(|e| panic!("word of {n}: {e}"));
        assert_eq!(row.targets.len(), usize::from(n));
    }
}

/// The body of a spell with a word of `n` permanent targets: `effects`.
fn body(n: u8, effects: Vec<Effect>) -> Body {
    let t = Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Permanent,
        players: Players::All,
    };
    Body {
        targets: vec![t; usize::from(n)],
        effects,
        ..Body::default()
    }
}

fn word(n: u8) -> ObjSet {
    ObjSet::Union((0..n).map(|i| ObjSet::One(ObjRef::Target(i))).collect())
}

/// Every permanent: a loop that needs a register of its own.
fn tap_all() -> Effect {
    Effect::Tap(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Permanent,
    })
}

/// Whether the routine holds op `code` (`SET_OP` is 0x1E, `FOR_EACH_IN` 0x0C).
fn has(c: &routine::Compiled, code: u8) -> bool {
    c.ops.iter().any(|o| o.opcode == code)
}

/// CR 601.2c, 608.2f: a word of five to eight targets, then an instruction
/// that needs a register, compiles; the word is one set and one loop.
#[test]
fn a_word_of_up_to_eight_then_a_loop_compiles() {
    let st = Subtypes::default();
    for n in 5..=8u8 {
        let b = body(n, vec![Effect::Destroy(word(n)), tap_all()]);
        let c = routine::compile(&b, &st).unwrap_or_else(|e| panic!("word of {n}: {e}"));
        assert_eq!(c.targets, n, "the body still names {n} targets");
    }
}

/// A word that fits beside the body keeps its routine: no set, one arm each.
#[test]
fn a_word_of_four_keeps_its_arms() {
    let b = body(4, vec![Effect::Destroy(word(4)), tap_all()]);
    let c = routine::compile(&b, &Subtypes::default()).expect("four");
    assert!(!has(&c, 0x1E) && !has(&c, 0x0C));
}

/// A word read any other way keeps its refusal (here, as a count).
#[test]
fn a_word_read_another_way_still_refuses_registers() {
    let b = body(8, vec![Effect::Destroy(ObjSet::Union(vec![word(8)])), tap_all()]);
    assert!(routine::compile(&b, &Subtypes::default()).is_err());
}
