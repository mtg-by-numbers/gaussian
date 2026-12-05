//! `gx-compile::routine::flow::row::echo`: [`Cond::EchoDue`](gx_ir::flow::Cond::EchoDue),
//! echo's intervening "if" (CR 702.30a, 603.4).
//!
//! When the upkeep begins the trigger row tests `cond::ECHO` (the engine's
//! "echo due" mark, `gx-core::act::echo`; [`row`]); putting the trigger
//! records that the question was asked. On resolution the mark is no longer
//! "due", so the routine re-tests what can still change: the source is the
//! same object, on the battlefield, under this ability's controller
//! ([`test`]: `GET rD, ctx.self, #CONTROLLER`, `EQ rD, rD, you`; a source that
//! left reads a dead register and the test fails, CR 400.7). A face with an
//! echo trigger carries the entry flag `enter::flags::ECHO` (`crate::enter::is_echo`),
//! which writes the mark as it enters and when its control changes.

use crate::filter::Refusal;
use crate::routine::{Text, player};
use gx_ir::filter::PlayerRef;
use gx_prog::filter::prop;
use gx_prog::spell::{Cond, cond};

/// The trigger row's test (CR 702.30a): `cond::ECHO`.
pub(in crate::routine) fn row() -> Cond {
    Cond {
        kind: cond::ECHO,
        ..Cond::NONE
    }
}

/// The resolution re-test (CR 603.4): 1 when the source is still on the
/// battlefield under this ability's controller, else 0 or a dead register.
pub(in crate::routine) fn test(t: &mut Text<'_>) -> Result<String, Refusal> {
    let you = player(&PlayerRef::You, t)?;
    let d = t.reg()?;
    t.lines
        .push(format!("GET r{d}, ctx.self, #{}", prop::CONTROLLER));
    t.lines.push(format!("EQ r{d}, r{d}, {you}"));
    Ok(format!("r{d}"))
}
