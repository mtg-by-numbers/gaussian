//! `KeywordAct::ExtraTurn` and `Monstrosity` compile to their routines
//! (CR 500.7, 701.37a). Invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::{Body, Effect, KeywordAct};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, Zone};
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

/// Red on origin/main: the variant does not exist.
#[test]
fn a_phase_out_of_the_source_is_one_op() {
    let text = compile(KeywordAct::PhaseOut(ObjSet::One(ObjRef::Source))).expect("compiles");
    assert_eq!(count(&text, "PHASE_OUT ctx.self"), 1, "{text}");
}

#[test]
fn a_set_phases_out_inside_one_batch() {
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Any,
    };
    let text = compile(KeywordAct::PhaseOut(set)).expect("compiles");
    let at = |p: &str| text.lines().position(|l| l.starts_with(p)).unwrap_or(usize::MAX);
    assert!(at("BATCH_OPEN") < at("FOR_EACH_OBJ"), "{text}");
    assert!(at("FOR_EACH_OBJ") < at("PHASE_OUT r"), "{text}");
    assert!(at("PHASE_OUT r") < at("BATCH_CLOSE"), "{text}");
}

#[test]
fn becomes_monstrous_trigger_compiles_and_refuses_x() {
    let ev = TriggerEvent::BecomesMonstrous(Filter::SameObject(ObjRef::Source));
    let ok = Body {
        effects: vec![Effect::Draw(gx_ir::filter::PlayerSet::One(PlayerRef::You), Value::Fixed(1))],
        ..Default::default()
    };
    let row = layout::trigger_row(&ev, &ok, &Subtypes::default()).expect("compiles");
    assert_eq!(row.on, gx_prog::spell::On::BecomesMonstrous);
    let with_x = Body {
        effects: vec![Effect::Draw(gx_ir::filter::PlayerSet::One(PlayerRef::You), Value::X)],
        ..Default::default()
    };
    assert_eq!(
        layout::trigger_row(&ev, &with_x, &Subtypes::default()).err(),
        Some("compile:X in a trigger".to_owned())
    );
}

#[test]
fn skip_next_compiles_for_controller_event_subject_and_stacking() {
    let text = compile(KeywordAct::SkipNext {
        player: PlayerRef::You,
        part: 4,
    })
    .expect("compiles");
    assert_eq!(count(&text, "SKIP_NEXT ctx.controller, #4"), 1, "{text}");

    let ev_text = compile(KeywordAct::SkipNext {
        player: PlayerRef::EventSubject,
        part: 0,
    })
    .expect("compiles");
    assert_eq!(count(&ev_text, "SKIP_NEXT ctx.event_a, #0"), 1, "{ev_text}");

    assert_eq!(
        compile(KeywordAct::SkipNext {
            player: PlayerRef::You,
            part: 5,
        })
        .err(),
        Some("compile:skip part".to_owned())
    );
}

#[test]
fn flip_won_by_emits_flip_for_the_named_seat() {
    use gx_ir::flow::Cond;
    let ev = TriggerEvent::Cast {
        players: gx_ir::filter::PlayerSet::All,
        spells: Filter::Any,
    };
    let b = Body {
        effects: vec![Effect::If {
            cond: Cond::Not(Box::new(Cond::FlipWonBy(PlayerRef::EventSubject))),
            then: vec![Effect::LoseLife(
                gx_ir::filter::PlayerSet::One(PlayerRef::You),
                Value::Fixed(1),
            )],
            otherwise: vec![],
        }],
        ..Default::default()
    };
    let row = layout::trigger_row(&ev, &b, &Subtypes::default()).expect("compiles");
    let mut text = String::new();
    disassemble(&row.ops, &mut text).expect("disassembles");
    assert_eq!(count(&text, "FLIP r"), 1, "{text}");
    assert!(text.contains(", ctx.event_a"), "{text}");
}

#[test]
fn skip_this_turn_compiles_to_step_skip_shield() {
    let text = compile(KeywordAct::SkipThisTurn {
        player: PlayerRef::You,
        part: 2,
    })
    .expect("compiles");
    assert_eq!(count(&text, "SHIELD ctx.controller, #3, #148"), 1, "{text}");

    assert_eq!(
        compile(KeywordAct::SkipThisTurn {
            player: PlayerRef::You,
            part: 3,
        })
        .err(),
        Some("compile:skip part".to_owned())
    );
}

/// Compiles the acts of one ability, in order.
fn compile_all(acts: Vec<KeywordAct>) -> Result<String, String> {
    let ev = TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Battlefield,
        objects: Filter::Any,
    };
    let b = Body {
        effects: acts.into_iter().map(|a| Effect::KeywordAct(Box::new(a))).collect(),
        ..Default::default()
    };
    let row = layout::trigger_row(&ev, &b, &Subtypes::default())?;
    let mut text = String::new();
    disassemble(&row.ops, &mut text).expect("the routine disassembles");
    Ok(text)
}

/// CR 725.1, 725.2: nothing of the ability is done after the turn or the phase has ended.
#[test]
fn the_end_of_the_turn_is_the_last_instruction_or_refuses() {
    for (act, op) in [
        (KeywordAct::EndTurn, "END_TURN"),
        (KeywordAct::EndCombat, "END_COMBAT"),
    ] {
        let extra = KeywordAct::ExtraTurn(PlayerRef::You);
        let text = compile_all(vec![extra.clone(), act.clone()]).expect("compiles");
        let ops: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        let at = ops.iter().position(|l| l.starts_with(op)).expect("ends");
        assert!(ops[at + 1..].iter().all(|l| l.starts_with("RET")), "{text}");
        assert_eq!(
            compile_all(vec![act, extra]).err(),
            Some("compile:instruction after the end of the turn".to_owned())
        );
    }
}

/// CR 708.8, 701.3d, 509.1h: an action done to permanents, once for each object of a set in one
/// batch; a set of cards in another zone refuses, since the engine would do nothing to them.
#[test]
fn an_action_done_to_permanents_is_one_op_each_and_refuses_another_zone() {
    let set = |zone| ObjSet::Zone {
        zone,
        players: None,
        filter: Filter::Any,
    };
    type Act = fn(ObjSet) -> KeywordAct;
    let acts: [(Act, &str); 3] = [
        (KeywordAct::TurnFaceUp, "TURN_FACE_UP"),
        (KeywordAct::Unattach, "UNATTACH"),
        (KeywordAct::BecomeBlocked, "BECOME_BLOCKED"),
    ];
    for (act, op) in acts {
        let one = compile(act(ObjSet::One(ObjRef::Source))).expect("compiles");
        assert_eq!(count(&one, &format!("{op} ctx.self")), 1, "{one}");
        let each = compile(act(set(Zone::Battlefield))).expect("compiles");
        let at = |p: &str| each.lines().position(|l| l.starts_with(p)).unwrap_or(usize::MAX);
        assert!(at("BATCH_OPEN") < at(op) && at(op) < at("BATCH_CLOSE"), "{each}");
        assert_eq!(
            compile(act(set(Zone::Exile))).err(),
            Some(format!("compile:{op} outside the battlefield"))
        );
    }
}
