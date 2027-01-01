//! `gx-core::act::points`: engine points on how a damage source's keywords are
//! read at the moment damage is dealt (wither CR 702.80, infect CR 702.90,
//! deathtouch CR 702.2, lifelink CR 702.15).
//! Each is a wrong branch behind `gx_state::mutant::on`; a normal build never
//! takes one. Always inlined, so a normal build folds each away.

use gx_state::event::emit::NOT_BY_EFFECT;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::zone;
use gx_view::chars::kw;

/// The keyword bits a damage source is read with, given the zone it is in.
/// `zone` is `None` when the source is gone and only its held information is
/// left. Wrong readings (debug builds only): the held information of a
/// departed wither or infect source is not read (CR 702.80b, 702.90d), a
/// wither or infect source in exile loses the keyword (CR 702.80c, 702.90e),
/// a departed source keeps no keyword (702.2e, 702.15c), and deathtouch or
/// lifelink counts only from the battlefield (702.2d, 702.15d).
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
    // CR 702.2e, 702.15c: a departed source's held keywords not read.
    if gx_state::mutant::on("lki-keywords-dropped") && zone.is_none() {
        bits = 0;
    }
    // CR 702.2d, 702.15d: deathtouch or lifelink read only on the battlefield.
    let off = || zone.is_some_and(|z| z != zone::battlefield(r.n));
    if gx_state::mutant::on("deathtouch-needs-battlefield-source") && off() {
        bits &= !kw::DEATHTOUCH;
    }
    if gx_state::mutant::on("lifelink-needs-battlefield-source") && off() {
        bits &= !kw::LIFELINK;
    }
    bits
}

/// The life a lifelink source gains for damage `n` to a creature whose
/// toughness `t` reads (only on the wrong branch). Wrong (CR 702.15b): the
/// gain is capped at that toughness.
#[inline(always)]
pub(super) fn lifelink_gain(n: u32, t: impl FnOnce() -> i16) -> u32 {
    if gx_state::mutant::on("lifelink-gain-capped-by-toughness") {
        n.min(t().max(0) as u32)
    } else {
        n
    }
}

/// Whether damage marks the deathtouch flag. Wrong (CR 702.2b): any damage
/// does, the source's keywords unread.
#[inline(always)]
pub(super) fn deathtouch_mark(bits: u64) -> bool {
    bits & kw::DEATHTOUCH != 0 || gx_state::mutant::on("deathtouch-source-not-checked")
}

/// The count of -1/-1 counters damage `n` becomes. Wrong (CR 702.90a): an
/// infect source puts a single counter, whatever the damage.
#[inline(always)]
pub(super) fn minus_counters(bits: u64, n: u32) -> u32 {
    // Wrong (CR 120.3d): a wither source puts a single counter too.
    if (bits & kw::INFECT != 0 && gx_state::mutant::on("infect-one-counter"))
        || (gx_state::mutant::on("wither-one-counter") && bits & kw::WITHER != 0)
    {
        n.min(1)
    } else {
        n
    }
}

/// The -1/-1 counters row of damage dealt as counters (CR 120.3d-e): on
/// `to`, with its source `src` in `b`. The source's controller `by` puts them
/// (CR 120.3d, 122.6): the row names that seat, the last controller of a source
/// that has left (CR 113.7a, 608.2h).
#[inline(always)]
pub(super) fn minus_row(batch: u16, (to, src): (u32, u32), by: Option<u8>, c: u32) -> Event {
    let ev = Event::new(K::AddCounters, batch)
        .with_a(to)
        .with_b(src)
        .with_c(c)
        .with_cause(NOT_BY_EFFECT);
    match by {
        // Wrong (CR 120.3d): the row names no player, so the controller of the
        // damaged creature is heard as the one who puts them.
        Some(p) if !gx_state::mutant::on("damage-counters-name-no-putter") => ev.with_seat(p),
        _ => ev,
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

/// The keyword bits that make damage to a creature -1/-1 counters. Wrong
/// (CR 120.4c): a wither or infect source's counters are dealt as marked
/// damage.
#[inline(always)]
pub(super) fn minus_bits() -> u64 {
    if gx_state::mutant::on("wither-as-damage") {
        0
    } else {
        kw::INFECT | kw::WITHER
    }
}

/// The move that goes with damage marked on a permanent of types `t`.
/// Wrong (CR 120.5): the damage destroys a creature at once, not the
/// state-based check that lethal damage waits for.
#[inline(always)]
pub(super) fn destroyed_at_once<G: EmitStore + ?Sized>(
    g: &mut G,
    t: u16,
    ev: &Event,
) -> Option<Event> {
    if !gx_state::mutant::on("damage-destroys-at-once") || t & gx_view::sba_cand::ty::CREATURE == 0
    {
        return None;
    }
    let r = g.regions();
    let si = gx_state::store::resolve(r.slots, gx_state::store::ObjRef::from_u32(ev.b))?;
    let owner = r.slots.get(usize::from(si))?.owner();
    let dest = zone::pack_dest(zone::graveyard(usize::from(owner)), zone::Pos::Top);
    Some(Event::zone_move(ev.batch, ev.b, dest, zone::Cause::Destroy))
}
