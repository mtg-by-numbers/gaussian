//! Layer 6 dependency provider (CR 613.8a, 613.6, 613.1f): a layer-6 static
//! entry `x` (not yet started in an earlier layer) depends on a layer-6
//! `RemoveAll` entry `y` of the same CDA class when `y` reaches `x`'s source
//! slot and trial-applying `y` to a copy of that source sets `LOST_ALL`,
//! removing the ability `x` comes from.
//!
//! `RemoveKeywords` is never a provider because [`Program`](crate::ce::part::Program)
//! carries no link from a static ability to a keyword bit (a static keyword
//! ability such as flying grants no layer-6 static effect of its own).
//!
//! A static that says its objects can't have a keyword waits for every effect that gives it (CR
//! 113.11): it comes last by its timestamp, and stays last when such an effect waits for another.
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) ("Dependency order").

use super::{Entry, trial};
use crate::ce;
use crate::ce::part::{Op, Part, layer};
use crate::chars::{Walk, ch_flag};
use crate::derive::{self, DeriveError};

/// Whether layer-6 entry `y` is a provider of layer-6 entry `x` (CR 613.8a):
/// `y` is a live `RemoveAll`, `x` is a live unstarted static of the same CDA
/// class from a different effect, `x`'s source slot is in `y`'s members, and
/// applying `y` to a scratch copy of `x`'s source sets `LOST_ALL`.
pub(super) fn provides(w: &Walk<'_, '_>, y: &Entry, x: &Entry) -> Result<bool, DeriveError> {
    let (Some(py), Some(px)) = (y.part, x.part) else {
        return Ok(false);
    };
    if ce::bars(&px) && gives_barred(w, (y, &py), (x, &px)) {
        return Ok(true);
    }
    if y.ce.layer != layer::L6
        || x.ce.layer != layer::L6
        || py.op != Op::RemoveAll
        || !ce::builtin::from_ability(&x.ce)
        || y.ce.effect == x.ce.effect
        || (y.ce.flags & ce::flag::CDA) != (x.ce.flags & ce::flag::CDA)
        || derive::has(w.started, x.ce.effect as usize)
        || !w.live(&y.ce)
        || !w.live(&x.ce)
    {
        return Ok(false);
    }
    let src = x.ce.src as u16 as usize;
    let Some(before) = w.walk.get(src) else {
        return Ok(false);
    };
    if !trial::member_in(w, y, before, src) {
        return Ok(false);
    }
    let after = trial::apply_slot(w, y, before)?;
    Ok(after.flags & ch_flag::LOST_ALL != 0)
}

/// Whether `y` gives a keyword that the objects of `x` can't have or gain (CR 113.11).
fn gives_barred(w: &Walk<'_, '_>, (y, py): (&Entry, &Part), (x, px): (&Entry, &Part)) -> bool {
    py.op == Op::AddKeywords
        && gx_prog::cant_have::code(py.arg) & gx_prog::cant_have::code(px.arg) != 0
        && y.ce.effect != x.ce.effect
        && (y.ce.flags | x.ce.flags) & ce::flag::CDA == 0
        && w.live(&y.ce)
        && w.live(&x.ce)
}
