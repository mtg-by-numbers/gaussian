//! `gx-scenario::run::engine::program::printed`: the printed loyalty and
//! defense a scenario def carries (CR 209.1, 210.1, 306.5b, 310.4b), read from
//! the entry rows `program::cr2_pwbattle` compiled for the entering count.

use super::ScenarioProgram;
use gx_view::ce::part::printed_counter;
use gx_view::sba_cand::counter;

/// The loyalty a def prints (CR 306.5b): the loyalty counters it enters with.
pub(super) fn loyalty(p: &ScenarioProgram, card: u16, face: u8) -> i16 {
    printed_counter(p, card, face, counter::LOYALTY)
}

/// The defense a def prints (CR 310.4b): the defense counters it enters with.
pub(super) fn defense(p: &ScenarioProgram, card: u16, face: u8) -> i16 {
    printed_counter(p, card, face, counter::DEFENSE)
}
