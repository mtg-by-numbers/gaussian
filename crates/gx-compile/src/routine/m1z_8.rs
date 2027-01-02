//! `gx-compile::routine::m1z_8`: `Effect::ReselectAttack` (CR 508.7).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `ReselectAttack(o, may)` | `RESELECT o, #0`, with `#1024` if they may leave it | 508.7a to 508.7e |
//!
//! The one instruction asks the routine's controller which player, planeswalker
//! or battle the attacking creature `o` names attacks now, and rewrites its
//! attack target (`gx-core`'s `exec::reselect`); `o` is an operand the
//! `Resolve` frame has already rechecked, and a creature that is no longer
//! attacking is left alone (CR 608.2b).

use super::guards::resolve_obj;
use super::{Compiled, Refusal, Text};
use gx_ir::filter::ObjRef;

/// The routine of `Effect::ReselectAttack(o, may)`: `RESELECT o`.
pub(super) fn line(
    o: ObjRef,
    may: bool,
    _c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let creature = resolve_obj(o, t)?;
    let may = u16::from(may) << 10;
    t.lines.push(format!("RESELECT {creature}, #{may}"));
    Ok(())
}
