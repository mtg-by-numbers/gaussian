//! "Tap all untapped Islands, then ... the number of Islands tapped this way"
//! through the census (`lower::judge`; CR 608.2c, 701.26a).
//!
//! The release writes the read as `CountObjects` over `Transition { phase: Before,
//! result: r }`, `r` the `result` id of a `SetTapped`. Over a set of untapped
//! permanents it lowers to `ObjSet::Moved(i)`, `i` the tap's effect index: only
//! a permanent that was untapped is tapped by the effect. A set that may hold a
//! tapped permanent refuses by name.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

/// "Tap all [untapped] Islands": `SetTapped` of a zone set.
fn tap(untapped: bool) -> String {
    let not_tapped = r#",{"args":{"kind":"Tapped"},"kind":"Not"}"#;
    format!(
        r#"{{"args":{{"operation":{{"args":{{"objects":{{"args":{{"filter":{{"args":[{{"args":"Island","kind":"Subtype"}}{}],"kind":"AllOf"}},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}},"kind":"Zone"}},"tapped":true}},"kind":"SetTapped"}},"result":0}},"kind":"Effect"}}"#,
        if untapped { not_tapped } else { "" }
    )
}

/// "You gain life equal to the number of them tapped this way."
const GAIN: &str = r#"{"args":{"operation":{"args":{"amount":{"args":{"args":{"phase":"Before","result":0},"kind":"Transition"},"kind":"CountObjects"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"GainLife"},"result":4294967295},"kind":"Effect"}"#;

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
        println!("this_way_tapped: SKIP: {}", ogram::ABSENT);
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

/// CR 608.2c, 701.26a: the untapped Islands a tap took are counted.
#[test]
fn a_count_of_untapped_permanents_tapped_lowers_to_moved() {
    let Some(r) = judge(&[&tap(true), GAIN]) else {
        return;
    };
    let l = r.expect("the tap and its count lower");
    let shown = format!("{:?}", l.card.abilities[0]);
    assert!(shown.contains("Moved(0)"), "{shown}");
}

/// CR 701.26a: a tapped Island is not tapped by the effect, so a count over a
/// set that may hold one names no card.
#[test]
fn a_count_over_a_set_that_may_hold_a_tapped_permanent_refuses() {
    let Some(r) = judge(&[&tap(false), GAIN]) else {
        return;
    };
    let why = r.expect_err("tapped Islands are not counted");
    assert!(why.iter().any(|w| w == "shape:this way source"), "{why:?}");
}
