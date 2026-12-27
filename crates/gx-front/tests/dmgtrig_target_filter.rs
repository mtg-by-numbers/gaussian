//! A damage trigger's target filter is lowered outside the body, so it cannot
//! read the damage amount (CR 603.2, 120.3). "That much" in a target filter
//! refuses by its kind (`Expr::EventAmount`) exactly as it does in a trigger
//! whose event deals no damage, instead of lowering to a `Filter::Compare` over
//! a non-constant that only `gx-compile` refuses (`engine:filter number`).
//!
//! The samples are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{ability, filter};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// A filter comparing a permanent's power to `that much`.
const FILTER: &str = r#"{"kind":"Property","args":{"property":"Power","test":{"kind":"Compare","args":{
    "comparison":"LessOrEqual","value":{"kind":"EventAmount"}}}}}"#;

/// A battlefield permanent target with [`FILTER`].
fn target() -> String {
    format!(
        r#"{{"chooser":null,"constraints":[],"count":{{"Exactly":{{"args":1,"kind":"Constant"}}}},
        "distribute":null,"filter":{FILTER},
        "kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},
        "players":null,"slot":0}}"#
    )
}

/// "Whenever this deals damage, draw a card": the body reads nothing of the event.
const BODY: &str = r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"Draw",
    "args":{"players":{"kind":"One","args":{"kind":"AbilityController"}},
    "amount":{"kind":"Constant","args":1}}}}}]}"#;

/// "Whenever this is dealt damage, you gain that much life".
const THAT_MUCH: &str = r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"GainLife",
    "args":{"players":{"kind":"One","args":{"kind":"AbilityController"}},
    "amount":{"kind":"EventAmount"}}}}}]}"#;

const DAMAGE_EVENT: &str = r#"{"Damage":{"grouping":"SourceRecipient","kind":"Any",
    "recipients":{"Players":{"kind":"All"}},
    "source_kind":"Permanent","sources":{"kind":"SameObject","args":{"kind":"Source"}},
    "subject":"Source"}}"#;

const UPKEEP_EVENT: &str = r#"{"Turn":{"players":{"kind":"One","args":{"kind":"AbilityController"}},
    "point":"UpkeepBegins"}}"#;

fn triggered(event: &str, body: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Triggered","args":{{"intervening_if":null,"limits":{{}},
        "announcement":{{"modes":null,"targets":[{}]}},"body":{body},"event":{event}}}}}"#,
        target()
    ))
}

/// The same trigger with no targets, so only the body is lowered.
fn untargeted(event: &str, body: &str) -> Value {
    let s = r#"{"kind":"Triggered","args":{"intervening_if":null,"limits":{},
        "announcement":{"modes":null,"targets":[]},"body":BODY,"event":EVENT}}"#;
    json(&s.replace("BODY", body).replace("EVENT", event))
}

/// CR 603.2, 120.3: a target filter's "that much" is not the damage amount.
#[test]
fn a_damage_triggers_target_filter_does_not_read_the_damage_amount() {
    let damage = ability::ability(&triggered(DAMAGE_EVENT, BODY)).err();
    let upkeep = ability::ability(&triggered(UPKEEP_EVENT, BODY)).err();
    assert_eq!(damage, Some("Expr::EventAmount".to_owned()), "damage");
    assert_eq!(damage, upkeep, "the same refusal a non-damage trigger gets");
}

/// The same filter on its own lowers a number: the refusal the two share.
#[test]
fn the_filter_refuses_the_number_by_its_kind() {
    assert_eq!(
        filter::filter(&json(FILTER)).err(),
        Some("Expr::EventAmount".to_owned())
    );
}

/// One mode of a modal trigger: its own target specs and its one body.
fn mode(target: Option<String>, body: &str) -> String {
    let targets = target
        .map(|t| format!("[{t}]"))
        .unwrap_or_else(|| "[]".to_owned());
    format!(
        r#"{{"announcement":{{"modes":null,"targets":{targets}}},"body":{body},
        "requires":null,"weight":1}}"#
    )
}

/// A "choose one" damage trigger (CR 603.3c, 700.2a) whose modes are
/// `options`.
fn modal_trigger(options: &[String]) -> Value {
    let s = r#"{"kind":"Triggered","args":{"intervening_if":null,"limits":{},
        "announcement":{"modes":{"budget":null,
        "count":{"maximum":{"kind":"Constant","args":1},"minimum":{"kind":"Constant","args":1}},
        "mechanism":{"Announced":{"chooser":"Controller","method":"PlayerChoice"}},
        "options":[OPTIONS],
        "rules":{"acceptance":"Required","availability":"Any","repetition":"OnceEach",
        "surcharge":null,"targets":"MayShare"}},"targets":[]},
        "body":{"instructions":[]},"event":DAMAGE}}"#;
    json(
        &s.replace("OPTIONS", &options.join(","))
            .replace("DAMAGE", DAMAGE_EVENT),
    )
}

/// CR 603.2, 120.3, 700.2c: a mode's target filter is lowered outside the
/// trigger's body too, so "that much" there refuses by its kind instead of
/// lowering a non-constant the compiler only refuses (`engine:filter number`).
#[test]
fn a_modal_damage_triggers_mode_target_filter_does_not_read_the_amount() {
    let options = [mode(Some(target()), BODY), mode(None, BODY)];
    assert_eq!(
        ability::ability(&modal_trigger(&options)).err(),
        Some("Expr::EventAmount".to_owned())
    );
}

/// Guard: a mode's body is inside the trigger's body and still reads the
/// amount (CR 603.2, 120.3).
#[test]
fn a_modal_damage_triggers_mode_body_still_reads_the_amount() {
    let options = [mode(None, THAT_MUCH), mode(None, BODY)];
    let lowered = format!(
        "{:?}",
        ability::ability(&modal_trigger(&options)).expect("the mode body lowers")
    );
    assert!(lowered.contains("EventAmount"), "{lowered}");
}

/// Guard: the body of a damage trigger still reads the amount (CR 603.2).
#[test]
fn a_damage_triggers_body_still_reads_the_amount() {
    let lowered = format!(
        "{:?}",
        ability::ability(&untargeted(DAMAGE_EVENT, THAT_MUCH)).expect("the body lowers")
    );
    assert!(lowered.contains("EventAmount"), "{lowered}");
    assert_eq!(
        ability::ability(&untargeted(UPKEEP_EVENT, THAT_MUCH)).err(),
        Some("Expr::EventAmount".to_owned()),
        "outside a damage trigger's body it still refuses"
    );
}

/// CR 603.2: if lowering a damage trigger body panics, `IN_BODY` must be
/// restored on unwind so subsequent lowerings on the same thread do not
/// observe `EventAmount` as enabled.
#[test]
fn dmgtrig_in_body_restores_after_panic() {
    use gx_front::lower::dmgtrig;
    use gx_ir::ability::TriggerEvent;
    use gx_ir::dmgtrig::{DamageEvent, Per, Recipients, Subject};
    use gx_ir::filter::{Filter, PlayerSet};

    let ev = TriggerEvent::Damage(Box::new(DamageEvent {
        sources: Filter::Any,
        recipients: Recipients::Players(PlayerSet::All),
        kind: gx_ir::dmgtrig::DamageKind::Any,
        subject: Subject::Source,
        per: Per::SourceRecipient,
    }));
    let res = std::panic::catch_unwind(|| {
        dmgtrig::body(&ev, || {
            panic!("boom");
        });
    });
    assert!(res.is_err());
    assert_eq!(
        dmgtrig::amount(),
        None,
        "IN_BODY leaked across panic unwind"
    );
}
