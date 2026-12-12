//! `KeywordAct::RingTempts` compiles to the Ring's ops (CR 701.54a, 701.54c,
//! 701.54d): level, choice, bearer effect while controlled, and the event.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect, KeywordAct};
use gx_ir::filter::{CardType, Filter, PlayerRef, Zone};
use gx_prog::op::disassemble;

fn body(effects: Vec<Effect>) -> Body {
    Body {
        effects,
        ..Default::default()
    }
}

fn tempt() -> Effect {
    Effect::KeywordAct(Box::new(KeywordAct::RingTempts(PlayerRef::You)))
}

fn row(b: &Body) -> Result<layout::Row, String> {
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
    layout::compile(&card, &Subtypes::default())
}

fn compile(b: &Body) -> Result<String, String> {
    let mut text = String::new();
    disassemble(&row(b)?.triggers[0].ops, &mut text).expect("the routine disassembles");
    Ok(text)
}

fn count(text: &str, op: &str) -> usize {
    text.lines().filter(|l| l.contains(op)).count()
}

/// Red on origin/main: the variant does not exist.
#[test]
fn a_tempt_is_the_level_the_choice_the_bearer_and_the_event() {
    let text = compile(&body(vec![tempt()])).expect("compiles");
    assert_eq!(count(&text, "DESIGNATE ctx.controller, #12, #0"), 1, "{text}");
    assert_eq!(count(&text, "CHOOSE_OBJ"), 1, "{text}");
    assert_eq!(count(&text, "ADD_EFFECT #0,"), 1, "{text}");
    assert!(text.contains(", #4"), "while controlled: {text}");
    assert_eq!(count(&text, "DESIGNATE ctx.controller, #13, #0"), 1, "{text}");
    // The event comes after the choice, even when nothing was chosen.
    let at = |s: &str| text.lines().position(|l| l.contains(s)).expect(s);
    assert!(at("#12") < at("CHOOSE_OBJ") && at("ADD_EFFECT") < at("#13"), "{text}");
}

/// Two tempts in one ability: two levels, two choices, each its own effect and
/// its own emblem placeholder, and registers that do not clash.
#[test]
fn two_tempts_have_a_choice_and_an_effect_each() {
    let text = compile(&body(vec![tempt(), tempt()])).expect("compiles");
    assert_eq!(count(&text, "CHOOSE_OBJ"), 2, "{text}");
    assert_eq!(count(&text, "ADD_EFFECT #0,"), 1, "{text}");
    assert_eq!(count(&text, "ADD_EFFECT #8,"), 1, "{text}");
    assert_eq!(count(&text, "#12, #0"), 1, "{text}");
    assert_eq!(count(&text, "#12, #1"), 1, "{text}");
    let r = row(&body(vec![tempt(), tempt()])).expect("compiles");
    assert_eq!(r.effects.triggers[0].len(), 2);
}

/// A tempt makes the program's emblem face: one for the routine.
#[test]
fn the_tempt_has_an_emblem_face_with_no_ability() {
    let r = row(&body(vec![tempt()])).expect("compiles");
    let faces = &r.tokens.triggers[0];
    assert_eq!(faces.len(), 1);
    assert!(faces[0].emblem && faces[0].name.is_empty());
    assert!(faces[0].row.abilities.is_empty() && faces[0].row.triggers.is_empty());
}
