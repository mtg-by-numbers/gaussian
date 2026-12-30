//! The Saga final-chapter check (CR 715.4, 704.5s) and the Saga facts the
//! turn-based lore action shares (CR 715.3c, 703.4f).
//!
//! Every path here sits behind `Program::has_sagas`, tested once by the
//! caller, so a game with no Saga pays one flag test per enchantment.

use super::{Facts, Program, View, counter, counters_of, obj};
use crate::chars;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::d11_copy_faces::Patch;

/// The final chapter number (CR 715.2d) of the permanent in slot `si`
/// (`s`, `e` its slot and `chars` entry): 0 unless it is a Saga that still
/// has its abilities (CR 613.1f) and a chapter ability. A copy has the
/// copied face's chapters (CR 707.2), a merged permanent every component's (CR 702.140e).
#[cold]
#[inline(never)]
pub fn final_of(
    prog: &dyn Program,
    (v, patches): (&View<'_>, &[Patch]),
    (s, si): (&Slot, usize),
    e: &ChEntry,
) -> u8 {
    if e.flags & chars::ch_flag::LOST_ALL != 0 || !chars::has_subtype(prog, e, prog.saga_subtype())
    {
        return 0;
    }
    let faces = chars::ability_faces(prog, (chars::copies(v.ce_orders), patches), s, v.chars, si);
    let last = |(card, face)| {
        let last = prog.final_chapter(card, face);
        // Engine point (CR 715.2e): the final chapter is the first chapter ability.
        if gx_state::mutant::on("saga-final-is-first-chapter") {
            return first_chapter(prog, card, face).unwrap_or(last);
        }
        last
    };
    faces.map(last).max().unwrap_or(0)
}

/// The lowest chapter number of `(card, face)`, if it has a chapter ability.
#[cold]
fn first_chapter(prog: &dyn Program, card: u16, face: u8) -> Option<u8> {
    (0..gx_prog::spell::MAX_TRIGGERS)
        .map(|k| prog.trigger_chapter(card, face, k))
        .filter(|&n| n != 0)
        .min()
}

/// CR 704.5s: the [`obj::SAGA_FINAL`] bit of a Saga permanent whose lore
/// count has reached its final chapter number.
#[cold]
#[inline(never)]
pub(super) fn bit(
    f: &Facts<'_>,
    v: &View<'_>,
    prog: &dyn Program,
    s: &Slot,
    si: usize,
    e: &ChEntry,
) -> u32 {
    let n = u32::from(final_of(prog, (v, f.patches), (s, si), e));
    let lore = counters_of(f, s, counter::LORE);
    // Engine point (CR 715.4): only exactly the final chapter number counts.
    let reached = if gx_state::mutant::on("saga-final-exact-count") {
        lore == n
    } else {
        lore >= n
    };
    u32::from(n > 0 && reached) << obj::SAGA_FINAL
}
