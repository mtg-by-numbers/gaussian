//! "You may exile the top card of your library. You may play it this turn": the
//! exile is inside an `Optional`, the permission after it. The impulse lane
//! lowers the choice around one `Library::ExilePlayable`: a declined choice
//! exiles nothing, so the permission over its result is vacuous (CR 406.1,
//! 608.2c). A later reader of the result keeps its refusal. Invented shapes only.

gx_alloc::install!();

use gx_front::json::parse;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;

const CONTROLLER: &str = r#"{"args": {"kind": "AbilityController"}, "kind": "One"}"#;

/// The exile of the top card of the controller's library, result 0.
fn exile() -> String {
    r#"{"kind": "Effect", "args": {"result": 0, "operation": {"kind": "Move", "args": {
        "destination": {"Exile": {"arrival": {"counters": [], "states": []}, "visibility": "FaceUp"}},
        "objects": {"kind": "Take", "args": {"count": {"args": 1, "kind": "Constant"}, "from": "Top",
            "objects": {"kind": "Zone", "args": {"filter": {"kind": "Any"}, "kind": "Card",
                "scope": {"Players": {"players": CONTROLLER, "zone": "Library"}}}}}},
        "qualifiers": []}}}}"#
        .replace("CONTROLLER", CONTROLLER)
}

/// `exile()` as the body of a choice of `decider`.
fn optional(decider: &str) -> String {
    format!(
        r#"{{"kind": "Optional", "args": {{"decider": {{"kind": "{decider}"}}, "body": {{"instructions": [{}]}}}}}}"#,
        exile()
    )
}

/// The permission to play the card of result 0 until end of turn.
fn permit() -> String {
    r#"{"kind": "Effect", "args": {"result": 4294967295, "operation": {"kind": "CreateContinuousEffect", "args": {
        "affected": {"Players": {"args": {"kind": "AbilityController"}, "kind": "One"}},
        "changes": [{"kind": "PlayerRule", "args": {"PlayPermission": {"action": "Either",
            "cards": {"args": {"args": {"index": 0, "phase": "After", "result": 0}, "kind": "Result"}, "kind": "One"},
            "filter": {"kind": "Any"}, "origins": ["Exile"], "terms": null}}}],
        "duration": "EndOfTurn", "evaluation": "LiveObjects", "source": {"kind": "Source"}}}}}"#
        .to_owned()
}

fn effects(instructions: &[String]) -> Result<Vec<Effect>, String> {
    let card = format!(
        r#"{{"characteristics": {{"card_types": ["Artifact"], "supertypes": [], "subtypes": [],
            "mana_cost": [{{"Generic": 2}}], "power_toughness": null}},
          "abilities": [{{"kind": "Triggered", "args": {{
            "announcement": {{"modes": null, "targets": []}},
            "body": {{"instructions": [{}]}},
            "event": {{"Turn": {{"players": {CONTROLLER}, "point": "UpkeepBegins"}}}},
            "intervening_if": null, "limits": {{"per_turn": null, "total": null}}}}}}],
          "name": "Invented Stand-in", "schema_version": 240}}"#,
        instructions.join(",")
    );
    let rec = FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test Engine".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Absent".into(),
        meld: None,
        card: parse(card.as_bytes()).expect("sample JSON parses"),
    };
    let card = lower::lower(&rec)?;
    let Ability::Triggered { body, .. } = &card.abilities[0] else {
        panic!("the card's one ability is triggered");
    };
    Ok(body.effects.clone())
}

/// The controller's own choice to exile, then the permission: one effect, the
/// choice around one impulse exile.
#[test]
fn a_may_exile_then_its_permission_lowers_inside_the_choice() {
    let got = effects(&[optional("AbilityController"), permit()]).expect("lowers");
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(format!("{got:?}").contains("ExilePlayable"), "{got:?}");
}

/// Another player's choice is not this shape: the permission reads the kept set of the move, empty
/// when that player declined (CR 608.2c). A second permission still refuses.
#[test]
fn another_deciders_exile_is_kept_and_a_later_reader_refuses() {
    let got = effects(&[optional("EventSubject"), permit()]).expect("lowers");
    let s = format!("{got:?}");
    assert!(s.contains("MayBy(EventSubject, "), "{s}");
    assert!(s.contains("Kept(128, "), "{s}");
    assert!(s.contains("cards: Moved(128)"), "{s}");
    let got = effects(&[optional("AbilityController"), permit(), permit()]);
    assert!(got.is_err(), "{got:?}");
}
