//! Compiling "untap them" after an effect on a set (sb-run7; CR 608.2c,
//! 701.26b): a pump of the creatures a target player controls, then an untap
//! of that same set. The bodies are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, Compiled};
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Body, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjSet, Relation, Zone};
use gx_prog::op::{Instr, Opcode};

fn creatures_of_target() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::TargetPlayer(0)),
        ]),
    }
}

fn compile(effects: Vec<Effect>) -> Result<Compiled, String> {
    routine::compile(
        &Body {
            targets: vec![Target {
                kind: TargetKind::Player,
                filter: Filter::Any,
                players: Players::All,
            }],
            effects,
            ..Default::default()
        },
        &Subtypes::default(),
    )
}

fn ops(c: &Compiled) -> Vec<Opcode> {
    c.ops
        .iter()
        .map(|o| Instr::decode(*o).expect("a compiled op decodes").op)
        .collect()
}

/// The pump and the untap both compile, the untap after the pump.
#[test]
fn pump_then_untap_of_the_same_set_compiles() {
    let pump = Effect::Continuous(Continuous {
        duration: Duration::EndOfTurn,
        changes: vec![Change::Pump {
            power: gx_ir::change::Amount::Fixed(2),
            toughness: gx_ir::change::Amount::Fixed(2),
        }],
        on: Recipient::Objects(creatures_of_target()),
    });
    let c = compile(vec![pump, Effect::Untap(creatures_of_target())])
        .expect("a pump then an untap of the target's creatures compiles");
    let o = ops(&c);
    assert!(!o.is_empty(), "the body compiles to ops: {o:?}");
    let untap = Effect::Untap(creatures_of_target());
    let alone = compile(vec![untap]).expect("the untap alone compiles");
    assert!(
        ops(&alone).len() < o.len(),
        "the pump adds ops: {:?} then {o:?}",
        ops(&alone)
    );
}

fn arm(then: Vec<Effect>) -> Effect {
    Effect::If {
        cond: gx_ir::flow::Cond::Compare(
            gx_ir::value::Value::Fixed(1),
            gx_ir::value::Cmp::Ge,
            gx_ir::value::Value::Fixed(1),
        ),
        then,
        otherwise: Vec::new(),
    }
}

/// "If ..., tap all creatures target player controls. Those creatures don't untap": the group of a
/// step in an arm is gathered once, before the tap, and the later step of the arm walks it (CR
/// 608.2c, 611.2c).
#[test]
fn a_group_tapped_in_an_arm_is_walked_by_the_next_step() {
    let c = compile(vec![arm(vec![
        Effect::Tap(creatures_of_target()),
        Effect::SkipNextUntap(ObjSet::Affected(0)),
    ])])
    .expect("compiles");
    let o = ops(&c);
    let n = |x: Opcode| o.iter().filter(|y| **y == x).count();
    assert_eq!((n(Opcode::ForEachObj), n(Opcode::ForEachIn)), (1, 2), "{o:?}");
}

/// Two steps of the arm act on a set: the read does not say which.
#[test]
fn a_group_after_two_acts_in_an_arm_refuses() {
    let steps = vec![
        Effect::Tap(creatures_of_target()),
        Effect::Untap(creatures_of_target()),
        Effect::SkipNextUntap(ObjSet::Affected(0)),
    ];
    assert!(compile(vec![arm(steps)]).is_err());
}
