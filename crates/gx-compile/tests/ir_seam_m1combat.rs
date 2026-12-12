//! Seam M1-combat: `Cond::DuringStep` inside a routine `If` reads the turn's
//! step now (CR 500.1, `GET #STEP`); as a trigger event's window (`OnEvent`) it
//! folds into the row's `cond::STEP` (`reselect_trigger.rs`), and a bare one in
//! an intervening "if" stays refused by name.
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

/// `If(DuringStep(DeclareAttackers))` compiles: the body reads the turn's
/// step now (CR 500.1, `GET #STEP`) and compares it with the step's id.
#[test]
fn during_step_in_a_body_reads_the_turns_step() {
    let got = refusal(Effect::If {
        cond: Cond::DuringStep(Step::DeclareAttackers),
        then: vec![Effect::Draw(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
        otherwise: Vec::new(),
    });
    assert_eq!(got, None);
}
