//! A divided damage's routine (`gx_compile::routine::damage::share`): each
//! damage reads its own target's share through `TARGET_SHARE` (CR 601.2d,
//! 120.2), one op per `Value::Share`, naming that target.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::effect::{Body, Effect, Players, Recipient, Target, TargetForm, TargetKind};
use gx_ir::filter::Filter;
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
