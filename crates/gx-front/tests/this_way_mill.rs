//! "If a land card was milled this way" through the census (`lower::judge`;
//! CR 608.2c, 400.7j, 701.17a).
//!
//! The release writes the test as `CountObjects` over `Matching { filter,
//! Transition { phase: After, result: r } }`, `r` the `result` id of the
//! `Mill`. It lowers to `ObjSet::MovedWhere(i, filter)`, `i` the mill's effect
//! index; a reference to no mill refuses by name.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

/// "Mill a card."
const MILL: &str = r#"{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Mill"},"result":0},"kind":"Effect"}"#;

/// "You gain 1 life."
const GAIN: &str = r#"{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"GainLife"},"result":7},"kind":"Effect"}"#;

/// `CountObjects` of the land cards milled by the effect with `result`.
fn lands(result: u32) -> String {
    format!(
        r#"{{"args":{{"args":{{"filter":{{"args":"Land","kind":"CardType"}},"objects":{{"args":{{"phase":"After","result":{result}}},"kind":"Transition"}}}},"kind":"Matching"}},"kind":"CountObjects"}}"#
    )
}

/// "Gain life for each" `count`.
fn gain_for(count: &str) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"amount":{count},"players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}}}},"kind":"GainLife"}},"result":4294967295}},"kind":"Effect"}}"#
    )
}

/// "If a land card was milled this way, you gain 1 life."
fn if_land(result: u32) -> String {
    format!(
        r#"{{"args":{{"condition":{{"args":{{"left":{},"test":{{"args":{{"comparison":"Greater","value":{{"args":0,"kind":"Constant"}}}},"kind":"Compare"}}}},"kind":"Compare"}},"otherwise":{{"instructions":[]}},"then":{{"instructions":[{GAIN}]}}}},"kind":"If"}}"#,
        lands(result)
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
        println!("this_way_mill: SKIP: {}", ogram::ABSENT);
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

/// CR 608.2c, 400.7j: a life gain for each land card milled this way.
#[test]
fn a_milled_count_keeps_its_filter() {
    let Some(r) = judge(&[MILL, &gain_for(&lands(0))]) else {
        return;
    };
    let l = r.expect("the mill and its filtered count lower");
    assert!(shown(&l).contains("MovedWhere(0,"), "{}", shown(&l));
}

/// CR 608.2c: "if a land card was milled this way" is a condition over the count.
#[test]
fn a_milled_condition_lowers() {
    let Some(r) = judge(&[MILL, &if_land(0)]) else {
        return;
    };
    let l = r.expect("the condition lowers");
    assert!(shown(&l).contains("MovedWhere(0,"), "{}", shown(&l));
}

/// The index is the mill's effect index, not its result id.
#[test]
fn the_index_is_the_effect_index() {
    let mill = MILL.replace(r#""result":0"#, r#""result":3"#);
    let Some(r) = judge(&[GAIN, &mill, &gain_for(&lands(3))]) else {
        return;
    };
    let l = r.expect("lowers");
    assert!(shown(&l).contains("MovedWhere(1,"), "{}", shown(&l));
}

/// A reference to no mill, or to a mover that is not a mill, refuses.
#[test]
fn a_reference_to_no_mill_refuses() {
    for (first, result) in [(MILL, 9), (GAIN, 7)] {
        let Some(r) = judge(&[first, &gain_for(&lands(result))]) else {
            return;
        };
        let why = r.expect_err("no mill to read");
        assert!(why.iter().any(|w| w == "shape:this way source"), "{why:?}");
    }
}

fn judge_card(card_json: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("this_way_mill: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let rec = FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub Card".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(card_json.as_bytes()).expect("sample JSON parses"),
    };
    Some(lower::judge(&schema, &rec))
}

/// CR 603.2, 608.2c: an `AnyOf` triggered ability with a milled-this-way test lowers.
#[test]
fn an_anyof_trigger_with_milled_condition_lowers() {
    let body = format!("{MILL},{}", if_land(0));
    let card = format!(
        r#"{{"abilities":[{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{body}]}},"event":{{"AnyOf":[{{"ZoneChange":{{"from":null,"objects":{{"args":{{"kind":"Source"}},"kind":"SameObject"}},"to":"Battlefield"}}}},{{"Object":{{"event":"Attacks","objects":{{"args":{{"kind":"Source"}},"kind":"SameObject"}}}}}}]}},"intervening_if":null,"limits":{{"per_turn":null,"total":null}}}},"kind":"Triggered"}}],"characteristics":{{"card_types":["Artifact"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":null,"power_toughness":null,"subtypes":[],"supertypes":[]}}}}"#
    );
    let Some(r) = judge_card(&card) else {
        return;
    };
    let l = r.expect("anyof trigger with milled condition lowers");
    assert_eq!(l.card.abilities.len(), 2);
    for ab in &l.card.abilities {
        let s = format!("{ab:?}");
        assert!(s.contains("MovedWhere(0,"), "{s}");
    }
}

/// CR 700.2, 608.2c: a modal spell whose mode reads cards milled this way lowers.
#[test]
fn a_modal_spell_with_milled_move_lowers() {
    let move_lands = r#"{"args":{"operation":{"args":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"objects":{"args":{"filter":{"args":"Land","kind":"CardType"},"objects":{"args":{"phase":"After","result":0},"kind":"Transition"}},"kind":"Matching"},"qualifiers":[]},"kind":"Move"},"result":4294967295},"kind":"Effect"}"#;
    let card = format!(
        r#"{{"abilities":[{{"args":{{"announcement":{{"modes":{{"budget":null,"count":{{"maximum":{{"args":1,"kind":"Constant"}},"minimum":{{"args":1,"kind":"Constant"}}}},"mechanism":{{"Announced":{{"chooser":"Controller","method":"PlayerChoice"}}}},"options":[{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{MILL},{move_lands}]}},"requires":null,"weight":1}},{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{GAIN}]}},"requires":null,"weight":1}}],"rules":{{"acceptance":"Required","availability":"Any","repetition":"OnceEach","surcharge":null,"targets":"MayShare"}}}},"targets":[]}},"body":{{"instructions":[]}}}},"kind":"Spell"}}],"characteristics":{{"card_types":["Sorcery"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":null,"power_toughness":null,"subtypes":[],"supertypes":[]}}}}"#
    );
    let Some(r) = judge_card(&card) else {
        return;
    };
    let l = r.expect("modal spell with milled move lowers");
    assert!(shown(&l).contains("MovedWhere(0,"), "{}", shown(&l));
}

/// CR 608.2c, 400.7j: a bare `Transition(After, r)` over a mill lowers to `Moved(i)`.
#[test]
fn a_bare_milled_transition_lowers_for_aggregate() {
    let draw_mv = r#"{"args":{"operation":{"args":{"amount":{"args":{"aggregation":"Sum","objects":{"args":{"phase":"After","result":0},"kind":"Transition"},"property":"ManaValue"},"kind":"Aggregate"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Draw"},"result":4294967295},"kind":"Effect"}"#;
    let Some(r) = judge(&[MILL, draw_mv]) else {
        return;
    };
    let l = r.expect("bare milled transition lowers");
    assert!(shown(&l).contains("Moved(0)"), "{}", shown(&l));
}
