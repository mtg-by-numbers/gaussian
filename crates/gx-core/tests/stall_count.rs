//! Every capacity stall is counted (D6, D9; 04-control-stack.md "Failure
//! modes"): a view's pool running out and a full
//! replacement staging map to a stall `is_stall` recognises, never to
//! `Derive` or `BadFrame`, so `step` and `apply` count them in `env.stalls`.

gx_alloc::install!();

use gx_core::act::ActError;
use gx_core::control::{StepError, act_error, derive_error, is_stall};
use gx_core::replace::ReplError;
use gx_view::derive::{DeriveError, ViewId};

#[test]
fn view_and_staging_capacity_are_stalls() {
    assert!(is_stall(&derive_error(DeriveError::Capacity(
        ViewId::Chars
    ))));
    assert_eq!(derive_error(DeriveError::Mismatch), StepError::Derive);
    let bad = StepError::BadFrame(8);
    assert!(is_stall(&act_error(
        ActError::Replace(ReplError::Staging),
        bad
    )));
    let view = ReplError::Derive(DeriveError::Capacity(ViewId::Ce));
    assert!(is_stall(&act_error(ActError::Replace(view), bad)));
    assert_eq!(
        act_error(ActError::Replace(ReplError::NotCandidate(1)), bad),
        bad
    );
    let trig = gx_core::trigger::TrigError::Derive(DeriveError::Capacity(ViewId::TrigIndex));
    assert!(is_stall(&gx_core::trigger::step_error(trig)));
}

/// F30 leftover: an `exec` capacity failure in the `Resolve` or `Activate`
/// frame (a full staging, an `emit` or an `act` capacity) is a counted
/// stall; any other `exec` failure stays `Exec(pc)`.
#[test]
fn exec_capacity_is_a_stall() {
    use gx_core::control::exec_error;
    use gx_core::exec::ExecError;
    use gx_state::event::EmitError;
    use gx_state::journal::{Capacity, CapacityExceeded};
    let cap = CapacityExceeded {
        what: Capacity::Undo,
        need: 9,
        free: 1,
    };
    assert!(is_stall(&exec_error(ExecError::Staging(3), 3)));
    // A full object table is the `slots` buffer, not the op staging.
    assert_eq!(
        exec_error(ExecError::Slots(3), 3),
        StepError::Stall(CapacityExceeded {
            what: Capacity::Slots,
            need: 1,
            free: 0,
        })
    );
    // A number no set register could keep has a name of its own.
    assert!(matches!(
        exec_error(ExecError::Number(3), 3),
        StepError::Stall(CapacityExceeded { what: Capacity::ChosenNumber, .. })
    ));
    let emit = ExecError::Emit {
        pc: 4,
        row: 0,
        err: EmitError::Capacity(cap),
    };
    assert_eq!(exec_error(emit, 4), StepError::Stall(cap));
    let act = ExecError::Act {
        pc: 5,
        err: ActError::Replace(ReplError::Staging),
    };
    assert!(is_stall(&exec_error(act, 5)));
    assert_eq!(exec_error(ExecError::Budget, 6), StepError::Exec(6));
    assert_eq!(
        exec_error(ExecError::DivideByZero(7), 7),
        StepError::Exec(7)
    );
}
