//! `gx-compile::routine::flow::row::tribute`: [`Cond::TributeNotPaid`](gx_ir::flow::Cond::TributeNotPaid),
//! "if tribute wasn't paid" (CR 702.104a, 702.104b, 603.4).
//!
//! The trigger row tests `cond::TRIBUTE_UNPAID` when the event occurs
//! ([`row`]): the permanent's tribute mark (`gx-core::chosen`) says the
//! opponent chosen as it entered did not have it enter with the counters. The
//! answer is fixed once it is on the battlefield, so the routine does not
//! test it again on resolution (`cmps::retest`).

use gx_prog::spell::{Cond, cond};

/// The trigger row's test (CR 702.104b): `cond::TRIBUTE_UNPAID`.
pub(in crate::routine) fn row() -> Cond {
    Cond {
        kind: cond::TRIBUTE_UNPAID,
        ..Cond::NONE
    }
}
