//! Linking an exiled or phased-out object to a delayed routine (CR 610.3, 610.4).
//!
//! `LINK` packs the creating ability's source into the 16-bit `value` of a
//! `LinkSet` record (`link_tag`), keyed by the delayed routine id in `link`.
//! `DELAY` reads the linked object into `Delayed.named`, sets
//! [`PHASE_UNTIL`] when that object is phased out on the battlefield (CR
//! 610.4a) and consumes the row with `LinkClear`, so `Delayed.named` is the
//! only record of the object: each delayed record owns its own object, and
//! two records of one source and routine never share a row. When such a
//! record fires, [`pend_named`] carries `named` on the `TriggerPend` as a
//! one-member event group; the stack object holds it until `PopStack`, and
//! `control::resolve::linked` reads it into `ctx.event_a` (CR 610.3, 610.4).

use gx_state::event::emit::{
    NO_LKI, TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words, delayed_to_bytes, lki_to_bytes,
    pend as pbit, pending_to_bytes, pflag,
};
use gx_state::event::{EmitStore, Event, EventKind as K, emit, next_batch, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::d08_triggers::{Delayed, Pending, TrigEntry};
use gx_view::derive::{Buffer, Source};
use gx_view::trig_index::{ABILITY_RECORD, flags};

use super::group::RUN_WORDS;
use super::{Before, Matches, TrigError, gone_image, kept, put_image, slot_of, stage};
use crate::act::lki::LeftRows;

/// `Delayed.flags` bit 1: the named permanent phased out "until" this delayed
/// event and must not phase in at its controller's untap step (CR 610.4a).
pub const PHASE_UNTIL: u8 = 2;
/// The record is an "until" return, made by `DELAY` from a link row (CR 610.3).
pub const UNTIL: u8 = 4;
/// Only an event whose object is the record's `named` triggers it: a compiled
/// card's "when that creature dies this turn" (CR 603.7c; `gx_prog::delayed::NAMED`).
pub const NAMED: u8 = 8;
/// `Delayed.flags` bit 4: the record owns held-object rows in the links pool
/// under [`HELD_ID`] with `value == row` (CR 603.7c, 400.7; `trigger::held`).
pub const HELD: u8 = 16;
/// `Delayed.flags` bit 5: the record lasts until its controller's next turn begins
/// or, when it has an `expires` turn (the one it is made in), ends (CR 611.2a, 514.2, 603.7;
/// `gx_prog::delayed::UNTIL_TURN`).
pub const UNTIL_TURN: u8 = 32;
/// `Delayed.flags` bit 6: `Delayed.named_lki` is the last-known row of the object the record keeps
/// (`gx_prog::delayed::KEEP`), not of its source (CR 608.2h).
pub const KEPT: u8 = 64;
/// `Delayed.flags`: what the record follows, its object ([`NAMED`]) or the player it keeps, is what the damage
/// of its event is dealt to (CR 120.3, 603.7c).
pub const DEALT_TO: u8 = 128;
/// The engine link id under which a [`HELD`] delayed record stores each owned
/// object in the links pool (`marks::link::HELD`).
pub const HELD_ID: u16 = crate::marks::link::HELD;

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

/// The link row for a new `Delayed` record, as `(row, owner)`: prefers a
/// matching row whose `owner` is not already `named` by another live delayed
/// record, else the last matching row. `DELAY` clears the row it takes.
pub fn find_for_delay(
    links: &[LinkedAbilityRecord],
    links_free: &[u32],
    delayed: &[Delayed],
    delayed_free: &[u32],
    link: u16,
    value: u16,
) -> Option<(usize, u32)> {
    let mut fallback = None;
    for i in crate::marks::used_rows(links_free, links.len()) {
        let Some(rec) = links.get(i) else {
            continue;
        };
        if rec.link != link || rec.value != value {
            continue;
        }
        fallback = Some((i, rec.owner));
        let claimed = delayed
            .iter()
            .enumerate()
            .any(|(j, d)| used(delayed_free, j) && d.named == rec.owner);
        if !claimed {
            return fallback;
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

/// Consumes link row `row` (CR 610.3): one `LinkClear`, in `DELAY`'s batch.
pub fn clear<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    (row, batch): (usize, u16),
) -> Result<(), TrigError> {
    let clear = Event::new(K::LinkClear, batch).with_c(row as u32);
    emit::<J, L, G>(g, d, log, &clear, &[])?;
    Ok(())
}

/// Whether delayed record `d` is an "until" return that happens by itself: a one-shot effect right
/// after its event, not a triggered ability that waits to trigger (CR 610.3). A return at the
/// beginning of a step is a delayed triggered ability (CR 603.7).
#[inline]
pub(crate) const fn returns_alone(d: &Delayed) -> bool {
    d.flags & UNTIL != 0 && d.kind != K::StepBegin as u8
}

/// The object `rec` names (CR 610.3), setting `p.subject` to it, for its match on event `ev`
/// about `subject`; `0` for a record that names none or a pending row that is not a delayed record's.
/// For a granted trigger whose text names it, the object that gave the trigger, and the row says so
/// (CR 113.10, 201.5a).
#[inline]
pub(super) fn named_of<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    (e, ev, subject): (&TrigEntry, &Event, u32),
    p: &mut Pending,
) -> u32 {
    if e.flags & flags::DELAYED == 0 {
        let Some(giver) = super::group::given_by(g, e) else {
            return 0;
        };
        p.set_giver();
        return giver;
    }
    let d = g.facts().delayed.get(e.row as usize).copied();
    // CR 603.7c, 120.3: a trigger that follows the source of damage and says "that creature" of
    // the damaged one is about the latter, which its match names.
    let damaged = ev.kind == K::DamageDealt as u8 && e.flags & flags::GROUP != 0 && subject != 0;
    let named = d.map_or(0, |d| match d.flags & NAMED != 0 && damaged {
        true => subject,
        false => d.named,
    });
    if named != 0 {
        p.subject = named;
        // CR 610.3, 610.3d: an "until" return is a one-shot effect, never a
        // stack object: `control::trigger::until` runs it with the event's
        // other returns, in one batch. A return at the beginning of a step
        // is a delayed triggered ability (CR 603.7), so it waits as a
        // trigger and its controller orders it (CR 603.3b).
        let step = || gx_state::mutant::on("step-return-is-one-shot");
        if d.is_some_and(|d| returns_alone(&d) || d.flags & UNTIL != 0 && step()) {
            p.flags |= pflag::ONE_SHOT;
        }
    }
    named
}

/// `TriggerPend` of a delayed record that names `named` (CR 610.3, 610.4), of a given ability that
/// names its giver, or of an ability that names its event's `other` object (0 for none; CR 603.2):
/// the words `stage` lays out, then those objects as a live event group
/// (`pend::GROUP`, as `group::emit_group` lays it out), so the stack object
/// holds it through `TriggerPut` and frees it at `PopStack`.
#[cold]
#[inline(never)]
pub(super) fn pend_named<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    (p, (named, other), batch): (&Pending, (u32, u32), u16),
    (from, event_subject, live_unattach, before): (u8, u32, bool, Before<'_>),
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    // CR 603.10c, 608.2h: a named object still on the battlefield after an
    // `Unattach` holds its LKI with the pre-batch host, as on the plain path.
    let s = stage(g, &*d, p, (from, event_subject, live_unattach), before);
    let images = usize::from(s.cause & pbit::SUBJECT_LKI != 0)
        + usize::from(s.cause & pbit::SOURCE_LKI != 0);
    // Each image's facts word follows it when its bit is set (D-ARCH1), as
    // `fold_trigger_pend` reads them before the group count.
    let facts = usize::from(s.cause & pbit::SUBJECT_FACTS != 0)
        + usize::from(s.cause & pbit::SOURCE_FACTS != 0);
    let mut w = [0u16; RUN_WORDS];
    let at = TRIG_RECORD_WORDS + images * TRIG_LKI_WORDS + facts * gx_state::facts::WORDS;
    if let (Some(dst), Some(src)) = (w.get_mut(..at), s.w.get(..at)) {
        dst.copy_from_slice(src);
    }
    // The run's order: a member, the event's other object, the giver ([`Pending::has_giver`]).
    let mut p = *p;
    let run = match p.has_giver() {
        true => [0, other, named],
        false => [named, other, 0],
    };
    if other != 0 {
        p.set_other();
        let mut rec = [0u16; TRIG_RECORD_WORDS];
        bytes_to_words(&pending_to_bytes(&p), &mut rec);
        if let Some(dst) = w.get_mut(..TRIG_RECORD_WORDS) {
            dst.copy_from_slice(&rec);
        }
    }
    let mut end = at + 1;
    for o in run.into_iter().filter(|&o| o != 0) {
        if let Some(dst) = w.get_mut(end..end + 2) {
            dst.copy_from_slice(&[o as u16, (o >> 16) as u16]);
        }
        end += 2;
    }
    if let Some(n) = w.get_mut(at) {
        *n = ((end - at) / 2) as u16;
    }
    let mut cause = s.cause | pbit::GROUP;
    // CR 608.2h: an object that was gone at the event is what it last was; each entry then has an
    // image, an empty one for an object that is there.
    if other != 0 && slot_of(g, other).is_none() {
        let (img, facts) = gone_image(g, &*d, (other, gx_state::zone::NONE), before);
        cause |= pbit::GROUP_LKI | if facts != 0 { pbit::GROUP_FACTS } else { 0 };
        for o in run.into_iter().filter(|&o| o != 0) {
            if o == other {
                put_image(&mut w, end, img, facts, 0);
            }
            end += TRIG_LKI_WORDS
                + if facts != 0 {
                    gx_state::facts::WORDS
                } else {
                    0
                };
        }
    }
    let ev = s.event(batch).with_cause(cause);
    let used = w.get(..end).ok_or(TrigError::Full)?;
    kept::emit_pend::<J, L, G>(g, d, log, (ev, used), before.2, kept::own(&p))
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
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    reflexive_with::<J, L, G>(g, d, log, source, routine, ctl, 0)
}

/// [`reflexive`] whose row carries `amount`, which its routine reads as
/// `ctx.event_n` ("that much", CR 603.12, 107.1b); saturated to the row's two
/// bytes.
pub fn reflexive_with<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    source: u32,
    routine: u16,
    ctl: u8,
    amount: u32,
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    reflexive_for::<J, L, G>(g, d, log, (source, routine, ctl), amount, None)
}

/// [`reflexive_with`] whose trigger also names a player as its event's, which
/// its target filters read as "that player" (CR 603.12, 603.2: the second
/// trigger takes the first one's player).
pub fn reflexive_for<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    ids: (u32, u16, u8),
    amount: u32,
    seat: Option<u8>,
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    reflexive_group::<J, L, G>(g, d, log, ids, amount, (seat, None, &[]))
}

/// [`reflexive_for`] whose trigger also holds `group` as its event group: the object the
/// first trigger's event named, as it last was once it left (CR 608.2h), or those the instruction it follows
/// moved or made, which its routine reads as "that creature" or "those cards" (CR 603.12, 603.2, 608.2c), and
/// keeps `defending` as its defending
/// player (CR 508.5).
pub fn reflexive_group<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    (source, routine, ctl): (u32, u16, u8),
    amount: u32,
    (seat, defending, group): (Option<u8>, Option<u8>, &[u32]),
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    let batch = next_batch(g)?;
    let ids = (source, routine, ctl);
    reflexive_in::<J, L, G>(g, d, log, ids, amount, (seat, defending, group), batch)
}

/// [`reflexive_group`] in the batch `batch` that goes on.
pub(super) fn reflexive_in<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    (source, routine, ctl): (u32, u16, u8),
    amount: u32,
    (seat, defending, group): (Option<u8>, Option<u8>, &[u32]),
    batch: u16,
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    let mut p = Pending {
        source,
        subject: 0,
        ability: ABILITY_RECORD | routine,
        amount: u16::try_from(amount).unwrap_or(u16::MAX),
        batch,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        controller: ctl,
        flags: pflag::REFLEXIVE,
        group_at: 0,
        reserve: 0,
    };
    p.set_event_seat(seat.map_or(0, |s| s + 1));
    p.set_defending(defending.map_or(0, |s| s + 1));
    let mut w = [0u16; TRIG_RECORD_WORDS + 2 * TRIG_LKI_WORDS + 1 + 2 * stack_word::MAX_GROUP];
    bytes_to_words(&pending_to_bytes(&p), &mut w);
    let mut ev = Event::new(K::TriggerPend, batch);
    let mut n = TRIG_RECORD_WORDS;
    if let (Some(img), Some(at)) = (departed(g, d, source), w.get_mut(TRIG_RECORD_WORDS..)) {
        bytes_to_words(&img, at);
        ev = ev.with_cause(pbit::SOURCE_LKI);
        n += TRIG_LKI_WORDS;
    }
    let gone = match group {
        &[o] => departed(g, d, o),
        _ => None,
    };
    // Engine point (CR 608.2h): wrong, nothing is known of an object that has left.
    let forgotten = gone.is_some() && gx_state::mutant::on("reflexive-forgets-what-left");
    if !group.is_empty() && !forgotten {
        // As `pend_named` lays out a live group after the images.
        let len = 1 + 2 * group.len();
        let dst = w.get_mut(n..n + len).ok_or(TrigError::Full)?;
        let half = group.iter().flat_map(|&o| [o as u16, (o >> 16) as u16]);
        for (at, v) in dst
            .iter_mut()
            .zip(core::iter::once(group.len() as u16).chain(half))
        {
            *at = v;
        }
        n += len;
        ev = ev.with_cause(ev.cause | pbit::GROUP);
        if let (Some(img), Some(at)) = (gone, w.get_mut(n..)) {
            bytes_to_words(&img, at);
            ev = ev.with_cause(ev.cause | pbit::GROUP_LKI);
            n += TRIG_LKI_WORDS;
        }
    }
    emit::<J, L, G>(g, d, log, &ev, w.get(..n).ok_or(TrigError::Full)?)?;
    Ok(())
}

/// The `Lki` image a reflexive trigger holds for its source, or for its event's object, when that
/// has left (CR 603.12: same source as the ability that made it), so its
/// target tests find the card the source became (CR 400.7, 603.3d): the row
/// the resolving ability already holds, or that of the source a text behind damage is about, else the object's slot as it is now,
/// when it left during this resolution ("sacrifice this. When you do").
/// `None` while it is [`here`](crate::act::lki::here).
#[cold]
fn departed<G: EmitStore + ?Sized>(
    g: &mut G,
    d: &G::Derived,
    source: u32,
) -> Option<[u8; Lki::SIZE]>
where
    G::Derived: Buffer,
{
    let old = ObjRef::from_u32(source);
    if source == 0 || crate::act::lki::here(g, None, source).is_some() {
        return None;
    }
    // Engine point (CR 608.2h): wrong, the trigger that a text behind damage makes knows the source of it
    // as the card that it became.
    let about = !gx_state::mutant::on("trigger-of-a-text-forgets-the-source");
    let held = crate::act::lki::held_row(g, source).map(|(l, _)| l);
    let held = held.or_else(|| {
        about
            .then(|| crate::act::lki::about_row(g, source))
            .flatten()
    });
    if let Some(l) = held {
        return Some(lki_to_bytes(&l));
    }
    // Only the object the source became by its one move (CR 400.7).
    let next = g
        .regions()
        .slots
        .get(usize::from(old.slot))
        .is_some_and(|s| s.incarnation == gx_state::zone::next_incarnation(old.incarnation));
    if !next {
        return None;
    }
    let bf = gx_state::zone::battlefield(g.regions().n);
    let none = Matches::default();
    Some(super::image::lki_image(
        g,
        d,
        source,
        bf,
        (&none, &[], LeftRows::default()),
    ))
}
