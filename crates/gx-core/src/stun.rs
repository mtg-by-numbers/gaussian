//! `gx-core::stun`: the stun counter (CR 122.1d).
//!
//! "If a permanent with a stun counter would become untapped, instead remove
//! a stun counter from it" (CR 122.1d). The three sites that untap one
//! permanent stage the event [`untap_or_unstun`] returns: the untap step's
//! turn-based action (CR 502.3, `control::step::untap`), the `UNTAP` op
//! (CR 701.26a, `exec`'s `tap_untap`), and `{Q}` untap costs (CR 107.6,
//! 118.11, `control::activate::costs::untap`). An untapped permanent is not
//! "becoming untapped", so all three sites only ask for a permanent that is
//! tapped (CR 122.1d).
//!
//! Cost: one counter read per tapped permanent the effect untaps, the three
//! inline cells first; a permanent past them walks its spill chain
//! (`sba_cand::counter::counters_in`, 01 "counter cell").

use gx_state::event::{Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::{CounterCell, Slot};
use gx_view::sba_cand::counter::{self, STUN};

/// The event that untaps the tapped, phased-in battlefield permanent in slot
/// `si` (CR 701.26a): `Untap`, or `RemoveCounters` of one stun counter when it
/// has one (CR 122.1d). `spill` is the store's counter pool.
pub fn untap_or_unstun(si: u16, spill: &[CounterCell], s: &Slot) -> Event {
    let obj = ObjRef {
        slot: si,
        incarnation: s.incarnation,
    }
    .to_u32();
    if counter::counters_in(spill, s, STUN) > 0 {
        Event::new(K::RemoveCounters, 0)
            .with_a(obj)
            .with_c(u32::from(STUN) | 1 << 8)
    } else {
        Event::untap(0, obj)
    }
}
