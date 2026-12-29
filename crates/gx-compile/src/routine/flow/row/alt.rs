//! `gx-compile::routine::flow::row::alt`: [`Cond::AltCostPaid`](gx_ir::flow::Cond::AltCostPaid),
//! "if its evoke cost was paid" (CR 702.74a, 118.9, 603.4).
//!
//! The trigger row tests `cond::ALT_PAID` when the event occurs ([`row`]):
//! the source's `facts` word names the alternative cost its spell was cast
//! for (`gx-core::control::cast::origin::designate_alt`), carried to the
//! permanent it became. The resolution re-test ([`test`]) reads the same word
//! through `GET #ALT_PAID`, held for a source that has left (CR 608.2h).

use crate::casting::alt_code;
use crate::filter::Refusal;
use crate::routine::Text;
use gx_ir::casting::AltCost;
use gx_prog::filter::prop;
use gx_prog::spell::{Cond, cond};

/// The trigger row's test (CR 603.4): `cond::ALT_PAID`.
pub(in crate::routine) fn row(k: AltCost) -> Cond {
    Cond {
        kind: cond::ALT_PAID,
        value: i16::from(alt_code(k)),
        ..Cond::NONE
    }
}

/// The resolution re-test (CR 603.4): 1 when the source's spell was cast for
/// that alternative cost, else 0.
pub(in crate::routine) fn test(k: AltCost, t: &mut Text<'_>) -> Result<String, Refusal> {
    of("ctx.self", k, t)
}

/// The same of the object `o` is: a permanent keeps how its spell was cast (CR 400.7d), and a copy
/// of it, which was not cast, has none.
pub(in crate::routine) fn of(o: &str, k: AltCost, t: &mut Text<'_>) -> Result<String, Refusal> {
    let d = t.reg()?;
    t.lines.push(format!("GET r{d}, {o}, #{}", prop::ALT_PAID));
    t.lines.push(format!("EQ r{d}, r{d}, #{}", alt_code(k)));
    Ok(format!("r{d}"))
}
