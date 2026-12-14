//! "Discard two cards, then ... for each card discarded this way" through the
//! census (`lower::judge`; CR 608.2c, 400.7j, 701.9a).
//!
//! The release writes the read as `CountObjects` over `Transition { phase, result: r }`
//! (before or after), optionally inside a `Matching { filter, .. }`, `r` the
//! `result` id of the `Discard`. It lowers to `ObjSet::Moved(i)` or
//! `ObjSet::MovedWhere(i, filter)`, `i` the discard's effect index; a reference
//! to no discard refuses by name.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

/// "Discard two cards."
const DISCARD: &str = r#"{"args":{"operation":{"args":{"amount":{"args":2,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"},"random":false},"kind":"Discard"},"result":0},"kind":"Effect"}"#;

/// "You gain 1 life."
const GAIN: &str = r#"{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"GainLife"},"result":7},"kind":"Effect"}"#;

/// "Draw that many cards": a draw of `count`.
fn draw(count: &str) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"amount":{count},"players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}}}},"kind":"Draw"}},"result":4294967295}},"kind":"Effect"}}"#
    )
}

/// `CountObjects` of `Transition { phase, result }`.
fn moved(phase: &str, result: u32) -> String {
    format!(
        r#"{{"args":{{"args":{{"phase":"{phase}","result":{result}}},"kind":"Transition"}},"kind":"CountObjects"}}"#
    )
}

/// `CountObjects` of the land cards `Transition { phase, result }` names.
fn lands(phase: &str, result: u32) -> String {
    format!(
        r#"{{"args":{{"args":{{"filter":{{"args":"Land","kind":"CardType"}},"objects":{{"args":{{"phase":"{phase}","result":{result}}},"kind":"Transition"}}}},"kind":"Matching"}},"kind":"CountObjects"}}"#
    )
}

fn sorcery(instructions: &[&str]) -> String {
    format!(
        r#"{{"abilities":[{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{}]}}}},"kind":"Spell"}}],
"characteristics":{{"card_types":["Sorcery"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":null,"power_toughness":null,"subtypes":[],"supertypes":[]}}}}"#,
        instructions.join(",")
    )
}

/// The census verdict of `instructions` as a sorcery, `None` with no release.
fn judge(instructions: &[&str]) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("this_way_discard: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let rec = FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub Sorcery".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(sorcery(instructions).as_bytes()).expect("sample JSON parses"),
    };
    Some(lower::judge(&schema, &rec))
}

fn shown(l: &lower::Lowered) -> String {
    format!("{:?}", l.card.abilities[0])
}

/// CR 608.2c, 400.7j: "draw as many cards as you discarded this way".
#[test]
fn a_discard_count_before_lowers_to_moved() {
    let Some(r) = judge(&[DISCARD, &draw(&moved("Before", 0))]) else {
        return;
    };
    let l = r.expect("the discard and its count lower");
    assert!(shown(&l).contains("Moved(0)"), "{}", shown(&l));
}

/// CR 608.2c, 400.7j: "for each land card discarded this way" keeps its filter,
/// in either phase the release writes.
#[test]
fn a_filtered_discard_count_keeps_its_filter() {
    for phase in ["After", "Before"] {
        let Some(r) = judge(&[GAIN, DISCARD, &draw(&lands(phase, 0))]) else {
            return;
        };
        let l = r.expect("the discard and its filtered count lower");
        assert!(
            shown(&l).contains("MovedWhere(1,"),
            "{phase}: {}",
            shown(&l)
        );
    }
}

/// A reference to no discard, or to a mover that is not one, refuses.
#[test]
fn a_reference_to_no_discard_refuses() {
    for (first, result) in [(DISCARD, 9), (GAIN, 7)] {
        let Some(r) = judge(&[first, &draw(&moved("Before", result))]) else {
            return;
        };
        let why = r.expect_err("no discard to read");
        assert!(why.iter().any(|w| w == "shape:this way source"), "{why:?}");
    }
}
