//! The census's field tally (#3536 part 2, `gx-front::fields::tallied`): a face
//! the census judges is lowered under the field ledger, and a member present in
//! its card IR and never read by the lowering is named. The case is the drop
//! #4242 fixed: a battle's printed defense was never read, so a compiled battle
//! entered with no defense counters (CR 310.4b, 704.5v).

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json::{Value, parse};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_front::{fields, toggle};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// A battle face as the release writes one (a stand-in, no abilities).
fn battle() -> FaceRec {
    let card = json(
        r#"{"abilities":[],"characteristics":{"card_types":["Battle"],"color_indicator":[],
        "defense":4,"loyalty":null,"mana_cost":[{"Generic":2},{"Color":"Red"}],"power_toughness":null,
        "subtypes":["Siege"],"supertypes":[]},"name":"Standin Siege","schema_version":240}"#,
    );
    FaceRec {
        oracle_id: "test-battle".into(),
        face_index: 0,
        name: "Standin Siege".into(),
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        printed_pt: "Absent".into(),
        meld: None,
        pool: true,
        card,
    }
}

/// The unread paths the census keeps for `f`, judged with `mutant` on.
fn census_unread(f: &FaceRec, mutant: Option<&'static str>) -> Vec<String> {
    let s = json(r#"{"schema":{"types":{}}}"#);
    let schema = Schema::new(&s).expect("schema");
    let (verdict, tally) =
        fields::tallied(|| toggle::with(mutant, || lower::judge(&schema, f).map(|_| ())));
    verdict.expect("the battle lowers");
    tally[&(f.oracle_id.clone(), f.face_index)].clone()
}

/// CR 310.4b: the lowering reads a battle's printed defense, so the census
/// names no unread member of the face.
#[test]
fn every_member_of_a_battle_face_is_read() {
    assert_eq!(census_unread(&battle(), None), Vec::<String>::new());
}

/// #4242's drop, put back by the `printed-defense-dropped` wrong lowering: the
/// battle still lowers, and the census names `characteristics.defense`.
#[test]
fn a_dropped_printed_defense_is_named() {
    assert_eq!(
        census_unread(&battle(), Some("printed-defense-dropped")),
        ["characteristics.defense"]
    );
}

/// Outside a tally, judging a face arms nothing and keeps nothing.
#[test]
fn judging_outside_the_census_keeps_nothing() {
    let s = json(r#"{"schema":{"types":{}}}"#);
    let schema = Schema::new(&s).expect("schema");
    lower::judge(&schema, &battle()).expect("the battle lowers");
    assert!(!fields::is_tallying() && !fields::is_armed());
}

/// An invented artifact face with one `{1}, {Q}: gain 1 life` ability under a
/// reminder-text wrapper (CR 207.2c), its untap part written as the symbol
/// when `symbol`, else in words.
fn untapper(symbol: bool) -> FaceRec {
    let card = json(&format!(
        r#"{{"abilities":[{{"kind":"WithPresentation","args":{{"label":null,"reminder":true,"ability":
          {{"kind":"Activated","args":{{"origin":"Ordinary","announcement":{{"modes":null,"targets":[]}},
            "cost":{{"parts":[{{"Mana":[{{"Generic":1}}]}},{{"ChangeTapState":{{"selections":[{{"choose":null,
              "objects":{{"kind":"One","args":{{"kind":"Source"}}}}}}],"symbol":{symbol},"tapped":false}}}}]}},
            "limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,
              "once_each_turn":false,"sorcery":false}},
            "body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"GainLife","args":{{
              "players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},"amount":{{"kind":"Constant","args":1}}}}}},
              "result":4294967295}}}}]}}}}}}}}}}],
        "characteristics":{{"card_types":["Artifact"],"color_indicator":[],"defense":null,"loyalty":null,
        "mana_cost":[{{"Generic":2}}],"power_toughness":null,"subtypes":[],"supertypes":[]}},
        "name":"Standin Untapper","schema_version":240}}"#
    ));
    FaceRec {
        oracle_id: "test-untapper".into(),
        face_index: 0,
        name: "Standin Untapper".into(),
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        printed_pt: "Absent".into(),
        meld: None,
        pool: true,
        card,
    }
}

/// CR 107.6, 302.6 (#6229): a wrapped `{Q}` cost lowers to the untap part,
/// whose leg keeps the summoning-sickness rule the symbol brings, so the
/// census names no unread member: the `symbol` flag is read.
#[test]
fn a_wrapped_untap_symbol_cost_is_read() {
    assert_eq!(census_unread(&untapper(true), None), Vec::<String>::new());
}

/// CR 107.6, 302.6 (#6229): "untap this" in words is not held to the
/// summoning-sickness rule, which the untap part's leg applies, so the card
/// refuses by name instead of compiling with a limit it does not have.
#[test]
fn an_untap_cost_in_words_refuses() {
    let s = json(r#"{"schema":{"types":{}}}"#);
    let schema = Schema::new(&s).expect("schema");
    let err = lower::judge(&schema, &untapper(false))
        .map(|_| ())
        .expect_err("the untap in words refuses");
    assert!(err.iter().any(|r| r == "shape:untap cost"), "{err:?}");
}
