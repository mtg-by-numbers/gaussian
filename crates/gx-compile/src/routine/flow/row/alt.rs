//! `gx-compile::routine::flow::row::alt`: [`Cond::AltCostPaid`](gx_ir::flow::Cond::AltCostPaid),
//! "if its evoke cost was paid" (CR 702.74a, 118.9, 603.4).
//!
//! The trigger row tests `cond::ALT_PAID` when the event occurs ([`row`]):
//! the source's `facts` word names the alternative cost its spell was cast
//! for (`gx-core::control::cast::origin::designate_alt`), carried to the
//! permanent it became. The resolution re-test ([`test`]) reads the same word
//! through `GET #ALT_PAID`, held for a source that has left (CR 608.2h).

use crate::filter::Refusal;
use crate::routine::Text;
use gx_prog::filter::prop;
use gx_prog::spell::{Cond, cond};

/// The trigger row's test (CR 603.4): `cond::ALT_PAID`.
pub(in crate::routine) fn row() -> Cond {
    Cond {
        kind: cond::ALT_PAID,
        ..Cond::NONE
    }
}

/// The resolution re-test (CR 603.4): 1 when the source's spell was cast for
/// its alternative cost, else 0.
pub(in crate::routine) fn test(t: &mut Text<'_>) -> Result<String, Refusal> {
    let d = t.reg()?;
    t.lines
        .push(format!("GET r{d}, ctx.self, #{}", prop::ALT_PAID));
    t.lines.push(format!("NE r{d}, r{d}, #0"));
    Ok(format!("r{d}"))
}
