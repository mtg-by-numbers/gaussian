//! A target word whose number is not a constant (CR 115.1d, 601.2c, 107.3a):
//! "X target ...", "up to X target ...", "any number of target ..." in a spell
//! lower to one place and a run word when the word stands alone, else to the places
//! the other targets leave of eight, and the row keeps the count mask the announce
//! step reads (`Program::target_counts`). Samples are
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
        meld: None,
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

/// "X target", "up to X target" and "any number of target" alone are one place and a
/// run word (CR 601.2c, 107.3a, 115.1d): the count mask holds the place's bits (a
/// minimum and a maximum for "X", a maximum for "up to X", none for "any number") and
/// the row names where the picks start.
#[test]
fn a_variable_word_alone_is_one_place_and_a_run_word() {
    let row = spell(&[spec(0, UP_TO_X)], &[destroy(0)]).expect("compiles");
    assert_eq!((row.targets.len(), row.up_to, row.counts), (1, 0x0001, 0x0001));
    assert_eq!(row.run_word, 2);
    let row = spell(&[spec(0, EXACT_X)], &[destroy(0)]).expect("compiles");
    assert_eq!((row.targets.len(), row.up_to, row.counts), (1, 0x0001, 0x0101));
    assert_eq!(row.run_word, 2);
    let any = compile(&card("Spell", r#"{"Generic": 1}"#, &[spec(0, ANY)], &[destroy(0)]));
    let any = any.expect("compiles");
    assert_eq!((any.targets.len(), any.up_to, any.counts), (1, 0x0001, 0));
    assert_eq!(any.run_word, 2);
}

/// Two variable words, and an "X target" without `{X}` in the cost, refuse.
#[test]
fn what_is_not_lowered_keeps_its_refusal() {
    let two = spell(&[spec(0, EXACT_X), spec(1, UP_TO_X)], &[destroy(0), destroy(1)]);
    assert!(two.is_err(), "two words: {two:?}");
    let free = compile(&card("Spell", r#"{"Generic": 1}"#, &[spec(0, EXACT_X)], &[destroy(0)]));
    assert!(free.is_err(), "no {{X}}: {free:?}");
}

/// A modal spell's "X target" word (CR 700.2c, 601.2c, 107.3a): the word's
/// one place sits among the modes' targets, the row's count mask marks only it
/// (the player mode's target is not bounded by X), and the routine has a run
/// word, so X is not held to the places (#6639).
#[test]
fn a_mode_word_is_marked_among_the_modes_targets() {
    let player = r#"{"chooser": null, "constraints": [], "count": {"Exactly": {"args": 1, "kind": "Constant"}},
        "distribute": null, "filter": {"kind": "Any"}, "kind": "Player", "players": null, "slot": 0}"#;
    let gain = r#"{"kind":"Effect","args":{"result":4294967294,"operation":{"kind":"GainLife","args":{
        "amount":{"args":2,"kind":"Constant"},"players":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"}}}}}"#;
    let mode = |spec: &str, body: &str| {
        format!(
            r#"{{"announcement": {{"modes": null, "targets": [{spec}]}},
            "body": {{"instructions": [{body}]}}, "requires": null, "weight": 1}}"#
        )
    };
    let face = format!(
        r#"{{"characteristics": {{"card_types": ["Instant"], "supertypes": [], "subtypes": [],
            "mana_cost": ["X", {{"Generic": 1}}], "power_toughness": null, "loyalty": null}},
            "abilities": [{{"kind": "Spell", "args": {{"announcement": {{"modes": {{"budget": null,
            "count": {{"maximum": {{"args": 1, "kind": "Constant"}}, "minimum": {{"args": 1, "kind": "Constant"}}}},
            "mechanism": {{"Announced": {{"chooser": "Controller", "method": "PlayerChoice"}}}},
            "options": [{}, {}], "rules": {{"acceptance": "Required", "availability": "Any",
            "repetition": "OnceEach", "surcharge": null, "targets": "MayShare"}}}}, "targets": []}},
            "body": {{"instructions": []}}}}}}]}}"#,
        mode(&spec(0, EXACT_X), &destroy(0)),
        mode(player, gain)
    );
    let row = compile(&face).expect("compiles");
    // One place for the word, then the player mode's one target.
    assert_eq!(row.targets.len(), 2);
    assert_eq!((row.up_to, row.counts), (0x0001, 0x0101));
    // The picks follow the body's two places.
    assert_eq!(row.run_word, 3);
    modal_word_in_an_ability_refuses(&face);
}

/// The same modal body in an activated or triggered ability's row refuses by name
/// (`routine::ability_run_index`, CR 700.2c): only a spell's pick stage leaves out the word
/// of a mode that was not chosen, so an ability's run word would ask X picks for a mode its
/// controller did not choose. A modeless ability's run word is not refused by this.
fn modal_word_in_an_ability_refuses(face: &str) {
    use gx_compile::routine::{ability_run_index, run_index};
    use gx_ir::ability::{Ability, Limits};
    use gx_ir::cost::{Cost, CostPart};
    let mut card = lower::lower(&face_rec(face)).expect("lowers");
    let [Ability::Spell(body)] = card.abilities.as_slice() else {
        panic!("one spell ability: {:?}", card.abilities)
    };
    let body = body.clone();
    assert_eq!(run_index(&body), 3);
    assert_eq!(
        ability_run_index(&body),
        Err("engine:modal ability run word".to_owned())
    );
    card.types = vec![gx_ir::filter::CardType::Artifact];
    card.abilities = vec![Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Mana(card.cost.expect("a cost")), CostPart::Tap],
        },
        limits: Limits::default(),
        body,
    }];
    // The whole card refuses too. Today an earlier refusal names it first (an ability's
    // modes with an announced X); the run-word refusal stands behind it.
    let refused = layout::compile(&card, &Subtypes::default()).map(|_| ());
    assert!(refused.is_err(), "a modal ability with a run word compiled");
    let plain = card_of("Spell", &[spec(0, EXACT_X)], &[destroy(0)]);
    assert_eq!(ability_run_index(&plain), Ok(2));
}

/// The body of a one-ability card of `kind` with `{X}{1}` in its cost.
fn card_of(kind: &str, specs: &[String], body: &[String]) -> gx_ir::effect::Body {
    let c = lower::lower(&face_rec(&card(kind, r#""X", {"Generic": 1}"#, specs, body)));
    match c.expect("lowers").abilities.into_iter().next() {
        Some(gx_ir::ability::Ability::Spell(b)) => b,
        other => panic!("a spell ability: {other:?}"),
    }
}
