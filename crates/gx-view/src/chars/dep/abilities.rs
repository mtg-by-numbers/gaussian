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
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) ("Dependency order").

use super::{Entry, trial};
use crate::ce::part::{Op, layer};
use crate::ce::{self, NO_RECORD};
use crate::chars::{Walk, ch_flag};
use crate::derive::{self, DeriveError};

/// Whether layer-6 entry `y` is a provider of layer-6 entry `x` (CR 613.8a):
/// `y` is a live `RemoveAll`, `x` is a live unstarted static of the same CDA
/// class from a different effect, `x`'s source slot is in `y`'s members, and
/// applying `y` to a scratch copy of `x`'s source sets `LOST_ALL`.
pub(super) fn provides(w: &Walk<'_, '_>, y: &Entry, x: &Entry) -> Result<bool, DeriveError> {
    let (Some(py), Some(_)) = (y.part, x.part) else {
        return Ok(false);
    };
    if y.ce.layer != layer::L6
        || x.ce.layer != layer::L6
        || py.op != Op::RemoveAll
        || x.ce.record != NO_RECORD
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
