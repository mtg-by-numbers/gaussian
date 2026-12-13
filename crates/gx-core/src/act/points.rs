//! `gx-core::act::points`: engine points on how a damage source's keywords are
//! read at the moment damage is dealt (wither CR 702.80, infect CR 702.90).
//! Each is a wrong branch behind `gx_state::mutant::on`; a normal build never
//! takes one. Always inlined, so a normal build folds each away.

use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::zone;
use gx_view::chars::kw;

/// The keyword bits a damage source is read with, given the zone it is in.
/// `zone` is `None` when the source is gone and only its held information is
/// left. Wrong readings (debug builds only): the held information of a
/// departed wither or infect source is not read (CR 702.80b, 702.90d), and a
/// wither or infect source in exile loses the keyword (CR 702.80c, 702.90e).
#[inline(always)]
pub(super) fn read_keywords<G: EmitStore + ?Sized>(
    g: &mut G,
    slot: Option<usize>,
    bits: u64,
) -> u64 {
    let r = g.regions();
    let zone = slot.and_then(|x| r.slots.get(x)).map(|s| s.zone);
    let exile = zone::exile(r.n);
    let mut bits = bits;
    if zone.is_none() {
        if gx_state::mutant::on("wither-lki-ignored") {
            bits &= !kw::WITHER;
        }
        if gx_state::mutant::on("infect-lki-ignored") {
            bits &= !kw::INFECT;
        }
    }
    if zone == Some(exile) {
        if gx_state::mutant::on("wither-lost-in-exile") {
            bits &= !kw::WITHER;
        }
        if gx_state::mutant::on("infect-lost-in-exile") {
            bits &= !kw::INFECT;
        }
    }
    bits
}

/// The count of -1/-1 counters damage `n` becomes. Wrong (CR 702.90a): an
/// infect source puts a single counter, whatever the damage.
#[inline(always)]
pub(super) fn minus_counters(bits: u64, n: u32) -> u32 {
    if bits & kw::INFECT != 0 && gx_state::mutant::on("infect-one-counter") {
        n.min(1)
    } else {
        n
    }
}

/// The mark that goes with wither damage dealt as counters. Wrong (CR
/// 702.80): the damage is marked as well.
#[inline(always)]
pub(super) fn wither_mark(bits: u64, ev: &Event) -> Option<Event> {
    (bits & kw::WITHER != 0 && gx_state::mutant::on("wither-also-marks-damage")).then(|| {
        Event::new(K::MarkDamage, ev.batch)
            .with_a(ev.b)
            .with_b(ev.a)
            .with_c(ev.c())
    })
}
