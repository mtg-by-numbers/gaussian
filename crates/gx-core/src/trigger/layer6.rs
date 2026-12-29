//! `gx-core::trigger::layer6`: granted valued keywords, read by tracing the
//! real layer-6 walk (CR 613.1f, 613.6, 613.7, 613.8a, 702.21a, 702.164a).
//!
//! Ward and toxic are stored nowhere in `ChEntry` (48 of 48 bytes): the
//! printed value is layer 0 and every grant is a layer-6 `ce` entry. Reading
//! them means asking what the walk held when each entry applied, which is
//! exactly what [`chars::layer6_trace`] reports, so this module runs no
//! replay of its own: no strip set, no filter re-test against the final entry,
//! no scan per remove-all. Ward starts from the printed or cloaked code and
//! toxic from the printed value; `RemoveAll` and `RemoveKeywords` naming the
//! keyword clear it, an `AddKeywords` grant adds its code or value.
//!
//! A full ward list is a counted capacity stall, never a dropped trigger
//! (#1578). Design: [06-layers.md](../../../../docs/hld/06-layers.md).

use gx_state::store::d06_layers::ChEntry;
use gx_view::ce::part::{Op, Program};
use gx_view::chars::{self, kw};
use gx_view::derive::{Buffer, Source, Work};

use super::keyword::initial_ward;
use super::{TrigError, step_error};
use crate::control::StepError;

/// Ward codes one target can carry: more is a counted stall, not a drop.
pub(crate) const SOURCES: usize = 16;

/// The layer-6 trace as a step error: a capacity stall stays a counted stall.
fn traced(e: gx_view::derive::DeriveError) -> StepError {
    step_error(TrigError::Derive(e))
}

/// Every ward ability code `si` has (CR 702.21a): the printed or cloaked code
/// before layer 6, then each layer-6 grant that reaches `si`, in the order the
/// walk applies them; a `RemoveAll` or a `RemoveKeywords` naming ward clears
/// the list, and a later grant applies after it (613.6, 613.7, 613.8a).
///
/// More than [`SOURCES`] codes is `TrigError::Full`, a counted stall.
pub(crate) fn ward_codes<G, D, P, W>(
    g: &G,
    d: &mut D,
    p: &P,
    w: &mut W,
    si: usize,
    e: &ChEntry,
) -> Result<([u16; SOURCES], usize), StepError>
where
    G: Source + ?Sized,
    D: Buffer + ?Sized,
    P: Program,
    W: Work + ?Sized,
{
    let mut wards = [0u16; SOURCES];
    let mut n = 0usize;
    if let Some(ab) = initial_ward(p, e)? {
        wards[0] = ab;
        n = 1;
    }
    let mut full = false;
    chars::layer6_trace(g, d, p, w, si, &mut |step| {
        if !step.reaches {
            return;
        }
        match step.op {
            Op::RemoveAll => n = 0,
            Op::RemoveKeywords if step.arg & kw::WARD != 0 => n = 0,
            Op::AddKeywords if step.arg & kw::WARD != 0 => {
                let code = ((step.arg >> chars::WARD_ARG) & 0xFF) as u16;
                if code != 0 {
                    match wards.get_mut(n) {
                        Some(dst) => {
                            *dst = super::keyword::granted_ward(code);
                            n += 1;
                        }
                        None => full = true,
                    }
                }
            }
            _ => {}
        }
    })
    .map_err(traced)?;
    if full {
        return Err(step_error(TrigError::Full));
    }
    Ok((wards, n))
}

/// Toxic value `si` has at the damage event (CR 702.164a-b, 613.1f): the
/// printed value `initial`, then each layer-6 grant that reaches `si` in walk
/// order; `RemoveAll` or a `RemoveKeywords` naming toxic clears the total, and
/// a later grant applies after it (613.6, 613.7).
pub(crate) fn toxic_total<G, D, P, W>(
    g: &G,
    d: &mut D,
    p: &P,
    w: &mut W,
    si: usize,
    initial: u8,
) -> Result<u8, gx_view::derive::DeriveError>
where
    G: Source + ?Sized,
    D: Buffer + ?Sized,
    P: Program,
    W: Work + ?Sized,
{
    let mut sum = u16::from(initial);
    chars::layer6_trace(g, d, p, w, si, &mut |step| {
        if !step.reaches {
            return;
        }
        match step.op {
            Op::RemoveAll => sum = 0,
            Op::RemoveKeywords if step.arg & kw::TOXIC != 0 => sum = 0,
            Op::AddKeywords if step.arg & kw::TOXIC != 0 => {
                let add = u16::from(((step.arg >> chars::TOXIC_ARG) & 0xFF) as u8);
                // Engine point (CR 702.164b): wrong, a granted toxic replaces
                // the total instead of adding to it.
                sum = if gx_state::mutant::on("granted-toxic-replaces-total") {
                    add
                } else {
                    (sum + add).min(255)
                };
            }
            _ => {}
        }
    })?;
    Ok(sum as u8)
}
