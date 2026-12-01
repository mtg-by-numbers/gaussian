//! Linking an exiled or phased-out object to a delayed routine (CR 610.3, 610.4).
//!
//! `LINK` packs the creating ability's source into the 16-bit `value` of a
//! `LinkSet` record (`link_tag`), keyed by the delayed routine id in `link`.
//! `DELAY` reads the linked object into `Delayed.named` and sets
//! [`PHASE_UNTIL`] when that object is phased out on the battlefield (CR
//! 610.4a). `control::resolve` exposes the linked object in `ctx.event_a` and
//! emits `LinkClear` when the delayed routine finishes.

use gx_state::event::emit::{
    NO_LKI, TRIG_RECORD_WORDS, bytes_to_words, delayed_to_bytes, pending_to_bytes, pflag,
};
use gx_state::event::{EmitStore, Event, EventKind as K, emit, next_batch};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::d08_triggers::{Delayed, Pending};
use gx_view::trig_index::ABILITY_RECORD;

use super::TrigError;

/// `Delayed.flags` bit 1: the named permanent phased out "until" this delayed
/// event and must not phase in at its controller's untap step (CR 610.4a).
pub const PHASE_UNTIL: u8 = 2;

/// Packs a source `ObjRef` into the 16-bit `value` field of a link record:
/// all 12 bits of the slot (up to 4,095; eight-seat S is 1,280) and the low 4
/// bits of its incarnation, so distinct objects and blinked copies never share
/// a tag. `0` encodes to `0`.
pub const fn tag(source: u32) -> u16 {
    if source == 0 {
        return 0;
    }
    let o = ObjRef::from_u32(source);
    (o.slot & 0x0FFF) | ((o.incarnation & 0x000F) << 12)
}

fn used(free: &[u32], i: usize) -> bool {
    free.get(i / 32).is_some_and(|w| w & (1 << (i % 32)) == 0)
}

/// First used link record matching `(link, value)`, returning `(row, owner)`.
pub fn find(
    links: &[LinkedAbilityRecord],
    free: &[u32],
    link: u16,
    value: u16,
) -> Option<(usize, u32)> {
    links.iter().enumerate().find_map(|(i, rec)| {
        (used(free, i) && rec.link == link && rec.value == value).then_some((i, rec.owner))
    })
}

/// The linked object for a new `Delayed` record: prefers a matching link row
/// whose `owner` is not already `named` by another live delayed record, else
/// the last matching link row.
pub fn find_for_delay(
    links: &[LinkedAbilityRecord],
    links_free: &[u32],
    delayed: &[Delayed],
    delayed_free: &[u32],
    link: u16,
    value: u16,
) -> u32 {
    let mut fallback = 0;
    for (i, rec) in links.iter().enumerate() {
        if !used(links_free, i) || rec.link != link || rec.value != value {
            continue;
        }
        fallback = rec.owner;
        let claimed = delayed
            .iter()
            .enumerate()
            .any(|(j, d)| used(delayed_free, j) && d.named == rec.owner);
        if !claimed {
            return rec.owner;
        }
    }
    fallback
}

/// Creates delayed trigger `rec` (CR 603.7; `DELAY` op): one `DelayedAdd`.
pub fn delay<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    rec: &Delayed,
    batch: u16,
) -> Result<(), TrigError> {
    let mut w = [0u16; TRIG_RECORD_WORDS];
    bytes_to_words(&delayed_to_bytes(rec), &mut w);
    emit::<J, L, G>(g, d, log, &Event::new(K::DelayedAdd, batch), &w)?;
    Ok(())
}

/// A reflexive trigger (CR 603.12): the resolving routine pends routine
/// `routine` of `source` for `ctl` directly, in the same resolution. Its
/// `TriggerPend` is a batch of one with its own id (03 "Event batches";
/// replay takes the id the row names, #486).
pub fn reflexive<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    source: u32,
    routine: u16,
    ctl: u8,
) -> Result<(), TrigError> {
    let batch = next_batch(g)?;
    let p = Pending {
        source,
        subject: 0,
        ability: ABILITY_RECORD | routine,
        amount: 0,
        batch,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        controller: ctl,
        flags: pflag::REFLEXIVE,
        group_at: 0,
        reserve: 0,
    };
    let mut w = [0u16; TRIG_RECORD_WORDS];
    bytes_to_words(&pending_to_bytes(&p), &mut w);
    emit::<J, L, G>(g, d, log, &Event::new(K::TriggerPend, batch), &w)?;
    Ok(())
}
