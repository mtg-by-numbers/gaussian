//! LKI image construction and `TriggerPend` staging (08 "Observe", D17;
//! CR 603.10a, 603.10c, 608.2h).

use gx_state::event::emit::{
    TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words, lki_from_bytes, lki_to_bytes, pend as pbit,
    pending_to_bytes,
};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::d08_triggers::Pending;
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::Buffer;
use gx_view::trig_index::ABILITY_RECORD;

use super::{Matches, slot_of};
use crate::act::lki::LeftRows;

/// Pre-batch context passed into LKI image construction: phase 2's match list
/// (with `BeforeRow`s), the batch's final events, and the optional cold
/// pre-batch links and counters ([`LeftRows`]; empty when no moving object in the batch had one).
pub(super) type Before<'a> = (&'a Matches<'a>, &'a [Event], LeftRows<'a>);

/// The staged `TriggerPend` payload: the record, then LKI images and their
/// facts words (D-ARCH1).
pub(super) struct Staged {
    pub(super) w: [u16; TRIG_RECORD_WORDS + 2 * (TRIG_LKI_WORDS + gx_state::facts::WORDS)],
    pub(super) cause: u8,
    /// What the source was attacking as it left, plus 1, when the ability reads it
    /// ([`attacked_before`]).
    pub(super) attacked: u32,
}

impl Staged {
    /// The `TriggerPend` row of these words.
    pub(super) const fn event(&self, batch: u16) -> Event {
        Event::new(K::TriggerPend, batch)
            .with_cause(self.cause)
            .with_b(self.attacked)
    }
}

/// What `obj`, which the batch moved, was attacking before it, plus 1, when an ability its
/// leaving triggered reads it (CR 603.10a, 608.2h), else 0.
pub(super) fn attacked_before((_, rows, left): Before<'_>, obj: u32) -> u32 {
    // Engine point (CR 603.10a): wrong, a trigger on its source's leaving does not know what
    // the source was attacking.
    if gx_state::mutant::on("dies-attack-not-kept") {
        return 0;
    }
    rows.iter()
        .zip(left.rows)
        .find(|(ev, _)| ev.event_kind() == Some(K::ZoneMove) && ev.a == obj)
        .map_or(0, |(_, l)| l.attacked)
}

/// Pre-batch resolved host recorded in phase 2 for moving or unattaching
/// object `obj`, or `0` when `obj` had no resolved host (CR 603.10c, 608.2h).
fn host_before(rows: &[Event], left: LeftRows<'_>, obj: u32) -> u32 {
    rows.iter()
        .zip(left.rows)
        .find(|(ev, _)| {
            matches!(ev.event_kind(), Some(K::ZoneMove | K::Unattach | K::Attach)) && ev.a == obj
        })
        .map_or(0, |(_, l)| l.host)
}

/// The LKI image of slot `si` as the batch found it: its pre-batch `chars`
/// entry, still in `derived` during phase 3 (D17), its zones and its pre-batch
/// attached host (CR 603.10c, 608.2h). A facts word travels beside the image,
/// never in it (D-ARCH1; [`facts_before`]).
pub(super) fn lki_image<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    old: u32,
    from: u8,
    before: Before<'_>,
) -> [u8; Lki::SIZE] {
    let si = ObjRef::from_u32(old).slot as usize;
    let mut rec = Lki::ZERO;
    rec.old = old;
    rec.from = from;
    let mut kicks = 0u16;
    if let Some(s) = g.regions().slots.get(si) {
        rec.new_ref = ObjRef {
            slot: si as u16,
            incarnation: s.incarnation,
        }
        .to_u32();
        rec.to = s.zone;
        rec.bits_owner = s.bits_owner;
        // A slot that ceased to exist is wiped: its owner is phase 2's (F10).
        // Only scan `before` when the slot ceased or a row in the batch was
        // kicked (a facts word rides beside the image, `facts_before`).
        if (s.zone == zone::NONE || before.0.any_kicks)
            && let Some(b) = crate::act::lki::BeforeRow::find(before.0.before(), before.1, old)
        {
            if s.zone == zone::NONE {
                rec.bits_owner = b.owner();
            }
            kicks = b.kicks();
        }
    }
    if !before.2.rows.is_empty() {
        rec.attached = host_before(before.1, before.2, old);
    }
    let v = d.view();
    let at = ChEntry::SIZE * si;
    if let Some(src) = v.chars.get(at..at + ChEntry::SIZE) {
        rec.chars_copy.copy_from_slice(src);
    }
    crate::act::lki::canon_chars(&mut rec.chars_copy, u32::from(kicks));
    // The controller as the object last existed (CR 603.10a, 608.2h): the
    // pre-batch `chars` entry's, not the owner the move reset it to (F14).
    if let Some(ch) = chars::get(&v, si) {
        rec.set_controller(ch.controller());
    }
    gx_state::event::emit::lki_to_bytes(&rec)
}

/// The image and the facts word of `obj`, which is gone: as this batch found it in zone `from`, or as the
/// ability that resolves keeps it when it left before, as a source of damage sacrificed for a cost did
/// (CR 113.7a, 608.2h). Only this batch's own move leads to what the object became (CR 400.7e): of one that
/// left before, the card is a new object that the trigger does not find (CR 400.7).
pub(super) fn gone_image<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    (obj, from): (u32, u8),
    before: Before<'_>,
) -> ([u8; Lki::SIZE], u64) {
    let now = (before.1.iter()).any(|ev| ev.event_kind() == Some(K::ZoneMove) && ev.a == obj);
    // Engine point (CR 400.7): wrong, the card it became is moved in its place.
    let lost = !now && slot_of(g, obj).is_none() && !gx_state::mutant::on("gone-source-is-found");
    // Engine point (CR 608.2h): wrong, it is what is in its place by now.
    let now = now || gx_state::mutant::on("gone-damage-source-is-the-card");
    let (mut l, facts) = match crate::act::lki::held_row(g, obj).filter(|_| !now) {
        Some(held) => held,
        None => (
            lki_from_bytes(&lki_image(g, d, obj, from, before)),
            facts_before(g, obj, before),
        ),
    };
    if lost {
        l.new_ref = ObjRef::NONE.to_u32();
    }
    (lki_to_bytes(&l), facts)
}

/// The image and the facts word of `p`'s source, when it has left: as the batch found it, or for a
/// delayed trigger as its record keeps it (CR 603.7d, 608.2h). `None` for a source that is there, or
/// one nothing remembers.
pub(super) fn left_source<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    p: &Pending,
    before: Before<'_>,
) -> Option<([u8; Lki::SIZE], u64)> {
    if p.source == 0 || slot_of(g, p.source).is_some() {
        return None;
    }
    kept_image(g, d, p, before)
}

/// [`left_source`] of a source that is gone.
#[inline(never)]
fn kept_image<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    p: &Pending,
    before: Before<'_>,
) -> Option<([u8; Lki::SIZE], u64)> {
    if p.ability & ABILITY_RECORD != 0 {
        return super::held::kept_source(g, p);
    }
    let bf = zone::battlefield(g.regions().n);
    let facts = facts_before(g, p.source, before);
    Some((lki_image(g, d, p.source, bf, before), facts))
}

/// Copies an `Lki` image and, when it has one, its facts word into `w` at
/// `at`; returns the cause bit that says the word is there (`0` when it is
/// not).
#[inline]
pub(super) fn put_image(w: &mut [u16], at: usize, img: [u8; Lki::SIZE], facts: u64, bit: u8) -> u8 {
    if let Some(dst) = w.get_mut(at..at + TRIG_LKI_WORDS) {
        bytes_to_words(&img, dst);
    }
    if facts == 0 {
        return 0;
    }
    if let Some(dst) = w.get_mut(at + TRIG_LKI_WORDS..at + TRIG_LKI_WORDS + gx_state::facts::WORDS)
    {
        dst.copy_from_slice(&gx_state::facts::to_words(facts));
    }
    bit
}

/// The pre-batch facts word of object `old` (D-ARCH1): phase 2's record when
/// the batch moved it (the move clears the word, CR 400.7), else the slot's.
#[inline(always)]
pub(super) fn facts_before<G: EmitStore + ?Sized>(g: &mut G, old: u32, before: Before<'_>) -> u64 {
    let si = ObjRef::from_u32(old).slot as usize;
    {
        let r = g.regions();
        if gx_state::store::resolve(r.slots, ObjRef::from_u32(old)).is_some() {
            return r.facts.get(si).copied().unwrap_or(0);
        }
    }
    // A departed object: its word is phase 2's when the batch carried any, else
    // zero (the move cleared it, CR 400.7).
    if !before.0.any_facts {
        return 0;
    }
    crate::act::lki::BeforeRow::find(before.0.before(), before.1, old).map_or(0, |b| b.facts())
}

pub(super) fn stage<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    p: &Pending,
    (from, event_subject, live_unattach): (u8, u32, bool),
    before: Before<'_>,
) -> Staged {
    let mut s = Staged {
        w: [0; TRIG_RECORD_WORDS + 2 * (TRIG_LKI_WORDS + gx_state::facts::WORDS)],
        cause: 0,
        attacked: attacked_before(before, p.source),
    };
    bytes_to_words(&pending_to_bytes(p), &mut s.w);
    let moved = |g: &mut G, r: u32| r != 0 && slot_of(g, r).is_none();
    let mut at = TRIG_RECORD_WORDS;
    if p.subject == event_subject && (moved(g, p.subject) || live_unattach) {
        let facts = facts_before(g, p.subject, before);
        let img = lki_image(g, d, p.subject, from, before);
        s.cause |= pbit::SUBJECT_LKI;
        let bit = put_image(&mut s.w, at, img, facts, pbit::SUBJECT_FACTS);
        s.cause |= bit;
        at += TRIG_LKI_WORDS + if bit != 0 { gx_state::facts::WORDS } else { 0 };
        if p.source == p.subject {
            s.cause |= pbit::SOURCE_IS_SUBJECT;
            return s;
        }
    }
    if let Some((img, facts)) = left_source(g, d, p, before) {
        s.cause |= pbit::SOURCE_LKI;
        let bit = put_image(&mut s.w, at, img, facts, pbit::SOURCE_FACTS);
        s.cause |= bit;
    }
    s
}
