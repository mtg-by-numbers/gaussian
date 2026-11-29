//! Every capacity stall is counted (D6, D9; 04-control-stack.md "Failure
//! modes"; REVIEW-main-c078104 F30): a view's pool running out and a full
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
