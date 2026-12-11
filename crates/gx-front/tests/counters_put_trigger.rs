//! A trigger on one or more counters being put on the source, and "this
//! ability triggers only once each turn" (`EventSpec::Counters`,
//! `BatchPer::Subject`, CR 603.2, 603.2h, 122.1a): the counters event lowers
//! to [`TriggerEvent::CountersPut`], the release's subject batch is that one
//! event (one object cannot be the subject of two batches), and a
//! `per_turn: 1` limit wraps it in [`TriggerEvent::OnceEachTurn`] (CR 603.2h).
//! The samples are hand-written in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::ability::{ability, trigger_event};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::Counter;
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The counters event of the release: +1/+1 counters on the source, put by
/// the ability's controller.
const COUNTERS_PUT: &str = r#"{"Counters":{
    "by":{"args":{"kind":"AbilityController"},"kind":"One"},
    "change":"Put",
    "kind":{"PowerToughness":[1,1]},
    "objects":{"args":{"kind":"Source"},"kind":"SameObject"}}}"#;

/// The same event with `change` and `kind` replaced.
fn counters(change: &str, kind: &str) -> String {
    format!(
        r#"{{"Counters":{{"by":{{"args":{{"kind":"AbilityController"}},"kind":"One"}},
            "change":"{change}","kind":{kind},
            "objects":{{"args":{{"kind":"Source"}},"kind":"SameObject"}}}}}}"#
    )
}

/// The release's `{"Batch":{"per":"Subject",...}}` around `event`.
fn batch_subject(event: &str) -> String {
    format!(r#"{{"Batch":{{"count":null,"including":null,"per":"Subject","event":{event}}}}}"#)
}

/// The release's "draw a card" body.
const DRAW: &str = r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"Draw",
    "args":{"players":{"kind":"One","args":{"kind":"AbilityController"}},
    "amount":{"kind":"Constant","args":1}}}}}]}"#;

/// A triggered ability with `event` and `limits`.
fn triggered(event: &str, limits: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Triggered","args":{{"intervening_if":null,"limits":{limits},
        "announcement":{{"modes":null,"targets":[]}},"body":{DRAW},"event":{event}}}}}"#
    ))
}

/// The release's ability: the subject batch, once each turn.
fn release() -> Value {
    triggered(
        &batch_subject(COUNTERS_PUT),
        r#"{"per_turn":1,"total":null}"#,
    )
}

/// CR 603.2, 603.2h, 122.1a: the release lowers to the counters event, once
/// each turn.
#[test]
fn the_release_lowers_to_one_counters_put_each_turn() {
    let Ability::Triggered { event, .. } = ability(&release()).expect("the release lowers") else {
        panic!("not a triggered ability");
    };
    assert_eq!(
        event,
        TriggerEvent::OnceEachTurn(Box::new(TriggerEvent::CountersPut {
            objects: Filter::SameObject(ObjRef::Source),
            counter: Counter::PlusOne,
            by: Some(PlayerSet::One(PlayerRef::You)),
        }))
    );
}

/// CR 603.2: without the once-each-turn limit the event is the plain counters
/// put, with no wrapper.
#[test]
fn a_counters_put_without_a_limit_lowers_plain() {
    let Ability::Triggered { event, .. } =
        ability(&triggered(&batch_subject(COUNTERS_PUT), "{}")).expect("the ability lowers")
    else {
        panic!("not a triggered ability");
    };
    assert_eq!(
        event,
        TriggerEvent::CountersPut {
            objects: Filter::SameObject(ObjRef::Source),
            counter: Counter::PlusOne,
            by: Some(PlayerSet::One(PlayerRef::You)),
        }
    );
}

/// CR 122.1a: -1/-1 counters are the other shape the kind names.
#[test]
fn minus_one_counters_lower() {
    assert_eq!(
        trigger_event(&json(&counters("Put", r#"{"PowerToughness":[-1,-1]}"#))),
        Ok(TriggerEvent::CountersPut {
            objects: Filter::SameObject(ObjRef::Source),
            counter: Counter::MinusOne,
            by: Some(PlayerSet::One(PlayerRef::You)),
        })
    );
}

/// CR 122.1a: a counter of a named kind has no place yet (M1L-9b).
#[test]
fn a_named_counter_refuses() {
    assert_eq!(
        trigger_event(&json(&counters("Put", r#"{"Named":"StunCounter"}"#))),
        Err("CounterKind::Named".to_owned())
    );
}

/// CR 122.1a: only putting counters is this trigger; removing them is out of
/// scope.
#[test]
fn a_counter_removal_refuses() {
    assert_eq!(
        trigger_event(&json(&counters("Remove", r#"{"PowerToughness":[1,1]}"#))),
        Err("CounterChange::Remove".to_owned())
    );
}

/// CR 603.2c: a subject batch around anything else keeps today's refusal.
#[test]
fn another_subject_batch_refuses() {
    let attacks = r#"{"Object":{"event":"Attacks","objects":{"args":{"kind":"Source"},
        "kind":"SameObject"}}}"#;
    assert_eq!(
        trigger_event(&json(&batch_subject(attacks))),
        Err("BatchPer::Subject".to_owned())
    );
}

/// CR 603.2c, 122.1a: `BatchPer::Subject` on any `CountersPut` filter lowers; `kind: null` refuses.
#[test]
fn non_source_subject_batch_counters_put_lowers() {
    let c = r#"{"Counters":{"by":null,"change":"Put","kind":{"PowerToughness":[1,1]},"objects":{"kind":"CardType","args":"Creature"}}}"#;
    assert_eq!(
        trigger_event(&json(&batch_subject(c))),
        Ok(TriggerEvent::CountersPut { objects: Filter::Type(gx_ir::filter::CardType::Creature), counter: Counter::PlusOne, by: None })
    );
    let untyped = r#"{"Counters":{"by":null,"change":"Put","kind":null,"objects":{"kind":"CardType","args":"Creature"}}}"#;
    assert_eq!(trigger_event(&json(&batch_subject(untyped))), Err("BatchPer::Subject".to_owned()));
}

/// CR 603.2h: only "once each turn" is the wrapper; a larger limit has no
/// meaning here.
#[test]
fn a_per_turn_above_one_refuses() {
    assert_eq!(
        ability(&triggered(
            &batch_subject(COUNTERS_PUT),
            r#"{"per_turn":2,"total":null}"#
        ))
        .err(),
        Some("shape:trigger limits".to_owned())
    );
    assert_eq!(
        ability(&triggered(
            &batch_subject(COUNTERS_PUT),
            r#"{"per_turn":null,"total":2}"#
        ))
        .err(),
        Some("shape:trigger limits".to_owned())
    );
}
