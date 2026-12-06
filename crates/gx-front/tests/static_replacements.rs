//! The replace family (`gx_front::lower::replace`): a permanent's own
//! replacement and prevention effects that are not how it enters (CR 614.1,
//! 614.1a, 615.1) lower to `Ability::Replacement` in the two shapes the M1
//! cards carry, and every other shape keeps the `Ability::Replacement`
//! refusal. The samples are written by hand in the parser's shape: no card
//! text.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, Repl};
use gx_front::json::{Value, parse};
use gx_front::lower::ability;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn replacement(active: &str, event: &str, body: &[String]) -> Value {
    json(&format!(
        r#"{{"kind":"Replacement","args":{{"active":"{active}","event":{event},"body":{{"instructions":[{}]}}}}}}"#,
        body.join(",")
    ))
}

fn effect(result: u32, operation: &str) -> String {
    format!(r#"{{"kind":"Effect","args":{{"result":{result},"operation":{operation}}}}}"#)
}

fn modify(change: &str) -> String {
    format!(r#"{{"kind":"ModifyEvent","args":{{"change":{change}}}}}"#)
}

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;

fn damage_event(kind: &str, recipients: &str, sources: &str) -> String {
    format!(
        r#"{{"Damage":{{"grouping":"SourceRecipient","kind":"{kind}",
        "recipients":{recipients},"source_kind":"Any","sources":{sources},
        "subject":"Recipient"}}}}"#
    )
}

const SELF: &str = r#"{"Objects":{"kind":"SameObject","args":{"kind":"Source"}}}"#;
const ANY: &str = r#"{"kind":"Any"}"#;

/// "Prevent all combat damage that would be dealt to this permanent"
/// (CR 615.1, 510.2).
fn prevent_combat() -> Value {
    replacement(
        "Battlefield",
        &damage_event("Combat", SELF, ANY),
        &[effect(4294967295, &modify(r#"{"PreventDamage":"All"}"#))],
    )
}

/// "If you would gain life, you gain that much plus N instead" (CR 614.1a).
fn gain_life_plus(n: i64) -> Value {
    let event = format!(r#"{{"Player":{{"event":"GainLife","players":{YOU}}}}}"#);
    let gain = format!(
        r#"{{"kind":"GainLife","args":{{"amount":{{"kind":"Add","args":[
        {{"kind":"EventAmount"}},{{"kind":"Constant","args":{n}}}]}},"players":{YOU}}}}}"#
    );
    replacement(
        "Battlefield",
        &event,
        &[
            effect(4294967295, &modify(r#""Cancel""#)),
            effect(4294967294, &gain),
        ],
    )
}

/// The refusal the `Replacement` arm leaves for every shape not lowered.
fn refusal(a: &Value) -> Option<String> {
    ability::ability(a).err()
}

#[test]
fn prevent_combat_damage_to_self_lowers() {
    assert_eq!(
        ability::ability(&prevent_combat()),
        Ok(Ability::Replacement(Repl::PreventCombatDamageToSelf))
    );
}

#[test]
fn gain_life_plus_lowers() {
    assert_eq!(
        ability::ability(&gain_life_plus(1)),
        Ok(Ability::Replacement(Repl::GainLifePlus(1)))
    );
    assert_eq!(
        ability::ability(&gain_life_plus(3)),
        Ok(Ability::Replacement(Repl::GainLifePlus(3)))
    );
}

#[test]
fn every_other_shape_keeps_the_refusal() {
    // Combat only: any damage to self is not the M1 shape; the M1P-8a lane
    // lowers it as "prevent all damage that would be dealt to this"
    // (CR 615.1, `lower::lanes::m1p_dmgrepl`).
    let a = replacement(
        "Battlefield",
        &damage_event("Any", SELF, ANY),
        &[effect(4294967295, &modify(r#"{"PreventDamage":"All"}"#))],
    );
    assert_eq!(
        ability::ability(&a),
        Ok(Ability::Replacement(Repl::PreventDamage {
            sources: gx_ir::filter::Filter::Any,
            objects: gx_ir::filter::Filter::SameObject(gx_ir::filter::ObjRef::Source),
            players: None,
            kind: gx_ir::ability::DamageClass::Any,
        }))
    );

    // The recipient must be the source, not any permanent.
    let other = r#"{"Objects":{"kind":"CardType","args":"Creature"}}"#;
    let a = replacement(
        "Battlefield",
        &damage_event("Combat", other, ANY),
        &[effect(4294967295, &modify(r#"{"PreventDamage":"All"}"#))],
    );
    assert_eq!(refusal(&a), Some("Ability::Replacement".to_owned()));

    // A test on the source ("creatures it blocks") is another rule.
    let blocking = r#"{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},
        {"kind":"SameObject","args":{"kind":"Source"}}]}"#;
    let a = replacement(
        "Battlefield",
        &damage_event("Combat", SELF, blocking),
        &[effect(4294967295, &modify(r#"{"PreventDamage":"All"}"#))],
    );
    assert_eq!(refusal(&a), Some("Ability::Replacement".to_owned()));

    // The prevention body must be the whole body.
    let a = replacement(
        "Battlefield",
        &damage_event("Combat", SELF, ANY),
        &[
            effect(4294967295, &modify(r#"{"PreventDamage":"All"}"#)),
            effect(4294967294, &modify(r#""Cancel""#)),
        ],
    );
    assert_eq!(refusal(&a), Some("Ability::Replacement".to_owned()));

    // A gain-life replacement to another player is not this shape (CR
    // 614.1a): it keeps the refusal. A multiply of "that much" lowers
    // (sb-run16, `gain_life_times_lowers`).
    let other = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;
    let e = format!(r#"{{"Player":{{"event":"GainLife","players":{other}}}}}"#);
    let gain = format!(
        r#"{{"kind":"GainLife","args":{{"amount":{{"kind":"Add","args":[
        {{"kind":"EventAmount"}},{{"kind":"Constant","args":1}}]}},"players":{other}}}}}"#
    );
    let a = replacement(
        "Battlefield",
        &e,
        &[
            effect(4294967295, &modify(r#""Cancel""#)),
            effect(4294967294, &gain),
        ],
    );
    assert_eq!(refusal(&a), Some("Ability::Replacement".to_owned()));

    let multiply = format!(
        r#"{{"kind":"GainLife","args":{{"amount":{{"kind":"Multiply","args":[
        {{"kind":"Constant","args":2}},{{"kind":"EventAmount"}}]}},"players":{YOU}}}}}"#
    );
    let e = format!(r#"{{"Player":{{"event":"GainLife","players":{YOU}}}}}"#);
    let a = replacement(
        "Battlefield",
        &e,
        &[
            effect(4294967295, &modify(r#""Cancel""#)),
            effect(4294967294, &multiply),
        ],
    );
    assert_eq!(
        ability::ability(&a),
        Ok(Ability::Replacement(Repl::GainLifeTimes(2)))
    );

    // A zone-move replacement with a token rider ("exile it instead and
    // create a 2/2") needs more than this family carries.
    let a = replacement(
        "Battlefield",
        r#"{"ZoneChange":{"objects":{"kind":"CardType","args":"Creature"}}}"#,
        &[effect(4294967295, &modify(r#""Cancel""#))],
    );
    assert_eq!(refusal(&a), Some("Ability::Replacement".to_owned()));
}
