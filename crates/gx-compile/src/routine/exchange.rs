//! `gx-compile::routine::exchange`: an exchange of control of two permanents (CR 701.12b).
//!
//! | IR | Lines |
//! |---|---|
//! | `Effect::ExchangeControl(a, b)` | `EXCHANGE_CONTROL a, b`, which does nothing unless both are on the battlefield under different players (CR 701.12a) |
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Text;
use crate::filter::Refusal;
use gx_ir::filter::ObjRef;

/// Compiles the exchange of the two objects of `pair`.
pub(super) fn line((a, b): (ObjRef, ObjRef), t: &mut Text<'_>) -> Result<(), Refusal> {
    let first = super::guards::resolve_obj(a, t)?;
    let second = super::guards::resolve_obj(b, t)?;
    // Wrong compile (CR 701.12b): nothing is exchanged.
    if crate::toggle::on("exchange-control-dropped") {
        return Ok(());
    }
    t.lines.push(format!("EXCHANGE_CONTROL {first}, {second}"));
    Ok(())
}
