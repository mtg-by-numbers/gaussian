//! `KeywordAct::Clash` compiles to the clash of the controller and one chosen
//! opponent (CR 701.30a-d): the choice, the two reveals, the choices to
//! bottom, the move, and the effects only on a win.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect, KeywordAct};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet, Zone};
use gx_ir::value::Value;
use gx_prog::op::disassemble;

fn clash(win: Vec<Effect>) -> Body {
    Body {
        effects: vec![Effect::KeywordAct(Box::new(KeywordAct::Clash { with: None, won: win, lost: Vec::new() }))],
        ..Default::default()
    }
}

fn gain() -> Effect {
    Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(3))
}

fn compile(b: &Body) -> Result<String, String> {
    let ev = TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Battlefield,
        objects: Filter::Any,
    };
    let card = Card {
        types: vec![CardType::Enchantment],
        abilities: vec![Ability::Triggered {
            event: ev,
            body: b.clone(),
        }],
        ..Card::default()
    };
    let row = layout::compile(&card, &Subtypes::default())?;
    let mut text = String::new();
    disassemble(&row.triggers[0].ops, &mut text).expect("the routine disassembles");
    Ok(text)
}

fn count(text: &str, op: &str) -> usize {
    text.lines().filter(|l| l.contains(op)).count()
}

fn at(text: &str, op: &str) -> usize {
    text.lines().position(|l| l.contains(op)).expect(op)
}

/// Red on origin/main: the variant does not exist.
#[test]
fn the_controller_chooses_one_opponent_and_only_two_seats_take_part() {
    let text = compile(&clash(vec![gain()])).expect("compiles");
    // One choice of one seat by the controller, made before any card is named.
    assert_eq!(count(&text, "CHOOSE_SEAT"), 1, "{text}");
    assert!(at(&text, "CHOOSE_SEAT") < at(&text, "REVEAL"), "{text}");
    // The reveal and the choice loops each test that the seat is one of the two.
    assert_eq!(count(&text, "FOR_EACH_SEAT"), 2, "{text}");
    assert!(count(&text, "JUMP_IF_NOT") >= 5, "{text}");
    // Reveal to every seat, a choice per player, one move together.
    assert_eq!(count(&text, "REVEAL"), 1, "{text}");
    assert_eq!(count(&text, "CHOOSE_MAY"), 1, "{text}");
    assert_eq!(count(&text, "MOVE_SET"), 1, "{text}");
}

#[test]
fn the_effects_run_only_after_the_move_and_the_comparison() {
    let text = compile(&clash(vec![gain()])).expect("compiles");
    assert_eq!(count(&text, "GAIN_LIFE"), 1, "{text}");
    let last_lt = text.lines().enumerate().filter(|(_, l)| l.starts_with("LT ")).map(|(i, _)| i).last().expect("LT");
    assert!(at(&text, "MOVE_SET") < last_lt && last_lt < at(&text, "GAIN_LIFE"), "{text}");
    assert!(at(&text, "MOVE_SET") < at(&text, "GAIN_LIFE"), "{text}");
}

#[test]
fn a_clash_with_no_effects_still_clashes() {
    let text = compile(&clash(vec![])).expect("compiles");
    assert_eq!(count(&text, "GAIN_LIFE"), 0, "{text}");
    assert_eq!(count(&text, "MOVE_SET"), 1, "{text}");
}
