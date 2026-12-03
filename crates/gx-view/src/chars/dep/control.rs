//! Layer 2 dependency provider (CR 613.8a, 613.1b): a control Aura's static
//! reads "you" from its source's controller as the layers stand when it
//! applies (`effect_controller`). When another control entry of layer 2 can
//! change who controls that source, the static depends on it.

use super::Entry;
use crate::ce::NO_RECORD;
use crate::ce::part::{Op, Part};
use crate::chars::{ChEntry, Walk, effect_controller};
use crate::derive::{self, DeriveError, seat_bit};
use gx_state::store::d06_layers::CeEntry;

/// Whether control entry `y` is a provider of control entry `x` (CR 613.8a):
/// `x` is a static whose source `y` reaches, and applying `y` would give that
/// source another controller, so `x`'s "you" changes.
pub(super) fn provides(w: &Walk<'_, '_>, y: &Entry, x: &Entry) -> Result<bool, DeriveError> {
    let (Some(py), Some(px)) = (y.part, x.part) else {
        return Ok(false);
    };
    if py.op != Op::Control || px.op != Op::Control || x.ce.record != NO_RECORD || !w.live(&y.ce) {
        return Ok(false);
    }
    let src = x.ce.src as u16 as usize;
    let Some(now) = w.walk.get(src).map(ChEntry::controller) else {
        return Ok(false);
    };
    let seat = match (py.arg, py.from_regs) {
        (_, true) => match w.f.ce.get(y.ce.record as usize) {
            Some(r) if y.ce.record != NO_RECORD => r.regs.first().map_or(0, |&v| v as u8),
            _ => return Ok(false),
        },
        (Part::EFFECT_CONTROLLER, _) => effect_controller(w.f, w.walk, &y.ce),
        (a, _) => a as u8,
    };
    // CR 800.4a: a control effect for a departed seat changes nothing.
    if seat == now || w.f.left & seat_bit(usize::from(seat)) != 0 {
        return Ok(false);
    }
    Ok(reaches(w, &y.ce, &py, src))
}

/// Whether `e` would have slot `o` among its members if it applied now: its
/// fixed set once started, else its scope as the walk stands (the one-slot
/// form of `Walk::members`).
fn reaches(w: &Walk<'_, '_>, e: &CeEntry, p: &Part, o: usize) -> bool {
    let words = w.words;
    let fixed = derive::has(w.started, e.effect as usize)
        .then(|| w.fixed_set(e.effect))
        .flatten();
    if let Some(set) = fixed.and_then(|k| w.sets.get(k * words..(k + 1) * words)) {
        return derive::has(set, o);
    }
    let you = effect_controller(w.f, w.walk, e);
    let pf = (w.pfs && e.record == NO_RECORD)
        .then(|| w.prog.part_filter(e.routine, e.part))
        .flatten();
    w.scoped(e, p, pf, you, o)
}
