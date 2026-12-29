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
/// cost (CR 107.3k), a `-X` loyalty cost (CR 606.4), a tap of X (CR 602.2b) or a
/// leg whose filter compares with X ("discard a card with mana value X").
pub(in crate::layout) fn announces_x(l: &spell::Leg) -> bool {
    let all = gx_prog::spell_legs::takes_all_counters(l);
    l.filter.reads_x()
        || !all
            && matches!(
                l.kind,
                leg::X_MANA
                    | gx_prog::spell_legs::LOYALTY_REMOVE_X
                    | gx_prog::spell_legs::TAP_UNTAPPED_X
                    | gx_prog::spell_legs::SACRIFICE_X
                    | gx_prog::spell_legs::REMOVE_COUNTERS_SELF_X
                    | gx_prog::spell_legs::EXILE_GY_X
            )
}

/// Whether the routine reads the number of leg `l` as X: one announced, or how many counters "all" were.
pub(in crate::layout) fn has_x(l: &spell::Leg) -> bool {
    announces_x(l) || gx_prog::spell_legs::takes_all_counters(l)
}

/// Whether the leg `l` writes a number into the ability's choice run as it is
/// announced or paid (`gx-core::control::activate::costs::records_x`).
pub(in crate::layout) fn records_x(l: &spell::Leg) -> bool {
    use gx_prog::spell_legs as k;
    announces_x(l)
        || matches!(
            l.kind,
            k::RECORD_PAID
                | leg::SACRIFICE_OTHER_POWER
                | k::SACRIFICE_POWER
                | k::SACRIFICE_TOUGHNESS
                | k::SACRIFICE_OTHER_TOUGHNESS
                | k::SACRIFICE_MANA_VALUE
                | k::SACRIFICE_OTHER_MANA_VALUE
                | k::REMOVE_COUNTERS_SELF_X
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
    if ts.iter().any(|t| {
        t.filter.asks_event_seat()
            || t.filter.reads_event_player() && !t.filter.reads_named_opponent()
    }) {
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
    let (out, extra) = targets(ts, Site::AbilityTarget, in_modal, st)?;
    if reads(&out) && !legs.iter().any(announces_x) {
        return Err(NUMBER.into());
    }
    no_event_player(&out)?;
    Ok((out, extra))
}

/// Refuses a modal ability (`modes` above 0) whose cost records a number: its
/// choice run holds the mode word or that number, never both (CR 601.2b).
fn refuse_recorded(modes: u8, legs: &[spell::Leg]) -> Result<(), Refusal> {
    if modes > 0 && legs.iter().any(records_x) {
        return Err("engine:modes with a recorded number".into());
    }
    Ok(())
}

/// A modal activated ability's mode count and offsets (CR 602.2b, 700.2c),
/// then its targets as [`ability_targets`] judges them, a mode's reading no X.
pub(in crate::layout) fn ability_modal_targets(
    body: &gx_ir::effect::Body,
    legs: &[spell::Leg],
    st: &Subtypes,
) -> Result<(u8, Vec<u8>, Vec<spell::Target>, u16), Refusal> {
    let (modes, offsets, pick) = super::trigger_modes(body, body.targets.len(), st)?;
    // An activation asks for one mode (`gx-core::control::activate::modes`).
    if pick != (spell::ModePick::ONE, None) {
        return Err("engine:modes pick".into());
    }
    let (out, extra) = ability_targets(&body.targets, (legs, modes > 0), st)?;
    modal_check(modes, &out)?;
    refuse_recorded(modes, legs)?;
    Ok((modes, offsets, out, extra))
}

/// A triggered ability's targets: none may read an announced X, which a trigger
/// has not (CR 603.3d); [`super::super::manatrig::target_x`] judges the X of its source.
pub(in crate::layout) fn trigger_targets(
    ts: &[IrTarget],
    in_modal: bool,
    st: &Subtypes,
) -> Result<(Vec<spell::Target>, u16), Refusal> {
    let (out, extra) = targets(ts, Site::TriggerTarget, in_modal, st)?;
    // CR 603.3c: a mode is judged before its ability holds the event's amount.
    if reads(&out) || in_modal && out.iter().any(|t| t.filter.reads_event_amount()) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_modal_ability_with_a_recorded_number_refuses() {
        let l = |kind| spell::Leg {
            kind,
            n: 1,
            filter: gx_prog::filter::Filter::ANY,
        };
        let x = [l(leg::SACRIFICE_SELF), l(leg::X_MANA)];
        assert!(refuse_recorded(2, &x).is_err());
        assert!(refuse_recorded(0, &x).is_ok());
        assert!(refuse_recorded(2, &x[..1]).is_ok());
        for k in [
            gx_prog::spell_legs::RECORD_PAID,
            gx_prog::spell_legs::SACRIFICE_POWER,
        ] {
            assert!(refuse_recorded(3, &[l(k)]).is_err(), "{k}");
        }
    }
}
