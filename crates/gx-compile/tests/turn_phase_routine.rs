//! `KeywordAct::ExtraTurn` and `Monstrosity` compile to their routines
//! (CR 500.7, 701.37a). Invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::{Body, Effect, KeywordAct};
use gx_ir::filter::{Filter, PlayerRef, Zone};
use gx_ir::value::Value;
use gx_prog::op::disassemble;

fn compile(a: KeywordAct) -> Result<String, String> {
    let ev = TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Battlefield,
        objects: Filter::Any,
    };
    let b = Body {
        effects: vec![Effect::KeywordAct(Box::new(a))],
        ..Default::default()
    };
    let row = layout::trigger_row(&ev, &b, &Subtypes::default())?;
    let mut text = String::new();
    disassemble(&row.ops, &mut text).expect("the routine disassembles");
    Ok(text)
}

fn count(text: &str, op: &str) -> usize {
    text.lines().filter(|l| l.starts_with(op)).count()
}

/// Red on origin/main: the variant does not exist.
#[test]
fn an_extra_turn_is_one_add_turn_for_the_player() {
    let text = compile(KeywordAct::ExtraTurn(PlayerRef::You)).expect("compiles");
    assert_eq!(count(&text, "ADD_TURN ctx.controller"), 1, "{text}");
}

#[test]
fn monstrosity_reads_the_flag_before_it_puts_counters() {
    let text = compile(KeywordAct::Monstrosity(Value::Fixed(3))).expect("compiles");
    let at = |p: &str| text.lines().position(|l| l.starts_with(p)).unwrap_or(usize::MAX);
    assert!(at("GET r") < at("JUMP_IF r"), "{text}");
    assert!(at("JUMP_IF r") < at("ADD_COUNTERS ctx.self"), "{text}");
    assert!(at("ADD_COUNTERS ctx.self") < at("DESIGNATE ctx.self"), "{text}");
    assert!(text.contains("DESIGNATE ctx.self, #15, #0"), "{text}");
}

#[test]
fn monstrosity_jumps_past_the_counters_and_the_designation() {
    let text = compile(KeywordAct::Monstrosity(Value::Fixed(3))).expect("compiles");
    let jump = text.lines().find(|l| l.starts_with("JUMP_IF r")).expect("a jump");
    let to: usize = jump.rsplit('#').next().unwrap().trim().parse().expect("a pc");
    let ops = text.lines().filter(|l| !l.trim().is_empty()).count();
    let des = text.lines().position(|l| l.starts_with("DESIGNATE")).expect("designates");
    assert!(to > des && to <= ops, "{text}");
}
