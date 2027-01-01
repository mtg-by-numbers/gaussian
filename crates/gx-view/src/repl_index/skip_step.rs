//! Lasting step-skip player rules (`gx_prog::player_rule::kind::SKIP_STEP`)
//! surfaced as `EventKind::StepBegin` replacement definitions (CR 614.10).
//!
//! Zero cost when the program carries no step-skip card: every caller gates on
//! `prog.rare() & gx_prog::rare::SKIP_STEP != 0`.

use super::{Build, NIL, ReplDef, class, entry_of, filter, program, qual, routine};
use crate::ce::part::Program;
use crate::derive::DeriveError;
use gx_prog::player_rule::{PlayerRule, kind, skip};
use gx_state::event::EventKind;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone;

/// Whether step-skip entries can exist in `prog`: gates `prog.rare()` behind
/// `prog.has_player_rules()` so synthetic programs that do not override `rare()`
/// never fall back to `rare_scan()`.
#[inline(always)]
pub(super) fn enabled(prog: &dyn Program) -> bool {
    prog.has_player_rules() && prog.rare() & gx_prog::rare::SKIP_STEP != 0
}

/// Wrong engine (CR 113.6, 614.4): a step-skip permanent keeps functioning
/// after leaving the battlefield.
#[inline]
pub(super) fn outlives_source() -> bool {
    gx_state::mutant::on("skip-step-outlives-source")
}

/// The `StepBegin` drop replacement definition for a [`kind::SKIP_STEP`] rule.
pub fn def_of(rule: &PlayerRule) -> Option<ReplDef> {
    if rule.what() != kind::SKIP_STEP {
        return None;
    }
    let step = skip::step(rule.n);
    if step > qual::STEP_LAST - qual::STEP_BASE {
        return None;
    }
    let affected = if skip::is_cond(rule.n) {
        program::COND_BASE | skip::cond_idx(rule.n)
    } else if gx_state::mutant::on("skip-step-affects-every-seat") {
        filter::ANY
    } else {
        match (rule.binds(true), rule.binds(false)) {
            (true, false) => filter::YOU,
            (false, true) => filter::OPPONENT,
            (true, true) => filter::ANY,
            (false, false) => return None,
        }
    };
    Some(ReplDef {
        kind: EventKind::StepBegin,
        zq: 0,
        qualifier: qual::STEP_BASE + step,
        class: class::OTHER,
        flags: 0,
        routine: routine::code(routine::DROP, 0),
        affected,
        source: filter::ANY,
    })
}

/// Whether `(card, face)` has at least one [`kind::SKIP_STEP`] rule.
#[inline]
pub fn has_def(prog: &dyn Program, card: u16, face: u8) -> bool {
    if face & crate::ce::part::copy_val::PROFILE != 0 || card >= super::stub::FIRST {
        return false;
    }
    gx_prog::player_rule::skips(prog.player_rules(card, face))
}

/// The step-skip definitions of slot `si`, across its face and mutate pile.
#[inline]
pub fn piled_defs<'p>(
    prog: &'p dyn Program,
    (copies, patches): (bool, &'p [gx_state::store::d11_copy_faces::Patch]),
    slot: &Slot,
    ch: &[u8],
    si: usize,
) -> impl Iterator<Item = ReplDef> + Clone + use<'p> {
    crate::chars::ability_faces(prog, (copies, patches), slot, ch, si).flat_map(
        move |(card, face)| {
            let rules: &'p [PlayerRule] =
                if face & crate::ce::part::copy_val::PROFILE != 0 || card >= super::stub::FIRST {
                    &[]
                } else {
                    prog.player_rules(card, face)
                };
            rules.iter().filter_map(def_of)
        },
    )
}

/// The step-skip definitions the index lists for slot `si`, in the order it lists them, after the
/// slot's own definitions; none for a slot that is not `visible`.
#[inline]
pub fn listed<'p>(
    prog: &'p dyn Program,
    patches: (bool, &'p [gx_state::store::d11_copy_faces::Patch]),
    (slot, ch, si): (&Slot, &[u8], usize),
    visible: bool,
) -> impl Iterator<Item = ReplDef> + Clone + use<'p> {
    let here = enabled(prog) && (visible || (outlives_source() && slot.zone != zone::NONE));
    here.then(|| piled_defs(prog, patches, slot, ch, si))
        .into_iter()
        .flatten()
}

/// Whether slot `si` (including its mutate pile) has any step-skip definition.
#[inline]
pub fn has_piled(
    prog: &dyn Program,
    (copies, patches): (bool, &[gx_state::store::d11_copy_faces::Patch]),
    slot: &Slot,
    ch: &[u8],
    si: usize,
) -> bool {
    crate::chars::ability_faces(prog, (copies, patches), slot, ch, si)
        .any(|(card, face)| has_def(prog, card, face))
}

/// Adds any step-skip entries for slot `si` (visible on the battlefield, or off
/// it under `skip-step-outlives-source`).
#[inline]
pub(super) fn add(
    b: &mut Build<'_>,
    prog: &dyn Program,
    patches: (bool, &[gx_state::store::d11_copy_faces::Patch]),
    slot: (&Slot, &[u8], usize, u32),
    visible: bool,
) -> Result<(), DeriveError> {
    if !enabled(prog) {
        return Ok(());
    }
    add_cold(b, prog, patches, slot, visible)
}

#[cold]
#[inline(never)]
fn add_cold(
    b: &mut Build<'_>,
    prog: &dyn Program,
    (copies, patches): (bool, &[gx_state::store::d11_copy_faces::Patch]),
    (slot, ch, si, src): (&Slot, &[u8], usize, u32),
    visible: bool,
) -> Result<(), DeriveError> {
    if !visible && (!outlives_source() || slot.zone == zone::NONE) {
        return Ok(());
    }
    for def in piled_defs(prog, (copies, patches), slot, ch, si) {
        b.add(&entry_of(&def, src, NIL), 0, Some(si))?;
    }
    Ok(())
}

/// Whether an off-battlefield slot `s` invalidates `may_hear` under `outlives_source`.
#[inline]
pub(super) fn may_hear_off_bf(prog: &dyn Program, has_skip: bool, s: &Slot) -> bool {
    has_skip && outlives_source() && s.zone != zone::NONE && has_def(prog, s.card, s.face)
}

/// The `Shield::rider` code for a one-shot step-skip shield row (CR 614.10):
/// `routine::DROP` with non-zero arg `1 + step_id` (`0` untap, `1` upkeep, `2` draw).
pub const fn shield_rider(step: u8) -> u16 {
    routine::code(routine::DROP, 1 + step as u16)
}

/// The step id (`0..=2`) of a step-skip shield row's `rider`, or `None`.
pub const fn shield_step(rider: u16) -> Option<u8> {
    if routine::form(rider) == routine::DROP {
        let arg = routine::arg(rider);
        if arg >= 1 && arg <= 3 {
            return Some((arg - 1) as u8);
        }
    }
    None
}

/// The `StepBegin` drop replacement definition for a step-skip shield row
/// (CR 614.10, 500.11).
pub const fn shield_def(step: u8) -> ReplDef {
    ReplDef {
        kind: EventKind::StepBegin,
        zq: 0,
        qualifier: qual::STEP_BASE + step,
        class: class::OTHER,
        flags: 0,
        routine: routine::code(routine::DROP, 0),
        affected: filter::SELF,
        source: filter::ANY,
    }
}
