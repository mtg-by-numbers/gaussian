//! A real card that puts a card onto the battlefield and then changes it
//! (CR 611.2e): its text says the permanent "gains" a keyword, which applies
//! after the permanent is on the battlefield, so the routine has no
//! `BATCH_OPEN` around the put. No card whose text says the permanent "is"
//! or "becomes" something after such a put lowers in the pinned release (the
//! ones read have an arrival the front refuses, or text it does not lower), so
//! the other half has no real card. Skips, saying so, when the release is
//! absent.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile_card;
use gx_front::{lower, ogram};
use gx_ir::card::Card;
use gx_prog::op::Opcode;

/// "It gains haste" after a put.
const GAINS: &str = "00e0b103-892c-49b3-836d-867fff197bbd";
/// Returns a dead creature and, if it's a creature, makes it a Zombie as it enters.
const IF_CREATURE_ZOMBIE: &str = "820052b3-d217-4b30-acc4-fa5af7465e9e";

/// The opcodes of every routine of the card `id` that puts onto the battlefield.
fn routines(id: &str) -> Option<Vec<Vec<u16>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("put_then_change_cards: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let l = cards.iter().find(|l| l.oracle_id == id).expect("lowers");
    let faces: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
    let rows = compile_card(&faces, l.layout, &Subtypes::default()).expect("the card compiles");
    let codes = |ops: &[gx_prog::op::d02_ir_program_filters::Op]| ops.iter().map(|o| o.code()).collect();
    let mut all = Vec::new();
    for r in &rows {
        all.push(codes(&r.ops));
        all.extend(r.triggers.iter().map(|t| codes(&t.ops)));
        all.extend(r.abilities.iter().map(|a| codes(&a.ops)));
    }
    Some(all)
}

#[test]
fn a_put_and_a_gained_keyword_are_two_steps() {
    let Some(all) = routines(GAINS) else { return };
    let (put, add) = (Opcode::PutOntoBattlefield as u16, Opcode::AddEffect as u16);
    let found: Vec<_> = all
        .iter()
        .filter(|r| r.contains(&put) && r.contains(&add))
        .collect();
    assert!(!found.is_empty(), "a routine puts and then changes");
    for r in found {
        assert!(!r.contains(&(Opcode::BatchOpen as u16)), "no batch around the put");
    }
}

#[test]
fn an_if_creature_entering_effect_marks_its_add_effect_operand() {
    let Some(dir) = ogram::default_dir() else {
        println!("put_then_change_cards: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let l = cards
        .iter()
        .find(|l| l.oracle_id == IF_CREATURE_ZOMBIE)
        .expect("lowers");
    let faces: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
    let rows = compile_card(&faces, l.layout, &Subtypes::default()).expect("compiles");
    let trig = &rows[0].triggers[0];
    let add = trig
        .ops
        .iter()
        .find(|o| o.code() == Opcode::AddEffect as u16)
        .expect("has ADD_EFFECT");
    assert!(
        trig.ops.iter().any(|o| o.code() == Opcode::BatchOpen as u16),
        "entering effect stays in the put's batch"
    );
    let want_cond = gx_compile::routine::assemble_text("ADD_EFFECT #0, r0, #256").unwrap()[0].c;
    let want_plain = gx_compile::routine::assemble_text("ADD_EFFECT #0, r0, #0").unwrap()[0].c;
    assert_eq!(add.c, want_cond, "high byte marks IF_CREATURE");

    let unguarded = gx_compile::toggle::with(Some("entering-if-creature-ignored"), || {
        compile_card(&faces, l.layout, &Subtypes::default()).expect("compiles")
    });
    let add_u = unguarded[0].triggers[0]
        .ops
        .iter()
        .find(|o| o.code() == Opcode::AddEffect as u16)
        .expect("has ADD_EFFECT");
    assert_eq!(add_u.c, want_plain, "mutant drops IF_CREATURE");
}
