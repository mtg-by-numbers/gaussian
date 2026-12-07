//! `gx-compile::routine::flow::row::renowned`: [`Cond::Renowned`](gx_ir::flow::Cond::Renowned),
//! renown's intervening "if it isn't renowned" (CR 702.112a, 702.112b, 603.4).
//!
//! The trigger row tests `cond::RENOWNED` against 0 or 1 when the event occurs
//! ([`row`]): the source's designation on its `facts` word. The resolution
//! re-test ([`test`]) reads the same designation through `GET #RENOWNED`, held
//! for a source that has left (CR 608.2h), so a second hit that is already on
//! the stack when the first resolves does nothing (CR 702.112c).

use crate::routine::Text;
use gx_prog::filter::{cmp, prop};
use gx_prog::spell::{Cond, cond};

/// The trigger row's test (CR 603.4): the designation is `renowned` (1) or not (0).
pub(in crate::routine) fn row(renowned: bool) -> Cond {
    Cond {
        kind: cond::RENOWNED,
        cmp: cmp::EQ,
        value: i16::from(renowned),
        ..Cond::NONE
    }
}

/// The resolution re-test (CR 603.4): 1 when the source is renowned, else 0.
pub(in crate::routine) fn test(t: &mut Text<'_>) -> Result<String, crate::filter::Refusal> {
    let d = t.reg()?;
    t.lines
        .push(format!("GET r{d}, ctx.self, #{}", prop::RENOWNED));
    t.lines.push(format!("NE r{d}, r{d}, #0"));
    Ok(format!("r{d}"))
}
