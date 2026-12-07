//! Seam M1-combat: `Cond::DuringStep` inside a routine `If` is refused by name
//! (CR 500.1, 603.4): M1Z-8 builds the condition only as a trigger event's
//! window (`OnEvent`, folded into the row's `cond::STEP`, `reselect_trigger.rs`),
//! never as a test a routine makes.
//! `Effect::ReselectAttack` keeps the M1Z-3 seam's refusal (`ir_seam_m1z.rs`).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::ability::Step;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::value::Value;

/// The refusal compiling `effect` alone produces, `None` when it compiles.
fn refusal(effect: Effect) -> Option<String> {
    let body = Body {
        targets: Vec::new(),
        effects: vec![effect],
        ..Default::default()
    };
    compile(&body, &Subtypes::default()).err()
}

/// `If(DuringStep(DeclareAttackers))` refuses as a condition not built.
#[test]
fn during_step_is_refused_by_name() {
    let got = refusal(Effect::If {
        cond: Cond::DuringStep(Step::DeclareAttackers),
        then: vec![Effect::Draw(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
        otherwise: Vec::new(),
    });
    assert_eq!(got.as_deref(), Some("engine:condition not built"));
}
