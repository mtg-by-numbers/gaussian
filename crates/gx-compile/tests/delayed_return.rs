//! `Effect::ReturnAtNextEndStep` compiles onto the delayed-record machinery
//! (CR 603.7, 603.7a, 610.3): the exile it reads writes `LINK` and a `DELAY`
//! of the engine's return routine at the next end step, and a return that
//! reads anything else refuses by name. Hand-built IR.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{ObjRef, ObjSet};
use gx_prog::op::Opcode;

fn exile(o: ObjRef) -> Effect {
    Effect::Move(ObjSet::One(o), Destination::Exile)
}

fn back(set: ObjSet, under_owner: bool) -> Effect {
    Effect::ReturnAtNextEndStep { set, under_owner }
}

fn compiled(effects: Vec<Effect>) -> Result<Vec<u8>, String> {
    let body = Body {
        targets: Vec::new(),
        effects,
        ..Default::default()
    };
    compile(&body, &Subtypes::default()).map(|c| c.ops.iter().map(|o| o.opcode).collect())
}

/// CR 603.7a, 610.3: the exile, then a delayed record of what it moved.
#[test]
fn the_exile_makes_one_delayed_record() {
    let ops = compiled(vec![exile(ObjRef::Target(0)), back(ObjSet::Moved(0), true)])
        .expect("the pair compiles");
    let count = |x: Opcode| ops.iter().filter(|&&o| o == x as u8).count();
    assert_eq!(count(Opcode::Exile), 1);
    // CR 713.8c: every card the exile makes is held.
    assert_eq!(count(Opcode::CollectNext), 1);
    assert_eq!(count(Opcode::Delay), 1);
}

/// CR 603.7c, 608.2f: exiling several targets and returning them at the next
/// end step moves the whole set in one batch and makes one held delayed record.
#[test]
fn a_multi_target_exile_makes_one_held_delayed_record() {
    use gx_prog::op::{Arg, Instr};
    let body = Body {
        targets: Vec::new(),
        effects: vec![
            Effect::Move(
                ObjSet::Union(vec![
                    ObjSet::One(ObjRef::Target(0)),
                    ObjSet::One(ObjRef::Target(1)),
                ]),
                Destination::Exile,
            ),
            back(ObjSet::Moved(0), true),
        ],
        ..Default::default()
    };
    let c = compile(&body, &Subtypes::default()).expect("multi-target return compiles");
    let ops: Vec<Instr> = c.ops.iter().map(|&o| Instr::decode(o).unwrap()).collect();
    let count = |x: Opcode| ops.iter().filter(|i| i.op == x).count();
    assert_eq!(count(Opcode::MoveSet), 1);
    assert_eq!(count(Opcode::Link), 0);
    assert_eq!(count(Opcode::Delay), 1);
    let delay = ops.iter().find(|i| i.op == Opcode::Delay).unwrap();
    let Arg::Imm(key) = delay.args[2] else {
        panic!("immediate delay key");
    };
    assert_ne!(key & (1 << 15), 0, "HELD_ENGINE bit set in {key:#x}");
}

/// CR 400.7: nothing the return names is guessed: a return with no exile of
/// its own before it, one of the source, or one not under the owner refuses.
#[test]
fn a_return_of_anything_else_refuses() {
    let why = "compile:return at next end step";
    let lone = compiled(vec![back(ObjSet::Moved(0), true)]);
    assert_eq!(lone, Err(why.to_owned()));
    let this = compiled(vec![
        exile(ObjRef::Target(0)),
        back(ObjSet::One(ObjRef::Source), true),
    ]);
    assert_eq!(this, Err(why.to_owned()));
    let theirs = compiled(vec![
        exile(ObjRef::Target(0)),
        back(ObjSet::Moved(0), false),
    ]);
    assert_eq!(theirs, Err(why.to_owned()));
}

/// CR 603.7a, 603.7b, 603.7c: generic immediate delayed triggers compile onto
/// the 24 B delayed record for arbitrary step/object events, `EndOfTurn`
/// expiry, held creating targets, held moved objects, and named event targets.
#[test]
fn generic_immediate_delayed_triggers_compile() {
    use gx_ir::ability::{DelayedTrigger, Followed, Step, TriggerEvent};
    use gx_ir::effect::{Counter, Players, Target, TargetKind};
    use gx_ir::filter::{Filter, PlayerRef, PlayerSet, Zone};
    use gx_ir::value::Value;
    use gx_prog::delayed;
    use gx_prog::op::{Arg, Instr};

    let st = Subtypes::default();
    let draw = Body {
        effects: vec![Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(1))],
        ..Default::default()
    };
    let tgt = Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Any,
        players: Players::All,
    };
    let dt = |event, body, subject, hold| {
        Effect::DelayedTrigger(Box::new(DelayedTrigger {
            event,
            body,
            subject,
            once: true,
            next: true,
            hold,
            player: None,
            number: None,
            first: false,
            waits: None,
            combat: false,
        }))
    };
    let check = |targets: Vec<Target>, effects: Vec<Effect>| -> (Vec<Opcode>, u16, u8) {
        let body = Body { targets, effects, ..Default::default() };
        let c = compile(&body, &st).expect("delayed trigger compiles");
        let ops = c.ops.iter().map(|&o| Instr::decode(o).unwrap().op).collect();
        let d = c.ops.iter().map(|&o| Instr::decode(o).unwrap()).find(|i| i.op == Opcode::Delay).unwrap();
        assert_eq!(d.args[1], Arg::Imm(delayed::PROGRAM));
        let Arg::Imm(key) = d.args[2] else { panic!("immediate key") };
        (ops, key, c.targets)
    };
    let upk_you = TriggerEvent::Step { step: Step::Upkeep, players: PlayerSet::One(PlayerRef::You) };
    let end_all = TriggerEvent::Step { step: Step::End, players: PlayerSet::All };

    let (_, key, _) = check(vec![], vec![dt(upk_you.clone(), draw.clone(), None, None)]);
    assert_eq!(key, delayed::key(false, false, true));

    let sac = Body {
        effects: vec![Effect::Sacrifice { players: PlayerSet::One(PlayerRef::You), set: ObjSet::Held, one: false }],
        ..Default::default()
    };
    let (ops, key, tgts) = check(vec![tgt.clone()], vec![dt(end_all, sac, None, Some(ObjSet::One(ObjRef::Target(0))))]);
    assert!(ops.contains(&Opcode::SetAdd) && delayed::held_of(key) == Some(0) && tgts == 1);

    let ret_ctr = Body {
        effects: vec![Effect::PutWithCounter { set: ObjSet::Held, counter: Counter::PlusOne }],
        ..Default::default()
    };
    let (ops, key, tgts) = check(vec![tgt.clone()], vec![exile(ObjRef::Target(0)), dt(upk_you, ret_ctr, None, Some(ObjSet::Moved(0)))]);
    assert!(ops.contains(&Opcode::MoveSet) && delayed::held_of(key) == Some(0) && tgts == 1);

    let (ops, key, tgts) = check(vec![tgt], vec![dt(TriggerEvent::Leaves(Filter::Any), draw, Some(Followed::Target(0)), None)]);
    assert!(ops.contains(&Opcode::Link) && key == delayed::key(false, true, true) && tgts == 1);
}

/// CR 603.7a, 603.7c, 400.7, 608.2f: exiling the source itself or a zone set
/// and returning at the next end step compiles onto the delayed-record path.
#[test]
fn source_and_zone_exiles_make_next_end_step_delayed_records() {
    use gx_ir::filter::{CardType, Filter, Zone};
    use gx_prog::op::{Arg, Instr};

    let src_ops = compiled(vec![exile(ObjRef::Source), back(ObjSet::Moved(0), true)])
        .expect("source exile + next-end-step return compiles");
    let count = |ops: &[u8], x: Opcode| ops.iter().filter(|&&o| o == x as u8).count();
    assert_eq!(count(&src_ops, Opcode::Exile), 1);
    assert_eq!(count(&src_ops, Opcode::CollectNext), 1);
    assert_eq!(count(&src_ops, Opcode::Delay), 1);

    let zone = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Type(CardType::Creature),
    };
    let body = Body {
        targets: Vec::new(),
        effects: vec![
            Effect::Move(zone, Destination::Exile),
            back(ObjSet::Moved(0), true),
        ],
        ..Default::default()
    };
    let c = compile(&body, &Subtypes::default()).expect("zone exile + next-end-step return compiles");
    let ops: Vec<Instr> = c.ops.iter().map(|&o| Instr::decode(o).unwrap()).collect();
    assert_eq!(ops.iter().filter(|i| i.op == Opcode::MoveSet).count(), 1);
    assert_eq!(ops.iter().filter(|i| i.op == Opcode::Delay).count(), 1);
    let delay = ops.iter().find(|i| i.op == Opcode::Delay).unwrap();
    let Arg::Imm(key) = delay.args[2] else {
        panic!("immediate delay key");
    };
    assert_ne!(key & (1 << 15), 0, "HELD_ENGINE bit set in {key:#x}");
}
