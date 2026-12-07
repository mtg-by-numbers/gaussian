//! "That player controls" (CR 603.2, 109.5) and "defending player controls"
//! (CR 506.2) over a set a routine loops: the seat is a guard the loop tests
//! per object, not a filter atom (`routine::guards`), so a trigger body
//! compiles them. A body that is no trigger's has no event, so "that player"
//! refuses there.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{compile, compile_trigger};
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{CardType, Filter, ObjSet, Relation, Zone};
use gx_ir::value::Value;
use gx_prog::filter::prop;
use gx_prog::op::{Arg, Instr, Opcode};

/// "Creatures `who` controls": a battlefield set.
fn creatures_of(who: Relation) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(who),
        ]),
    }
}

fn body(effect: Effect) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![effect],
        ..Default::default()
    }
}

/// 1 damage to each creature `who` controls.
fn pings(who: Relation) -> Body {
    body(Effect::Damage {
        to: Recipient::Objects(creatures_of(who)),
        amount: Value::Fixed(1),
    })
}

/// Damage equal to the number of creatures `who` controls, to each of them.
fn counted(who: Relation) -> Body {
    body(Effect::Damage {
        to: Recipient::Objects(creatures_of(Relation::You)),
        amount: Value::Count(Box::new(creatures_of(who))),
    })
}

/// The `GET` props and ops of a compiled routine, in order.
fn gets(b: &Body) -> (Vec<Opcode>, Vec<Arg>) {
    let c = compile_trigger(b, &Subtypes::default(), Zone::Graveyard).expect("compiles");
    let ins: Vec<Instr> = c
        .ops
        .iter()
        .filter_map(|&w| Instr::decode(w).ok())
        .collect();
    let props = ins
        .iter()
        .filter(|i| i.op == Opcode::Get)
        .filter_map(|i| i.args.get(2).copied())
        .collect();
    (ins.iter().map(|i| i.op).collect(), props)
}

#[test]
fn damage_to_what_that_player_controls_loops_with_a_seat_guard() {
    let (ops, props) = gets(&pings(Relation::EventSubject));
    assert!(ops.contains(&Opcode::ForEachObj), "{ops:?}");
    assert!(
        props.contains(&Arg::Imm(u16::from(prop::CONTROLLER))),
        "each object's controller is read: {props:?}"
    );
}

#[test]
fn a_count_of_what_that_player_controls_loops_with_a_seat_guard() {
    let (ops, props) = gets(&counted(Relation::EventSubject));
    assert!(
        ops.iter().filter(|&&o| o == Opcode::ForEachObj).count() >= 2,
        "{ops:?}"
    );
    assert!(
        props.contains(&Arg::Imm(u16::from(prop::CONTROLLER))),
        "{props:?}"
    );
}

#[test]
fn damage_to_what_the_defending_player_controls_reads_the_defending_seat() {
    let (ops, props) = gets(&pings(Relation::DefendingPlayerOfSource));
    assert!(ops.contains(&Opcode::ForEachObj), "{ops:?}");
    assert!(
        props.contains(&Arg::Imm(u16::from(prop::DEFENDING))),
        "the source's defending seat is read before the loop: {props:?}"
    );
    assert!(
        props.contains(&Arg::Imm(u16::from(prop::CONTROLLER))),
        "{props:?}"
    );
}

#[test]
fn a_count_of_what_the_defending_player_controls_compiles() {
    let (_, props) = gets(&counted(Relation::DefendingPlayerOfSource));
    assert!(
        props.contains(&Arg::Imm(u16::from(prop::DEFENDING))),
        "{props:?}"
    );
}

/// A body that is no trigger's has no event: "that player" refuses by name.
#[test]
fn that_player_outside_a_trigger_refuses() {
    let e = compile(&pings(Relation::EventSubject), &Subtypes::default()).expect_err("refused");
    assert_eq!(e, "engine:event subject outside a trigger");
}
