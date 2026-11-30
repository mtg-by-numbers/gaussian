//! `gx-compile::discard`: discarding as a trigger event (CR 701.9, 603.2) as the face's trigger rows.
//!
//! A stub: [`row`] refuses `engine:discard event` until the discard family fills this file (the lowering lowers none yet, so no card reaches it).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::Refusal;
use gx_ir::discard::Discard;
use gx_ir::filter::Filter;
use gx_prog::spell::On;

/// The program event, the player relation (`gx_prog::spell::seat`) and the
/// filter on the event's object of a discard event `x`; refused for now.
pub fn row(x: &Discard) -> Result<(On, u8, &Filter), Refusal> {
    let _ = x;
    Err("engine:discard event".into())
}
