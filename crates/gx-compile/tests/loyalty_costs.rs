//! Loyalty abilities lower and compile (CR 606): a planeswalker face's
//! `+N`, `0` and `-N` loyalty costs become the engine's `LOYALTY_ADD` and
//! `LOYALTY_REMOVE` legs (CR 606.4, 118.3; the legs carry CR 606.3's timing
//! and CR 606.6's payability), and its printed loyalty becomes the intrinsic
//! entry with that many loyalty counters (CR 306.5b). An X loyalty cost
//! refuses by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::counter as ids;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_prog::spell::{Leg, leg};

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

/// One activated ability with loyalty cost `cost` (a cost-amount JSON) that
/// makes its controller draw a card.
fn ability(cost: &str) -> String {
    format!(
        r#"{{"kind": "Activated", "args": {{
            "announcement": {{"modes": null, "targets": []}},
            "body": {{"instructions": [{{"kind": "Effect", "args": {{"result": 4294967295,
                "operation": {{"kind": "Draw", "args": {{
                    "amount": {{"args": 1, "kind": "Constant"}},
                    "players": {{"args": {{"kind": "AbilityController"}}, "kind": "One"}}}}}}}}}}]}},
            "cost": {{"parts": [{{"Loyalty": {cost}}}]}},
            "limits": {{"activators": null, "condition": null, "keyword": null,
                "modifiers": [], "once": false, "once_each_turn": false, "sorcery": true}},
            "origin": "Ordinary"}}}}"#
    )
}

/// A planeswalker face with printed loyalty `loyalty` and these abilities.
fn walker(loyalty: &str, abilities: &[String]) -> String {
    format!(
        r#"{{"characteristics": {{"card_types": ["Planeswalker"], "supertypes": ["Legendary"],
            "subtypes": [], "mana_cost": [{{"Generic": 3}}], "power_toughness": null,
            "loyalty": {loyalty}}},
            "abilities": [{}]}}"#,
        abilities.join(",")
    )
}

fn constant(n: i64) -> String {
    format!(r#"{{"args": {n}, "kind": "Constant"}}"#)
}

fn compile(face: &str) -> Result<layout::Row, String> {
    let card = lower::lower(&face_rec(face))?;
    layout::compile(&card, &Subtypes::default())
}

/// CR 606.4, 118.3: `+1`, `0` and `-3` are one loyalty leg each, with the
/// amount in `n`; the abilities keep sorcery timing (CR 606.3).
#[test]
fn plus_zero_and_minus_costs_compile_to_loyalty_legs() {
    let face = walker(
        &constant(4),
        &[
            ability(&constant(1)),
            ability(&constant(0)),
            ability(&constant(-3)),
        ],
    );
    let row = compile(&face).expect("the walker compiles");
    let legs: Vec<&[Leg]> = row.abilities.iter().map(|a| a.legs.as_slice()).collect();
    let one = |kind, n| Leg {
        kind,
        n,
        filter: gx_prog::filter::Filter::ANY,
    };
    assert_eq!(
        legs,
        [
            &[one(leg::LOYALTY_ADD, 1)][..],
            &[one(leg::LOYALTY_ADD, 0)][..],
            &[one(leg::LOYALTY_REMOVE, 3)][..],
        ]
    );
    assert!(row.abilities.iter().all(|a| a.sorcery && !a.tap && !a.mana));
}

/// CR 306.5b: the face enters with its printed loyalty in loyalty counters.
#[test]
fn the_printed_loyalty_is_the_entry_counters() {
    let row = compile(&walker(&constant(5), &[ability(&constant(1))])).expect("compiles");
    assert_eq!(row.enter.counters[0], (ids::LOYALTY, 5, false));
    assert_eq!(row.enter.counters[1].0, 0, "one counter pair");
}

/// CR 606.4: an X loyalty cost refuses by name; an X printed loyalty refuses
/// at lowering.
#[test]
fn x_costs_and_x_loyalty_refuse_by_name() {
    let minus_x = r#"{"args": [{"args": -1, "kind": "Constant"}, {"kind": "AnnouncedX"}], "kind": "Multiply"}"#;
    let got = compile(&walker(&constant(4), &[ability(minus_x)])).err();
    assert_eq!(got.as_deref(), Some("engine:loyalty X cost"));
    let got = compile(&walker(
        r#"{"kind": "AnnouncedX"}"#,
        &[ability(&constant(1))],
    ))
    .err();
    assert_eq!(got.as_deref(), Some("shape:printed loyalty"));
}
