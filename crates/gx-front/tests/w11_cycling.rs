//! The cycling family (`gx_front::lower::cycling`): an activated ability of
//! the hand lowers to `Ability::Scoped` (CR 113.6b), cycling sets its flag
//! (CR 702.29a), a search body is typecycling (702.29e), and every other
//! shape refuses by name. The samples are written by hand in the parser's
//! shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::scoped::ScopeZone;
use gx_front::json::{Value, parse};
use gx_front::lower::{ability};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const MANA2: &str = r#"{"Mana":[{"Generic":2}]}"#;
const SELF_DISCARD: &str = r#"{"Discard":{"count":{"kind":"Constant","args":1},"filter":{"kind":"SameObject","args":{"kind":"Source"}},"random":false}}"#;
const DRAW: &str = r#"{"kind":"Effect","args":{"operation":{"kind":"Draw","args":{"amount":{"kind":"Constant","args":1},"players":{"kind":"One","args":{"kind":"AbilityController"}}}},"result":4294967295}}"#;

/// A scoped ability: `zones`, `origin`, the cost parts and body
/// instructions of the wrapped activated ability, and the scope's condition.
fn scoped(zones: &str, origin: &str, parts: &[&str], body: &[&str], cond: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Scoped","args":{{"zones":{zones},"condition":{cond},"ability":{{"kind":"Activated","args":{{"origin":{origin},"cost":{{"parts":[{}]}},"limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{}]}}}}}}}}}}"#,
        parts.join(","),
        body.join(",")
    ))
}

fn cycling_card(origin: &str) -> Value {
    scoped(
        r#"["Hand"]"#,
        origin,
        &[MANA2, SELF_DISCARD],
        &[DRAW],
        "null",
    )
}

fn lower(v: &Value) -> Result<Ability, String> {
    ability::ability(v)
}

fn refusal(v: &Value) -> String {
    lower(v).err().unwrap_or_default()
}

/// CR 702.29a: cycling `{2}` is a hand ability that discards the card and
/// draws; the cycling flag is set and the wrapped ability is the activated
/// one the shared lowering makes.
#[test]
fn cycling_lowers_to_a_hand_ability_with_the_flag() {
    let Ok(Ability::Scoped(s)) = lower(&cycling_card(r#"{"Cycling":{"search":null}}"#)) else {
        panic!("not scoped");
    };
    assert_eq!(s.zone, ScopeZone::Hand);
    assert!(s.cycling);
    assert!(matches!(s.ability, Ability::Activated { .. }));
}

/// CR 113.6b: an ordinary activated ability the card says works from the
/// hand lowers the same way, with the cycling flag clear.
#[test]
fn an_ordinary_hand_ability_has_no_cycling_flag() {
    let Ok(Ability::Scoped(s)) = lower(&cycling_card(r#""Ordinary""#)) else {
        panic!("not scoped");
    };
    assert!(!s.cycling);
}

const PLAINS: &str = r#"{"kind":"Subtype","args":"Plains"}"#;

/// A typecycling hand ability whose origin names `want` and whose search body
/// has one choice with filter `have`.
fn typecycling(want: &str, have: &str) -> Value {
    let search = format!(
        r#"{{"kind":"Effect","args":{{"operation":{{"kind":"Search","args":{{"choices":[{{"constraints":[],"count":{{"UpTo":{{"kind":"Constant","args":1}}}},"filter":{have}}}]}}}},"result":0}}}}"#
    );
    scoped(
        r#"["Hand"]"#,
        &format!(r#"{{"Cycling":{{"search":{want}}}}}"#),
        &[MANA2, SELF_DISCARD],
        &[&search],
        "null",
    )
}

/// CR 702.29e: typecycling is cycling; its search body is the library
/// family's, never the scope's refusal while the origin's filter is one the
/// body's choice carries.
#[test]
fn typecycling_is_cycling_and_refuses_by_its_search() {
    let r = refusal(&typecycling(PLAINS, PLAINS));
    assert!(!r.starts_with("shape:scoped"), "{r}");
}

/// CR 113.6b, 602.2a: a hand ability whose cost leaves the card in the hand keeps the scope.
#[test]
fn a_hand_ability_need_not_move_its_card() {
    let v = scoped(r#"["Hand"]"#, r#""Ordinary""#, &[MANA2], &[DRAW], "null");
    let Ok(Ability::Scoped(s)) = lower(&v) else {
        panic!("not scoped");
    };
    assert!(s.zone == ScopeZone::Hand && !s.cycling);
}

/// CR 113.6b, 602.2a: an activated ability that works from exile keeps its scope.
#[test]
fn an_activated_ability_of_exile_keeps_its_scope() {
    let v = scoped(r#"["Exile"]"#, r#""Ordinary""#, &[MANA2], &[DRAW], "null");
    let Ok(Ability::Scoped(s)) = lower(&v) else {
        panic!("not scoped");
    };
    assert!(s.zone == ScopeZone::Exile && !s.cycling);
}

/// CR 702.29e (#6229): an origin filter no choice of the search body carries is
/// a member the lowering would drop, so the card refuses by name.
#[test]
fn a_typecycling_origin_the_body_does_not_search_refuses() {
    let swamp = r#"{"kind":"Subtype","args":"Swamp"}"#;
    assert_eq!(
        refusal(&typecycling(PLAINS, swamp)),
        "shape:scoped cycling search"
    );
}

/// The shapes this family leaves for later refuse by their own name.
#[test]
fn other_shapes_refuse_by_name() {
    let c = r#"{"Cycling":{"search":null}}"#;
    let ord = r#""Ordinary""#;
    let z = |zones: &str| scoped(zones, c, &[MANA2, SELF_DISCARD], &[DRAW], "null");
    assert_eq!(refusal(&z(r#"["Library"]"#)), "shape:scoped library");
    assert_eq!(refusal(&z(r#"["Hand","Graveyard"]"#)), "shape:scoped zones");
    let with_cond = scoped(
        r#"["Hand"]"#,
        c,
        &[MANA2, SELF_DISCARD],
        &[DRAW],
        r#"{"kind":"Any"}"#,
    );
    assert_eq!(refusal(&with_cond), "shape:scoped condition");
    let tap = scoped(
        r#"["Hand"]"#,
        ord,
        &[r#""TapSymbol""#, SELF_DISCARD],
        &[DRAW],
        "null",
    );
    assert_eq!(refusal(&tap), "shape:scoped tap");
    let triggered = json(
        r#"{"kind":"Scoped","args":{"zones":["Hand"],"condition":null,"ability":{"kind":"Triggered","args":{}}}}"#,
    );
    assert_eq!(refusal(&triggered), "shape:scoped triggered");
    let yard_triggered = json(
        r#"{"kind":"Scoped","args":{"zones":["Graveyard"],"condition":null,"ability":{"kind":"Triggered","args":{}}}}"#,
    );
    // CR 113.6b: a graveyard trigger lowers (here its empty body
    // refuses by its own name); so does a graveyard static (`yard_static`),
    // and one of no kind refuses by that name.
    assert_ne!(refusal(&yard_triggered), "shape:scoped graveyard triggered");
    let yard_static = json(
        r#"{"kind":"Scoped","args":{"zones":["Graveyard"],"condition":null,"ability":{"kind":"Static","args":{}}}}"#,
    );
    assert_eq!(refusal(&yard_static), "StaticKind::?");
    let yard_cycling = scoped(
        r#"["Graveyard"]"#,
        c,
        &[MANA2, SELF_DISCARD],
        &[DRAW],
        "null",
    );
    assert_eq!(refusal(&yard_cycling), "ActivationOrigin::Cycling");
    let other = scoped(
        r#"["Hand"]"#,
        r#"{"Equip":{}}"#,
        &[MANA2, SELF_DISCARD],
        &[DRAW],
        "null",
    );
    assert_eq!(refusal(&other), "ActivationOrigin::Equip");
}

/// CR 113.6b: an activated ability the card says works from its owner's
/// graveyard lowers to a graveyard scope; its cost need not move the card,
/// and it is never cycling.
#[test]
fn a_graveyard_ability_lowers_to_a_graveyard_scope() {
    let v = scoped(
        r#"["Graveyard"]"#,
        r#""Ordinary""#,
        &[MANA2],
        &[DRAW],
        "null",
    );
    let Ok(Ability::Scoped(s)) = lower(&v) else {
        panic!("not scoped: {}", refusal(&v));
    };
    assert_eq!(s.zone, ScopeZone::Graveyard);
    assert!(!s.cycling);
    assert!(matches!(s.ability, Ability::Activated { .. }));
}

/// An eminence-style trigger: scoped to `zones`, its "if" the source in the
/// battlefield or the command zone (CR 113.6b, 603.4, 903.6).
fn zones_trigger(zones: &str, kind: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Scoped","args":{{"zones":{zones},"condition":null,"ability":{{"kind":"{kind}","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{DRAW}]}},"event":{{"Object":{{"event":"Attacks","objects":{{"args":{{"kind":"Source"}},"kind":"SameObject"}}}}}},"intervening_if":{{"args":{{"filter":{{"args":[{{"args":{{"Shared":"Battlefield"}},"kind":"InZone"}},{{"args":{{"Shared":"Command"}},"kind":"InZone"}}],"kind":"AnyOf"}},"object":{{"kind":"Source"}}}},"kind":"ObjectMatches"}},"limits":{{"per_turn":null,"total":null}}}}}}}}}}"#
    ))
}

/// A trigger that works in the command zone or on the battlefield lowers to
/// its own scope, in either order; the same "if" still leads its body
/// (CR 603.4: tested again on resolution).
#[test]
fn a_command_zone_or_battlefield_trigger_lowers_to_its_scope() {
    for zones in [r#"["Command","Battlefield"]"#, r#"["Battlefield","Command"]"#] {
        let a = lower(&zones_trigger(zones, "Triggered")).expect(zones);
        let Ability::Scoped(x) = a else {
            panic!("not scoped");
        };
        assert_eq!(x.zone, ScopeZone::CommandOrBattlefield);
        let Ability::Triggered { body, .. } = &x.ability else {
            panic!("not triggered");
        };
        assert!(matches!(
            body.effects.first(),
            Some(gx_front::ir::effect::Effect::Intervening(_))
        ));
    }
}

/// A trigger of the command zone alone lowers to its own scope (CR 113.6b,
/// 903.6); the same "if" still leads its body.
#[test]
fn a_command_zone_alone_trigger_lowers_to_its_scope() {
    let a = lower(&zones_trigger(r#"["Command"]"#, "Triggered")).expect("lowers");
    let Ability::Scoped(x) = a else {
        panic!("not scoped");
    };
    assert_eq!(x.zone, ScopeZone::Command);
    assert!(matches!(x.ability, Ability::Triggered { .. }));
}

/// An activated ability of the command zone alone lowers to the same scope.
#[test]
fn a_command_zone_alone_activated_ability_lowers_to_its_scope() {
    let v = scoped(r#"["Command"]"#, r#""Ordinary""#, &[MANA2], &[DRAW], "null");
    let Ability::Scoped(x) = lower(&v).expect("lowers") else {
        panic!("not scoped");
    };
    assert_eq!(x.zone, ScopeZone::Command);
    assert!(!x.cycling);
}

/// Any other static of the command zone, a static of the command zone alone,
/// a cost change of another pair of zones and a hand with a graveyard stay
/// refused by name.
#[test]
fn the_other_command_zone_shapes_stay_refused() {
    assert_eq!(
        refusal(&zones_trigger(r#"["Command"]"#, "Static")),
        "shape:scoped command"
    );
    assert_eq!(
        refusal(&zones_trigger(r#"["Command","Graveyard"]"#, "Triggered")),
        "shape:scoped zones"
    );
    assert_eq!(
        refusal(&zones_trigger(r#"["Command","Hand"]"#, "Triggered")),
        "shape:scoped zones"
    );
}
