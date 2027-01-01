//! `act` and `exec` failures as step errors (F30): one mapping for every frame.

use gx_state::journal::{Capacity, CapacityExceeded};

use super::{StepError, derive_error, is_stall};

/// An `act` failure as a step error, one mapping for every frame (F30): a
/// full staging or a view's capacity stall in phase 1 is a counted stall, any
/// other phase-1 failure is `bad` (the caller's frame error); emit, batch and
/// trigger failures keep their own mapping.
pub fn act_error(e: crate::act::ActError, bad: StepError) -> StepError {
    use crate::act::ActError;
    use crate::replace::ReplError;
    match e {
        ActError::Frame(e) => e,
        ActError::Replace(ReplError::Staging) => StepError::Stall(CapacityExceeded {
            what: Capacity::ReplStaging,
            need: 1,
            free: 0,
        }),
        ActError::Replace(ReplError::Derive(d)) if is_stall(&derive_error(d)) => derive_error(d),
        ActError::Replace(_) => bad,
        ActError::Emit { err, .. } | ActError::Batch(err) => err.into(),
        ActError::Trigger(t) => crate::trigger::step_error(t),
    }
}

/// An `exec` failure in the `Resolve` or `Activate` frame as a step error
/// (F30): a full staging, an `emit` capacity and an `act` capacity are
/// counted stalls, through the same mapping as [`act_error`]; any other
/// failure stays `Exec(pc)`, the op index. Error paths only.
pub fn exec_error(e: crate::exec::ExecError, pc: u16) -> StepError {
    use crate::exec::ExecError;
    let s = match e {
        ExecError::Staging(_) => StepError::Stall(CapacityExceeded {
            what: Capacity::ExecStaging,
            need: 1,
            free: 0,
        }),
        ExecError::Slots(_) => StepError::Stall(CapacityExceeded {
            what: Capacity::Slots,
            need: 1,
            free: 0,
        }),
        ExecError::TurnTags(_) => StepError::Stall(CapacityExceeded {
            what: Capacity::TurnTags,
            need: 1,
            free: 0,
        }),
        ExecError::Number(_) => StepError::Stall(CapacityExceeded {
            what: Capacity::ChosenNumber,
            need: 1,
            free: 0,
        }),
        ExecError::Emit { err, .. } => err.into(),
        ExecError::Act { err, .. } => act_error(err, StepError::Exec(pc)),
        _ => return StepError::Exec(pc),
    };
    if is_stall(&s) { s } else { StepError::Exec(pc) }
}

/// A decision's list size as `Decision.count`: a counted stall past
/// `choose::name::NAME_MAX`, since `u16::MAX` means no list (`legal::set_tag`).
pub fn list_count(n: u32) -> Result<u16, StepError> {
    u16::try_from(n)
        .ok()
        .filter(|&c| c < u16::MAX)
        .ok_or(StepError::Stall(CapacityExceeded {
            what: Capacity::ListSize,
            need: n,
            free: u32::from(u16::MAX) - 1,
        }))
}
