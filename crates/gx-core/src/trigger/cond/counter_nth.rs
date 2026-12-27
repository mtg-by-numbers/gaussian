//! The Nth counter of a kind put on an object (CR 122.7, 603.2): "when the fourth plan counter is
//! put on this enchantment".
//!
//! The rows of a batch are written before any is observed, so the number after this row is what
//! the object has now less what the later rows did to it. Only the row that passes N holds:
//! several counters put at once pass it once.
//!
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md).

use gx_prog::spell::Cond;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_view::sba_cand::counters_in;

/// Whether the counters `ev` put on its object took its number of that kind from below the row's
/// number to it or more; `later` are the events of the batch after it.
#[cold]
#[inline(never)]
pub(super) fn holds<G: EmitStore + ?Sized>(
    g: &mut G,
    c: &Cond,
    ev: &Event,
    later: &[Event],
) -> bool {
    if ev.event_kind() != Some(K::AddCounters) || ev.a == 0 {
        return false;
    }
    let kind = (ev.c() & 0xff) as u8;
    // CR 603.10a: this trigger does not look back; an object that is gone has no counters.
    let r = g.regions();
    let at = gx_state::store::resolve(r.slots, ObjRef::from_u32(ev.a));
    let Some(slot) = at.and_then(|i| r.slots.get(usize::from(i))) else {
        return false;
    };
    let now = i64::from(counters_in(r.counter_spill, slot, kind));
    let since: i64 = (later.iter())
        .filter(|x| x.a == ev.a && (x.c() & 0xff) as u8 == kind)
        .map(|x| match x.event_kind() {
            Some(K::AddCounters) => i64::from(x.c() >> 8),
            Some(K::RemoveCounters) => -i64::from(x.c() >> 8),
            _ => 0,
        })
        .sum();
    let after = now - since;
    // Engine point (CR 122.7): the counters are taken to come one at a time.
    let put = if gx_state::mutant::on("nth-counter-put-one-at-a-time") {
        1
    } else {
        i64::from(ev.c() >> 8)
    };
    let nth = i64::from(c.value);
    // Engine point (CR 603.2): every counter from the Nth on is heard as the Nth.
    let below = after - put < nth || gx_state::mutant::on("nth-counter-hears-every-later-one");
    below && nth <= after
}
