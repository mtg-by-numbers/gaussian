//! Where a target filter may read the announced X (CR 107.3a, 601.2b, 601.2c):
//! a spell's targets and an activated ability's with an `{X}` in its cost,
//! where castability and the announcement offer only an X that leaves each
//! such target a candidate (`gx-core::control::cast::candidates::feasible::x`).
//! A triggered ability's target, a modal spell's and an ability whose X is not
//! announced refuse `engine:filter number`.

use gx_ir::effect::Target as IrTarget;
use gx_prog::spell::{self, leg};

use super::targets;
use crate::filter::{Refusal, Site, Subtypes};

/// The refusal of an X no announcement fills at this target.
const NUMBER: &str = "engine:filter number";

/// Whether leg `l` makes the activator announce X: an `{X}` in the mana
/// cost (CR 107.3k), a `-X` loyalty cost (CR 606.4) or a tap of X (CR 602.2b).
pub(in crate::layout) fn announces_x(l: &spell::Leg) -> bool {
    matches!(
        l.kind,
        leg::X_MANA | gx_prog::spell_legs::LOYALTY_REMOVE_X | gx_prog::spell_legs::TAP_UNTAPPED_X
    )
}

/// A spell's targets: none may read the triggering event's player (CR 603.2).
pub(in crate::layout) fn spell_targets(
    ts: &[IrTarget],
    in_modal: bool,
    st: &Subtypes,
) -> Result<(Vec<spell::Target>, u16), Refusal> {
    let (out, extra) = targets(ts, Site::SpellTarget, in_modal, st)?;
    no_event_player(&out)?;
    Ok((out, extra))
}

/// Refuses a target that reads the triggering event's player (CR 603.2):
/// only a triggered ability has one.
fn no_event_player(ts: &[spell::Target]) -> Result<(), Refusal> {
    if ts.iter().any(|t| t.filter.reads_event_player()) {
        return Err(crate::filter::EVENT_PLAYER_SITE.into());
    }
    Ok(())
}

/// Whether any target of `ts` reads X.
fn reads(ts: &[spell::Target]) -> bool {
    ts.iter().any(|t| t.filter.reads_x())
}

/// An activated ability's targets: X-reading ones only when its cost has an
/// `{X}` the activator announces first (CR 602.2b, 601.2b).
pub(in crate::layout) fn ability_targets(
    ts: &[IrTarget],
    (legs, in_modal): (&[spell::Leg], bool),
    st: &Subtypes,
) -> Result<(Vec<spell::Target>, u16), Refusal> {
    let (out, extra) = targets(ts, Site::Other, in_modal, st)?;
    if reads(&out) && !legs.iter().any(announces_x) {
        return Err(NUMBER.into());
    }
    no_event_player(&out)?;
    Ok((out, extra))
}

/// A modal activated ability's mode count and offsets (CR 602.2b, 700.2c),
/// then its targets as [`ability_targets`] judges them, a mode's reading no X.
pub(in crate::layout) fn ability_modal_targets(
    body: &gx_ir::effect::Body,
    legs: &[spell::Leg],
    st: &Subtypes,
) -> Result<(u8, Vec<u8>, Vec<spell::Target>, u16), Refusal> {
    let (modes, offsets) = super::trigger_modes(body, body.targets.len())?;
    let (out, extra) = ability_targets(&body.targets, (legs, modes > 0), st)?;
    modal_check(modes, &out)?;
    Ok((modes, offsets, out, extra))
}

/// A triggered ability's targets: none may read X, which a trigger does not
/// announce (CR 603.3d).
pub(in crate::layout) fn trigger_targets(
    ts: &[IrTarget],
    in_modal: bool,
    st: &Subtypes,
) -> Result<(Vec<spell::Target>, u16), Refusal> {
    let (out, extra) = targets(ts, Site::Other, in_modal, st)?;
    if reads(&out) {
        return Err(NUMBER.into());
    }
    Ok((out, extra))
}

/// A modal spell's targets are judged mode by mode, which does not mask X
/// (CR 700.2a): none may read it.
pub(in crate::layout) fn modal_check(modes: u8, ts: &[spell::Target]) -> Result<(), Refusal> {
    if modes > 0 && reads(ts) {
        return Err(NUMBER.into());
    }
    Ok(())
}
