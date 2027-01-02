//! `gx-core::control::cast::blight_leg`: the blight leg of a spell's required
//! additional cost ("blight 2 or pay {1}", CR 701.68a, 118.8).
//!
//! The leg's `n` is the counters, not the picks: one creature the caster
//! controls is chosen, whatever the count ([`owed`]), and it gets `n` -1/-1
//! counters at once (`activate::costs::event`). Candidates are the caster's creatures
//! (`cast::costs`, the leg's filter), so a caster with none cannot pay it
//! (CR 701.68b) and the other way of the choice is the cast's only one.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::spell::Leg;
use gx_prog::spell_legs::BLIGHT;

/// How many objects leg `l` is paid by: one creature for a blight of any
/// count, else `l.n` (CR 701.68a), or its amount where that has a kind of counter beside it.
pub(super) fn owed(l: &Leg) -> u16 {
    // Mutant: a blight takes one creature per counter.
    if l.kind == BLIGHT && gx_state::mutant::on("cast-blight-pick-per-counter") {
        return l.n;
    }
    // CR 118.3: of a total, so many counters, each a pick.
    if l.part().among() {
        return l.part().total(l.n);
    }
    l.picks()
}
