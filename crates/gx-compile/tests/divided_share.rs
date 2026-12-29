//! A divided damage's routine (`gx_compile::routine::damage::share`): each
//! damage reads its own target's share through `TARGET_SHARE` (CR 601.2d,
//! 120.2), one op per `Value::Share`, naming that target. The shares of one
//! word are one batch (CR 608.2c) and share one register; up to 7 targets
//! compile, the eighth leaves no register.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::effect::{Body, Counter, Effect, Players, Recipient, Target, TargetForm, TargetKind};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::op::{Instr, Opcode};

fn target() -> Target {
    Target {
        kind: TargetKind::Any,
        filter: Filter::Any,
        players: Players::All,
    }
}

fn damage(i: u8) -> Effect {
    Effect::Damage {
        to: Recipient::Target(i),
        amount: Value::Share(i),
    }
}

#[test]
fn each_damage_reads_its_targets_share() {
    let b = Body {
        targets: vec![target(), target()],
        effects: vec![damage(0), damage(1)],
        divided: Some(TargetForm::Divided {
            spec: target(),
            up_to: Value::Fixed(2),
            total: Value::Fixed(3),
        }),
        ..Default::default()
    };
    let c = compile(&b, &Subtypes::default()).expect("compiles");
    let reads: Vec<String> = c
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("a valid op"))
        .filter(|i| i.op == Opcode::TargetShare)
        .map(|i| format!("{:?}", i.args[1]))
        .collect();
    assert_eq!(reads.len(), 2, "one share read per target");
    assert_ne!(reads[0], reads[1], "each names its own target");
}

fn divided(n: u8) -> Body {
    Body {
        targets: (0..n).map(|_| target()).collect(),
        effects: (0..n).map(damage).collect(),
        divided: Some(TargetForm::Divided {
            spec: target(),
            up_to: Value::Fixed(i32::from(n)),
            total: Value::Fixed(i32::from(n)),
        }),
        ..Default::default()
    }
}

#[test]
fn two_to_seven_targets_are_one_batch_and_one_share_register() {
    for n in 2..=7u8 {
        let c = compile(&divided(n), &Subtypes::default()).unwrap_or_else(|e| panic!("{n}: {e:?}"));
        let ops: Vec<_> = c
            .ops
            .iter()
            .map(|o| Instr::decode(*o).expect("a valid op"))
            .collect();
        let count = |op: Opcode| ops.iter().filter(|i| i.op == op).count();
        assert_eq!(count(Opcode::BatchOpen), 1, "{n} targets: one batch");
        assert_eq!(count(Opcode::BatchClose), 1, "{n} targets: one batch");
        assert_eq!(count(Opcode::TargetShare), usize::from(n));
        assert_eq!(count(Opcode::DealDamage), usize::from(n));
        let regs: std::collections::BTreeSet<String> = ops
            .iter()
            .filter(|i| i.op == Opcode::TargetShare)
            .map(|i| format!("{:?}", i.args[0]))
            .collect();
        assert_eq!(regs.len(), 1, "{n} targets: one share register");
    }
}

#[test]
fn eight_targets_leave_no_register() {
    let err = compile(&divided(8), &Subtypes::default()).expect_err("refused");
    assert!(format!("{err:?}").contains("eight targets hold every register"), "{err:?}");
}

/// CR 601.2d, 122.1, 608.2f: divided counters compile as one batch with one
/// share register for 2..=7 targets, followed by any trailing non-share effect.
#[test]
fn divided_counters_compile_as_one_batch_with_trailing_effect() {
    for n in 2..=7u8 {
        let mut effects: Vec<Effect> = (0..n)
            .map(|i| Effect::AddCounters { on: ObjSet::One(ObjRef::Target(i)), counter: Counter::PlusOne, count: Value::Share(i) })
            .collect();
        effects.push(Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(2)));
        let b = Body {
            targets: (0..n).map(|_| target()).collect(),
            effects,
            divided: Some(TargetForm::Divided { spec: target(), up_to: Value::Fixed(i32::from(n)), total: Value::Fixed(i32::from(n)) }),
            ..Default::default()
        };
        let c = compile(&b, &Subtypes::default()).unwrap_or_else(|e| panic!("{n}: {e:?}"));
        let ops: Vec<_> = c.ops.iter().map(|o| Instr::decode(*o).expect("op")).collect();
        let count = |op: Opcode| ops.iter().filter(|i| i.op == op).count();
        assert_eq!((count(Opcode::BatchOpen), count(Opcode::BatchClose)), (1, 1));
        assert_eq!((count(Opcode::TargetShare), count(Opcode::AddCounters), count(Opcode::GainLife)), (usize::from(n), usize::from(n), 1));
        let regs: std::collections::BTreeSet<_> = ops.iter().filter(|i| i.op == Opcode::TargetShare).map(|i| format!("{:?}", i.args[0])).collect();
        assert_eq!(regs.len(), 1, "{n} targets: one share register");
    }
}
