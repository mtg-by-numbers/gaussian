//! The anyof family's stub (`gx_front::lower::anyof`): its hook returns `None`, so a
//! trigger on any of several events (CR 603.2) refuses by its event kind as before.
//! The anyof family edits this file alone.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::json::{Value, parse};
use gx_front::lower::{ability, anyof};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn refusal<T>(r: Result<T, String>) -> String {
    r.err().unwrap_or_default()
}

const SRC: &str = r#"{"kind":"SameObject","args":{"kind":"Source"}}"#;
const BODY: &str = r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"Draw",
    "args":{"players":{"kind":"All"},"amount":{"kind":"Constant","args":1}}}}}]}"#;

fn enters(objects: &str) -> String {
    format!(r#"{{"ZoneChange":{{"from":null,"to":"Battlefield","objects":{objects}}}}}"#)
}

fn attacks(objects: &str) -> String {
    format!(r#"{{"Object":{{"event":"Attacks","objects":{objects}}}}}"#)
}

fn trigger(events: &[String]) -> Value {
    json(&format!(
        r#"{{"kind":"Triggered","args":{{"intervening_if":null,"limits":{{}},
            "announcement":{{"modes":null,"targets":[]}},"body":{BODY},
            "event":{{"AnyOf":[{}]}}}}}}"#,
        events.join(",")
    ))
}

/// CR 603.2: "whenever this enters or attacks" is two triggered abilities
/// with one body.
#[test]
fn two_alternatives_are_two_abilities_with_equal_bodies() {
    let a = trigger(&[enters(SRC), attacks(SRC)]);
    let abs = anyof::abilities(&a).expect("taken").expect("lowers");
    assert_eq!(abs.len(), 2);
    let (
        Ability::Triggered {
            event: e0,
            body: b0,
        },
        Ability::Triggered {
            event: e1,
            body: b1,
        },
    ) = (&abs[0], &abs[1])
    else {
        panic!("two triggered abilities");
    };
    assert!(matches!(e0, TriggerEvent::ZoneChange { .. }));
    assert!(matches!(e1, TriggerEvent::Attacks(_)));
    assert_eq!(b0, b1);
    // The ability hook stays the single-event path: it still refuses.
    assert_eq!(refusal(ability::ability(&a)), "EventSpec::AnyOf");
}

/// CR 603.2c: "this" and "another" cannot match one occurrence.
#[test]
fn this_and_another_are_disjoint() {
    let other = format!(r#"{{"kind":"Not","args":{SRC}}}"#);
    let a = trigger(&[attacks(SRC), attacks(&other)]);
    let abs = anyof::abilities(&a).expect("taken").expect("lowers");
    assert_eq!(abs.len(), 2);
}

/// CR 603.2c: "this or an Angel you control enters" splits disjointly by
/// subtracting `SameObject(Source)` from the non-source alternative.
#[test]
fn this_or_matching_permanent_disjointifies_source() {
    use gx_front::ir::filter::{Filter, ObjRef};
    let angel = r#"{"kind":"AllOf","args":[
        {"kind":"Subtype","args":"Angel"},
        {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}
    ]}"#;
    let a = trigger(&[enters(angel), enters(SRC)]);
    let abs = anyof::abilities(&a).expect("taken").expect("lowers");
    assert_eq!(abs.len(), 2);
    let Ability::Triggered {
        event: TriggerEvent::ZoneChange { objects, .. },
        ..
    } = &abs[0]
    else {
        panic!("expected ZoneChange");
    };
    let Filter::AllOf(parts) = objects else {
        panic!("expected AllOf with Not(SameObject(Source))");
    };
    assert!(parts.contains(&Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)))));
}

/// CR 603.2c: two non-source enters events that can match the same permanent
/// are one ability over either filter, so it triggers once for that permanent.
#[test]
fn overlapping_alternatives_join() {
    let creature = r#"{"kind":"CardType","args":"Creature"}"#;
    let artifact = r#"{"kind":"CardType","args":"Artifact"}"#;
    let a = trigger(&[enters(creature), enters(artifact)]);
    let abs = anyof::abilities(&a).expect("taken").expect("lowers");
    let [Ability::Triggered {
        event: TriggerEvent::ZoneChange { objects, .. },
        ..
    }] = abs.as_slice()
    else {
        panic!("expected one ZoneChange: {abs:?}");
    };
    assert!(matches!(objects, gx_front::ir::filter::Filter::AnyOf(f) if f.len() == 2));
}

/// An alternative that does not lower refuses with its own kind.
#[test]
fn an_unlowered_alternative_refuses_by_its_kind() {
    let bad = r#"{"Object":{"event":"Dies","objects":{"kind":"Any"}}}"#.to_string();
    let a = trigger(&[enters(SRC), bad]);
    let r = anyof::abilities(&a).expect("taken");
    assert_eq!(refusal(r), "ObjectEvent::Dies");
}

#[test]
fn limits_and_other_abilities_are_not_the_hooks() {
    let a = json(
        r#"{"kind":"Triggered","args":{"intervening_if":null,"limits":{"per_turn":1},
            "event":{"AnyOf":[]}}}"#,
    );
    assert!(anyof::abilities(&a).is_none());
    let k = json(r#"{"kind":"Keyword","args":{"kind":"Flying"}}"#);
    assert!(anyof::abilities(&k).is_none());
    let one = json(r#"{"kind":"Triggered","args":{"event":{"Turn":{}}}}"#);
    assert!(anyof::abilities(&one).is_none());
}

#[test]
fn trigger_limits_refuse_as_before() {
    // A printed limit the lane does not lower is refused by `triggered`, as
    // without the split (`per_turn: 1` is the lane's once-each-turn wrap).
    let lim = json(&format!(
        r#"{{"kind":"Triggered","args":{{"intervening_if":null,"limits":{{"per_turn":2}},
            "announcement":{{"modes":null,"targets":[]}},"body":{BODY},
            "event":{{"AnyOf":[{},{}]}}}}}}"#,
        enters(SRC),
        attacks(SRC)
    ));
    assert_eq!(
        refusal(anyof::abilities(&lim).expect("taken")),
        "shape:trigger limits"
    );
}

/// Whether `a` triggers on one of several places of one count, "your first or second each turn" (CR
/// 603.2), which is this family's own shape though its event names no alternatives.
fn any_of_counts(a: &Value) -> bool {
    ["args", "event", "NthEachTurn", "test", "kind"]
        .iter()
        .try_fold(a, |v, k| v.get(k))
        .and_then(Value::str)
        == Some("AnyOf")
}

/// Whether `a` triggers as either main phase begins (CR 505.1, 603.2), two alternatives of this family.
fn either_main_phase(a: &Value) -> bool {
    ["args", "event", "Turn", "point"]
        .iter()
        .try_fold(a, |v, k| v.get(k))
        .and_then(Value::str)
        == Some("MainPhaseBegins")
}

/// Every ability of every face that lowers today and uses none of this
/// family's kinds goes through `anyof::abilities` untouched (`None`), so the hook,
/// which runs first, never takes a face from today's lowering (review
/// #660 R9). Card data: the pinned release (skips, saying so, when absent).
#[test]
fn anyof_takes_nothing_that_lowers_today() {
    use gx_front::census::Schema;
    use gx_front::{lower, ogram};
    use std::collections::BTreeSet;
    let Some(dir) = ogram::default_dir() else {
        println!("w10_anyof: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("the schema's types");
    let lowers: BTreeSet<String> = lower::cached_shared(&rel)
        .expect("the faces decode")
        .iter()
        .map(|l| l.oracle_id.clone())
        .collect();
    let mut seen = 0usize;
    rel.faces(|f, _| {
        if !f.pool || !lowers.contains(&f.oracle_id) {
            return;
        }
        for a in f.card.get("abilities").and_then(Value::arr).unwrap_or(&[]) {
            let mut kinds = BTreeSet::new();
            schema.ability(a, &mut kinds);
            let own = any_of_counts(a) || either_main_phase(a) || a_card_played(a);
            if kinds.contains("EventSpec::AnyOf") || own {
                continue;
            }
            assert!(
                anyof::abilities(a).is_none(),
                "anyof takes an ability of {}",
                f.oracle_id
            );
            seen += 1;
        }
    })
    .expect("the faces decode");
    assert!(seen > 0, "no ability checked");
}

/// Whether `a` triggers on a card played, a land played or a spell cast (CR 701.18b), two alternatives of
/// this family.
fn a_card_played(a: &Value) -> bool {
    if a.get("kind").and_then(Value::str) == Some("WithPresentation") {
        return a.get("args").and_then(|x| x.get("ability")).is_some_and(a_card_played);
    }
    ["args", "event", "Player", "event"]
        .iter()
        .try_fold(a, |v, k| v.get(k))
        .and_then(Value::str)
        .is_some_and(|e| matches!(e, "PlaysCard" | "PlaysCardFromExile"))
}
