//! "Mill a card. You may play that card this turn" (CR 305.1, 601.3, 701.17a):
//! the permission over the card the mill just put in a graveyard lowers to
//! `Effect::MayPlayThisTurn` over `ObjSet::Moved(i)`, `i` the mill's effect
//! index. Any other shape (the mill not first, another result, a term, another
//! duration) keeps the shared refusal. Invented shapes only.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::ObjSet;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const MILL: &str = r#"{"kind": "Effect", "args": {"result": 0, "operation": {"kind": "Mill", "args": {
    "amount": {"args": 1, "kind": "Constant"},
    "players": {"args": {"kind": "AbilityController"}, "kind": "One"}}}}}"#;

/// The permission instruction: `action`, reading result `result`, for `duration`.
fn permission(action: &str, result: u32, duration: &str, terms: &str) -> String {
    format!(
        r#"{{"kind": "Effect", "args": {{"result": 4294967295, "operation": {{"kind": "CreateContinuousEffect", "args": {{
    "affected": {{"Players": {{"args": {{"kind": "AbilityController"}}, "kind": "One"}}}},
    "changes": [{{"kind": "PlayerRule", "args": {{"PlayPermission": {{
        "action": "{action}",
        "cards": {{"args": {{"args": {{"index": 0, "phase": "After", "result": {result}}}, "kind": "Result"}}, "kind": "One"}},
        "cast_effects": null, "counter_payment": null,
        "filter": {{"kind": "Any"}}, "origins": ["Exile", "Graveyard"], "terms": {terms}}}}}}}],
    "duration": "{duration}", "evaluation": "LiveObjects", "source": {{"kind": "Source"}}}}}}}}}}"#
    )
}

/// An artifact whose enters trigger runs `instructions`.
fn card(instructions: &str) -> FaceRec {
    let card = format!(
        r#"{{"characteristics": {{"card_types": ["Artifact"], "supertypes": [], "subtypes": [],
            "mana_cost": [{{"Generic": 2}}], "power_toughness": null}},
        "abilities": [{{"kind": "Triggered", "args": {{
            "announcement": {{"modes": null, "targets": []}},
            "body": {{"instructions": [{instructions}]}},
            "event": {{"ZoneChange": {{"from": null, "objects": {{"args": {{"kind": "Source"}}, "kind": "SameObject"}}, "to": "Battlefield"}}}},
            "intervening_if": null, "limits": {{"per_turn": null, "total": null}}}}}}]}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Ossuary Tablet".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Absent".into(),
        meld: None,
        card: json(&card),
    }
}

fn effects(instructions: &str) -> Result<Vec<Effect>, String> {
    let c = lower::lower(&card(instructions))?;
    let Ability::Triggered { body, .. } = &c.abilities[0] else {
        panic!("the card's one ability is triggered");
    };
    Ok(body.effects.clone())
}

/// `Either` is a play: the card may be cast or played as a land (CR 305.1).
#[test]
fn playing_the_milled_card_lowers() {
    let ins = format!("{MILL}, {}", permission("Either", 0, "EndOfTurn", "null"));
    let got = effects(&ins).expect("lowers");
    assert!(matches!(got[0], Effect::Mill(..)));
    assert_eq!(got[1], Effect::MayPlayThisTurn(ObjSet::Moved(0), false));
}

/// `CastSpell` is a cast only: a land is never offered (CR 305.1, 601.3).
#[test]
fn casting_the_milled_card_is_cast_only() {
    let ins = format!("{MILL}, {}", permission("CastSpell", 0, "EndOfTurn", "null"));
    assert_eq!(
        effects(&ins).expect("lowers")[1],
        Effect::MayPlayThisTurn(ObjSet::Moved(0), true)
    );
}

/// A permission for another instruction's result is not this mill's cards.
#[test]
fn another_result_refuses() {
    let ins = format!("{MILL}, {}", permission("Either", 7, "EndOfTurn", "null"));
    assert!(effects(&ins).is_err());
}

/// A longer window or a term keeps the refusal: never a clause dropped.
#[test]
fn another_duration_or_a_term_refuses() {
    let next = format!("{MILL}, {}", permission("Either", 0, "UntilEndOfNextTurn", "null"));
    assert!(effects(&next).is_err());
    let term = format!("{MILL}, {}", permission("Either", 0, "EndOfTurn", r#"{"cost": "Free"}"#));
    assert!(effects(&term).is_err());
}

/// "Exile target card from your graveyard. You may cast it until the end of your next turn" (CR 601.3,
/// 611.2a): the card the ability moved, for that window. From the top of a library the same words are
/// read by the reader of exiled top cards.
#[test]
fn a_card_moved_from_elsewhere_than_a_library_is_castable_until_the_end_of_the_next_turn() {
    let exiled = |result: u32| {
        format!(
            r#"{{"kind": "Effect", "args": {{"result": {result}, "operation": {{"kind": "Move", "args": {{
    "destination": {{"Exile": {{"arrival": {{"counters": [], "states": []}}, "visibility": "FaceUp"}}}},
    "objects": {{"kind": "One", "args": {{"kind": "Source"}}}}, "qualifiers": []}}}}}}}}"#
        )
    };
    let may_cast = permission("CastSpell", 0, "EndOfTurn", "null")
        .replace(r#"["Exile", "Graveyard"]"#, r#"["Exile"]"#)
        .replace(
            r#""EndOfTurn""#,
            r#"{"UntilEndOfNextTurn": {"kind": "AbilityController"}}"#,
        );
    let got = effects(&format!("{}, {may_cast}", exiled(0))).expect("lowers");
    let made = format!("{:?}", got[1]);
    assert!(made.contains("EndOfNextTurn") && made.contains("MovedWhere(0"), "{made}");
    // The permission is over the cards of another instruction.
    assert!(effects(&format!("{}, {may_cast}", exiled(3))).is_err());
}
