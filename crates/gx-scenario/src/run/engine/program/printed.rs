//! `gx-scenario::run::engine::program::printed`: the printed loyalty and
//! defense a scenario def carries (CR 209.1, 210.1, 306.5b, 310.4b), read from
//! the entry rows `program::cr2_pwbattle` compiled for the entering count.

use super::ScenarioProgram;
use gx_view::ce::part::printed_counter;
use gx_view::sba_cand::counter;

/// The printed ability kinds of a def (CR 702.29b, 702.77b: cycling and
/// reinforce exist in every zone): an ability row with the cycling bit
/// (`gx_compile::cycling::CYCLING`) or reinforce bit (`REINFORCE`); and whether it has an
/// ability at all (CR 113.1a), any line of the def that is not a characteristic.
pub(super) fn kinds(p: &ScenarioProgram, card: u16, face: u8) -> u8 {
    use gx_prog::filter::atom::printed::{ANY, CYCLING, REINFORCE};
    let Some(r) = p.face_at(card, face) else {
        return 0;
    };
    let mut mask = 0;
    if r.abilities.iter().any(|a| a.zone & 0x80 != 0) {
        mask |= CYCLING;
    }
    if r.abilities.iter().any(|a| a.zone & 0x40 != 0) {
        mask |= REINFORCE;
    }
    if r.spell
        || r.face.keywords != 0
        || !(r.abilities.is_empty()
            && r.triggers.is_empty()
            && r.statics.is_empty()
            && r.casting.is_empty()
            && r.cost_mods.is_empty()
            && r.grants.is_empty()
            && r.combat_checks.is_empty()
            && r.player_rules.is_empty()
            && r.again.is_empty())
        || r.morph_cost.is_some()
        || r.cant_be_countered
        || r.gift
    {
        mask |= ANY;
    }
    mask
}

/// The loyalty a def prints (CR 306.5b): the loyalty counters it enters with.
pub(super) fn loyalty(p: &ScenarioProgram, card: u16, face: u8) -> i16 {
    printed_counter(p, card, face, counter::LOYALTY)
}

/// The defense a def prints (CR 310.4b): the defense counters it enters with.
pub(super) fn defense(p: &ScenarioProgram, card: u16, face: u8) -> i16 {
    printed_counter(p, card, face, counter::DEFENSE)
}
