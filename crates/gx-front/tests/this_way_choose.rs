//! "Put a creature card from among the cards milled this way into your hand"
//! through the census (`lower::judge`; CR 608.2d, 608.2c, 400.7j, 701.17a).
//!
//! The release writes it as `ChooseObjects` over `Matching { filter,
//! Transition { phase: After, result: r } }`, `r` the `result` id of the
//! `Mill`, then a `Move` of the `Selected` choice to its owner's hand. It
//! lowers to `Effect::ChooseCards` over `ObjSet::MovedWhere(i, filter)`.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

/// "Mill a card."
const MILL: &str = r#"{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Mill"},"result":0},"kind":"Effect"}"#;

/// "Choose a creature card milled by effect `r`" as `player`, result 1.
fn choose(r: u32, player: &str, count: &str) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"constraints":[],"count":{count},"objects":{{"args":{{"filter":{{"args":"Creature","kind":"CardType"}},"objects":{{"args":{{"phase":"After","result":{r}}},"kind":"Transition"}}}},"kind":"Matching"}},"player":{{"kind":"{player}"}}}},"kind":"ChooseObjects"}},"result":1}},"kind":"Effect"}}"#
    )
}

/// A second mode with no read: "you gain 1 life".
const TO_HAND_NOTHING: &str = r#"{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"GainLife"},"result":4294967295},"kind":"Effect"}"#;

const ONE: &str = r#"{"AsManyAsCan":{"args":1,"kind":"Constant"}}"#;

/// "Put it into your hand."
const TO_HAND: &str = r#"{"args":{"operation":{"args":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"objects":{"args":1,"kind":"Selected"},"qualifiers":[]},"kind":"Move"},"result":4294967295},"kind":"Effect"}"#;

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
        println!("this_way_choose: SKIP: {}", ogram::ABSENT);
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

/// CR 608.2d, 701.17a: the chosen milled card goes to its owner's hand.
#[test]
fn a_milled_choice_lowers() {
    let Some(r) = judge(&[MILL, &choose(0, "AbilityController", ONE), TO_HAND]) else {
        return;
    };
    let l = r.expect("the mill and its choice lower");
    let s = shown(&l);
    assert!(
        s.contains("ChooseCards") && s.contains("MovedWhere(0,"),
        "{s}"
    );
}

/// A reference to no mill refuses, and so does another player's choice.
#[test]
fn other_shapes_refuse() {
    for (c, why) in [
        (choose(9, "AbilityController", ONE), "this way source"),
        (choose(0, "Opponent", ONE), "PlayerRef::Opponent"),
    ] {
        let Some(r) = judge(&[MILL, &c, TO_HAND]) else {
            return;
        };
        let got = r.expect_err("refuses");
        assert!(got.iter().any(|w| w.ends_with(why)), "{got:?}");
    }
}

/// CR 608.2d, 701.17a: a chosen milled card put onto the battlefield lowers.
#[test]
fn a_milled_choice_to_battlefield_lowers() {
    let to_bf = r#"{"args":{"operation":{"args":{"destination":{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":true},"controller":{"Player":{"kind":"AbilityController"}}}},"objects":{"args":1,"kind":"Selected"},"qualifiers":[]},"kind":"Move"},"result":4294967295},"kind":"Effect"}"#;
    let Some(r) = judge(&[MILL, &choose(0, "AbilityController", ONE), to_bf]) else {
        return;
    };
    let l = r.expect("milled choice to battlefield lowers");
    let s = shown(&l);
    assert!(
        s.contains("ChooseCards") && s.contains("MovedWhere(0,") && s.contains("tapped: true"),
        "{s}"
    );
}

/// CR 608.2d, 701.17a: a chosen milled card put on top of its owner's library lowers.
#[test]
fn a_milled_choice_to_library_lowers() {
    let to_lib = r#"{"args":{"operation":{"args":{"destination":{"Library":{"arrival":{"counters":[],"states":[]},"order":"DestinationDefault","owner":{"kind":"Owner"},"position":"Top"}},"objects":{"args":1,"kind":"Selected"},"qualifiers":[]},"kind":"Move"},"result":4294967295},"kind":"Effect"}"#;
    let Some(r) = judge(&[MILL, &choose(0, "AbilityController", ONE), to_lib]) else {
        return;
    };
    let l = r.expect("milled choice to library lowers");
    let s = shown(&l);
    assert!(
        s.contains("ChooseCards") && s.contains("MovedWhere(0,") && s.contains("LibraryTop"),
        "{s}"
    );
}

/// CR 608.2d, 701.17a: an unfiltered ("a card milled this way") choice to hand lowers.
#[test]
fn a_bare_milled_choice_to_hand_lowers() {
    let bare = r#"{"args":{"operation":{"args":{"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"objects":{"args":{"phase":"After","result":0},"kind":"Transition"},"player":{"kind":"AbilityController"}},"kind":"ChooseObjects"},"result":1},"kind":"Effect"}"#;
    let Some(r) = judge(&[MILL, bare, TO_HAND]) else {
        return;
    };
    let l = r.expect("bare milled choice lowers");
    let s = shown(&l);
    assert!(s.contains("ChooseCards") && s.contains("Moved(0)"), "{s}");
}

/// A spree spell whose modes are `bodies` (one instruction list each, mode `i`
/// costing `{i+1}`).
fn spree(bodies: &[&[&str]]) -> String {
    let modes: Vec<String> = bodies
        .iter()
        .enumerate()
        .map(|(i, b)| {
            format!(
                r#"{{"ability":{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{}]}}}},"kind":"Spell"}},"cost":{{"parts":[{{"Mana":[{{"Generic":{}}}]}}]}}}}"#,
                b.join(","),
                i + 1
            )
        })
        .collect();
    format!(
        r#"{{"abilities":[{{"args":{{"ability":{{"args":{{"modes":[{}]}},"kind":"Spree"}},"label":null,"reminder":true}},"kind":"WithPresentation"}}],
"characteristics":{{"card_types":["Instant"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":null,"power_toughness":null,"subtypes":[],"supertypes":[]}}}}"#,
        modes.join(",")
    )
}

/// The census verdict of a spree spell with `bodies` as modes.
fn judge_spree(bodies: &[&[&str]]) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("this_way_choose: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let rec = FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub Spree".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(spree(bodies).as_bytes()).expect("sample JSON parses"),
    };
    Some(lower::judge(&schema, &rec))
}

/// CR 702.172a, 608.2c, 701.17a: a spree mode that mills, then chooses from
/// the milled cards, reads its own mill (the mode's effects count from 0).
#[test]
fn a_spree_mode_reads_its_own_mill() {
    let up_to_two = r#"{"UpTo":{"args":2,"kind":"Constant"}}"#;
    let mode: &[&str] = &[MILL, &choose(0, "AbilityController", up_to_two), TO_HAND];
    let other: &[&str] = &[TO_HAND_NOTHING];
    let Some(r) = judge_spree(&[mode, other]) else {
        return;
    };
    let l = r.expect("the mode's mill and its choice lower");
    let s = shown(&l);
    assert!(
        s.contains("ChooseCards") && s.contains("MovedWhere(0,"),
        "{s}"
    );
}
