//! `KeywordAct::Connive` compiles to its routine (CR 701.50a, 701.50c,
//! 701.50e). Invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::{Body, Effect, KeywordAct};
use gx_ir::filter::{Filter, ObjRef, Zone};
use gx_ir::value::Value;
use gx_prog::op::disassemble;

fn connive(o: ObjRef, n: Value) -> Effect {
    Effect::KeywordAct(Box::new(KeywordAct::Connive(o, n)))
}

/// The routine of "when this enters, [effect]", as text, or its refusal.
fn compile(e: Effect) -> Result<String, String> {
    let ev = TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Battlefield,
        objects: Filter::Any,
    };
    let b = Body {
        effects: vec![e],
        ..Default::default()
    };
    let row = layout::trigger_row(&ev, &b, &Subtypes::default())?;
    let mut text = String::new();
    disassemble(&row.ops, &mut text).expect("the routine disassembles");
    Ok(text)
}

/// Red on origin/main: the variant does not exist; the routine draws,
/// discards the chosen cards as one batch and counts the set they left.
#[test]
fn it_draws_then_discards_then_counts_the_set() {
    let text = compile(connive(ObjRef::Source, Value::Fixed(1))).expect("compiles");
    let at = |p: &str| text.lines().position(|l| l.starts_with(p)).unwrap_or(usize::MAX);
    assert!(at("GET r") < at("DRAW r"), "{text}");
    assert!(at("DRAW r") < at("CHOOSE_HAND r"), "{text}");
    assert!(at("CHOOSE_HAND r") < at("MOVE_SET #"), "{text}");
    assert!(at("MOVE_SET #") < at("FOR_EACH_IN r"), "{text}");
    assert!(at("FOR_EACH_IN r") < at("ADD_COUNTERS ctx.self"), "{text}");
    assert!(at("ADD_COUNTERS ctx.self") < at("DESIGNATE ctx.self, #19"), "{text}");
}

/// The count is read from the discard's set, never from the graveyard.
#[test]
fn the_count_reads_no_graveyard() {
    let text = compile(connive(ObjRef::Source, Value::Fixed(1))).expect("compiles");
    assert_eq!(text.lines().filter(|l| l.starts_with("COUNT ")).count(), 0, "{text}");
}

#[test]
fn a_count_of_two_picks_two_cards() {
    let text = compile(connive(ObjRef::Source, Value::Fixed(2))).expect("compiles");
    assert!(text.contains("DRAW r") && text.contains(", #2"), "{text}");
    assert!(text.contains("CHOOSE_HAND r"), "{text}");
}

#[test]
fn event_subject_connive_compiles_single_and_refuses_batch() {
    let text = compile(connive(ObjRef::EventSubject, Value::Fixed(1))).expect("compiles");
    assert!(text.contains("FOR_EACH_OBJ r"), "{text}");
    assert!(text.contains("DESIGNATE r"), "{text}");
    let batch = TriggerEvent::Batch(Box::new(TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Battlefield,
        objects: Filter::Any,
    }));
    let b = Body {
        effects: vec![connive(ObjRef::EventSubject, Value::Fixed(1))],
        ..Default::default()
    };
    assert!(layout::trigger_row(&batch, &b, &Subtypes::default()).is_err());
}

#[test]
fn connives_trigger_compiles_to_on_connives() {
    let ev = TriggerEvent::Connives(Filter::Any);
    let b = Body {
        effects: vec![Effect::Draw(
            gx_ir::filter::PlayerSet::One(gx_ir::filter::PlayerRef::You),
            Value::Fixed(1),
        )],
        ..Default::default()
    };
    let row = layout::trigger_row(&ev, &b, &Subtypes::default()).expect("compiles");
    assert_eq!(row.on, gx_prog::spell::On::Connives);
}

#[test]
fn a_count_that_is_not_a_constant_refuses() {
    let got = compile(connive(ObjRef::Source, Value::Fixed(0)));
    assert_eq!(got, Err("engine:connive count".to_owned()));
}
