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
