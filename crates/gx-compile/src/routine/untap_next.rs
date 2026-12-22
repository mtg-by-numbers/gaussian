//! `gx-compile::routine::untap_next`: "doesn't untap during its controller's
//! next untap step" and "during your next untap step" (CR 502.3, 611.2a, 109.5).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Effect::SkipNextUntap(One(o))`, `o` the source or a target | `DESIGNATE o, #OBJ_SKIP_UNTAP, #0` | 502.3, 611.2a |
//! | `Effect::SkipYourNextUntap(One(o))` | `DESIGNATE o, #OBJ_SKIP_YOUR_UNTAP, ctx.controller` | 109.5, 502.3 |
//! | any other set | refused `engine:untap next set` | |
//!
//! The engine keeps a one-shot controller-following "skip untapping it" bit on
//! the permanent (`gx-core::exec::status`, stored as `SKIP_UNTAP_BIT` in
//! `EXERT_LINK`): whichever player controls the permanent at their next untap
//! step leaves it tapped and consumes the bit (CR 502.3, 611.2a). "Your" is
//! the ability's controller instead: that seat's bit of the same record, used
//! up by that seat's next untap step whoever controls the permanent. A gone or
//! phased-out object is left unmarked (CR 608.2b, 702.26b).

use super::{Refusal, Text, resolve_obj};
use gx_ir::filter::{ObjRef, ObjSet};

/// The `DESIGNATE` object id of the controller-following "skip the next untap"
/// mark: `gx-core::control::combat::require::OBJ_SKIP_UNTAP` (CR 502.3,
/// 611.2a), held equal by `gx-scenario`'s `skip_untap_id_is_the_engine_one`
/// test.
pub const OBJ_SKIP_UNTAP: u8 = 17;

/// The `DESIGNATE` object id of the "skip your next untap" mark, its value the
/// player: `gx-core::control::combat::require::OBJ_SKIP_YOUR_UNTAP` (CR 109.5,
/// 502.3), held equal by the same test.
pub const OBJ_SKIP_YOUR_UNTAP: u8 = 24;

/// Compiles `Effect::SkipNextUntap(s)`, or with `your`
/// `Effect::SkipYourNextUntap(s)`.
pub(super) fn line(s: &ObjSet, your: bool, t: &mut Text<'_>) -> Result<(), Refusal> {
    let ObjSet::One(o @ (ObjRef::Source | ObjRef::Target(_))) = s else {
        return Err("engine:untap next set".into());
    };
    let o = resolve_obj(*o, t)?;
    // Scoped wrong compile (CR 502.3): the mark names no seat's untap step.
    if crate::toggle::on("untap-next-unmarked") {
        return Ok(());
    }
    // Scoped wrong compile (CR 109.5): "your" is read as "its controller's".
    t.lines.push(
        if your && !crate::toggle::on("your-untap-its-controllers") {
            format!("DESIGNATE {o}, #{OBJ_SKIP_YOUR_UNTAP}, ctx.controller")
        } else {
            format!("DESIGNATE {o}, #{OBJ_SKIP_UNTAP}, #0")
        },
    );
    Ok(())
}
