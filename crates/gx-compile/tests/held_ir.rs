//! Held-set and next-occurrence delayed-trigger IR refusals (CR 603.7a,
//! 603.7b, 603.7c, 400.7): each appended IR field and variant compiles a
//! hand-built body and refuses by name until the engine and compile lanes
//! build them.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::ability::{DelayedTrigger, Step, TriggerEvent};
use gx_ir::effect::{Body, Effect};
use gx_ir::effect::Destination;
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_prog::op::Opcode;
use gx_ir::value::Value;

fn refusal(effect: Effect) -> Option<String> {
    let body = Body {
        targets: Vec::new(),
        effects: vec![effect],
        ..Default::default()
    };
    compile(&body, &Subtypes::default()).err()
}

fn end_step() -> TriggerEvent {
    TriggerEvent::Step {
        step: Step::End,
        players: PlayerSet::One(PlayerRef::You),
    }
}

/// CR 603.7a, 603.7b, 611.2a: a one-shot `next: true` delayed trigger compiles; a repeating
/// `next: true, once: false` one is "until your next turn" and compiles, unless it follows
/// an object, which refuses by name.
#[test]
fn a_next_occurrence_delayed_trigger_refuses_by_name() {
    let ok = refusal(Effect::DelayedTrigger(Box::new(DelayedTrigger {
        event: end_step(),
        body: Body::default(),
        subject: None,
        once: true,
        next: true,
        hold: None,
        player: None,
        number: None,
        first: false,
        waits: None,
        combat: false,
    })));
    assert_eq!(ok, None);
    let until = refusal(Effect::DelayedTrigger(Box::new(DelayedTrigger {
        event: end_step(),
        body: Body::default(),
        subject: None,
        once: false,
        next: true,
        hold: None,
        player: None,
        number: None,
        first: false,
        waits: None,
        combat: false,
    })));
    assert_eq!(until, None);
    let got = refusal(Effect::DelayedTrigger(Box::new(DelayedTrigger {
        event: end_step(),
        body: Body::default(),
        subject: Some(gx_ir::ability::Followed::Target(0)),
        once: false,
        next: true,
        hold: None,
        player: None,
        number: None,
        first: false,
        waits: None,
        combat: false,
    })));
    assert_eq!(
        got.as_deref(),
        Some("engine:delayed trigger next occurrence")
    );
}

/// CR 603.7c: a delayed trigger holding an unsupported set refuses `engine:held set`,
/// and holding `Moved(0)` without a preceding move refuses `compile:this way set`.
#[test]
fn a_held_delayed_trigger_refuses_by_name() {
    let missing = refusal(Effect::DelayedTrigger(Box::new(DelayedTrigger {
        event: end_step(),
        body: Body::default(),
        subject: None,
        once: true,
        next: false,
        hold: Some(ObjSet::Moved(0)),
        player: None,
        number: None,
        first: false,
        waits: None,
        combat: false,
    })));
    assert_eq!(missing.as_deref(), Some("compile:this way set"));
    let got = refusal(Effect::DelayedTrigger(Box::new(DelayedTrigger {
        event: end_step(),
        body: Body::default(),
        subject: None,
        once: true,
        next: false,
        hold: Some(ObjSet::Found(0)),
        player: None,
        number: None,
        first: false,
        waits: None,
        combat: false,
    })));
    assert_eq!(got.as_deref(), Some("engine:held set"));
}

/// CR 603.7c, 400.7: reading `ObjSet::Held` in a body refuses by name.
#[test]
fn a_held_set_read_refuses_by_name() {
    let got = refusal(Effect::GainLife(
        PlayerSet::One(PlayerRef::You),
        Value::Count(Box::new(ObjSet::Held)),
    ));
    assert_eq!(got.as_deref(), Some("engine:held set"));
}

/// A delayed trigger at your end step holding `set`.
fn holding(set: ObjSet) -> Effect {
    Effect::DelayedTrigger(Box::new(DelayedTrigger {
        event: end_step(),
        body: Body::default(),
        subject: None,
        once: true,
        next: true,
        hold: Some(set),
        player: None,
        number: None,
        first: false,
        waits: None,
        combat: false,
    }))
}

fn ops(effects: Vec<Effect>, trigger: bool) -> Result<Vec<u16>, String> {
    let body = Body {
        effects,
        ..Default::default()
    };
    let c = if trigger {
        gx_compile::routine::compile_trigger(&body, &Subtypes::default(), Zone::Graveyard)
    } else {
        compile(&body, &Subtypes::default())
    }?;
    Ok(c.ops.iter().map(|o| o.code()).collect())
}

fn has(ops: &[u16], x: Opcode) -> bool {
    ops.contains(&(x as u16))
}

/// CR 603.7c, 400.7, 713.8c: what the exile of target 0 makes is collected in the held set as it is made
/// (never the target's original), both cards of a melded permanent.
#[test]
fn a_held_object_an_exile_made_is_collected_by_the_exile() {
    let exile = Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Exile);
    let got = ops(vec![exile, holding(ObjSet::One(ObjRef::TargetBecame(0)))], false)
        .expect("compiles");
    let at = |x: Opcode| got.iter().position(|&c| c == x as u16).expect("op");
    assert_eq!(at(Opcode::CollectNext) + 1, at(Opcode::Exile));
    assert!(!has(&got, Opcode::SetAdd));
    assert!(has(&got, Opcode::Delay));
}

/// CR 603.7c, 400.7e: the new object the trigger's subject became is read by
/// `FOLLOW` as the creating trigger resolves; with no subject it refuses by
/// name, and the source's card after it left is found by a loop.
#[test]
fn a_held_event_destination_is_followed() {
    let held = holding(ObjSet::One(ObjRef::EventDestination));
    let got = ops(vec![held.clone()], true).expect("a trigger has a subject");
    let at = |x: Opcode| got.iter().position(|&c| c == x as u16).expect("op");
    assert!(at(Opcode::Follow) < at(Opcode::SetAdd) && at(Opcode::SetAdd) < at(Opcode::Delay));
    let got = ops(vec![held], false);
    assert_eq!(
        got.err().as_deref(),
        Some("engine:object after a move not built: operand event")
    );
    // The source's card after it left is found by a loop over its zone and kept
    // as the trigger is made (CR 400.7, 603.7c).
    let got = ops(vec![holding(ObjSet::One(ObjRef::SourceBecame))], true).expect("compiles");
    let at = |x: Opcode| got.iter().position(|&c| c == x as u16).expect("op");
    assert!(at(Opcode::SetAdd) < at(Opcode::Delay));
}

/// CR 603.7c, 400.7, 608.2c: a delayed trigger holding `ObjSet::Moved(k)` of a
/// search's put onto the battlefield copies the scalar register the put left
/// into a held set register.
#[test]
fn a_held_moved_from_search_put_reads_its_register() {
    use gx_ir::filter::{CardType, Filter};
    use gx_ir::library::{Chosen, Dest, Library};
    let search = Effect::Library(Box::new(Library::Search {
        searcher: PlayerRef::You,
        owner: PlayerRef::You,
        filter: Filter::Type(CardType::Creature),
        max: 1,
        exact: false,
        into: 0,
    }));
    let put = Effect::Library(Box::new(Library::Put {
        from: Chosen::Selected(0),
        to: Dest::Battlefield,
        tapped: false,
        controller: PlayerRef::You,
    }));
    let got = ops(vec![search, put, holding(ObjSet::Moved(1))], false)
        .expect("search put + held delayed trigger compiles");
    let at = |x: Opcode| got.iter().position(|&c| c == x as u16).expect("op");
    assert!(at(Opcode::PutOntoBattlefield) < at(Opcode::SetAdd));
    assert!(at(Opcode::SetAdd) < at(Opcode::Delay));
}
