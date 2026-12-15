//! `gx-core::control::cast::blight_leg`: the blight leg of a spell's required
//! additional cost ("blight 2 or pay {1}", CR 701.68a, 118.8).
//!
//! The leg's `n` is the counters, not the picks: one creature the caster
//! controls is chosen, whatever the count ([`owed`]), and it gets `n` -1/-1
//! counters at once ([`event`]). Candidates are the caster's creatures
//! (`cast::costs`, the leg's filter), so a caster with none cannot pay it
//! (CR 701.68b) and the other way of the choice is the cast's only one.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::spell::Leg;
use gx_prog::spell_legs::BLIGHT;
use gx_state::event::{Event, EventKind};
use gx_state::store::ObjRef;
use gx_view::sba_cand::counter::MINUS_ONE;

/// How many objects leg `l` is paid by: one creature for a blight of any
/// count, else `l.n` (CR 701.68a).
pub(super) fn owed(l: &Leg) -> u16 {
    // Mutant: a blight takes one creature per counter.
    if l.kind == BLIGHT && !gx_state::mutant::on("cast-blight-pick-per-counter") {
        1
    } else {
        l.n
    }
}

/// The event paying blight leg `l` on the chosen creature `o` (CR 701.68a).
pub(super) fn event(l: &Leg, o: ObjRef) -> Event {
    // Mutant: the blight puts one counter whatever its count.
    let n = if gx_state::mutant::on("cast-blight-one-counter") {
        1
    } else {
        u32::from(l.n)
    };
    Event::new(EventKind::AddCounters, 0)
        .with_a(o.to_u32())
        .with_c(u32::from(MINUS_ONE) | n << 8)
}
