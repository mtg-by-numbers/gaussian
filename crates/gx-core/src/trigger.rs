//! `gx-core::trigger`: the observe step of `act` and the trigger records.
//!
//! Design: [08-triggers.md](../../../docs/hld/08-triggers.md) ("Observe",
//! "Delayed triggers", "State triggers"); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! - [`look_back`] is phase 2 of D4's batch contract: every member is matched
//!   against the look-back entries of the pre-batch `trig_index`, and the
//!   subject filter reads the pre-batch `chars` (CR 603.10a). Matches go to a
//!   fixed [`Matches`] list, never the store.
//! - [`pend`] runs in phase 3, after the last member is emitted: one
//!   `TriggerPend` per phase-2 match, carrying LKI images of the departed
//!   subject and source (CR 603.3a, 608.2h). Nothing is pulled between phase
//!   2 and the end of phase 3, so `derived` still holds the pre-batch `chars`
//!   and index there: that is the LKI copy.
//! - [`after_write`] is phase 4: the other entries against the new state,
//!   each match a `TriggerPend` at once.
//! - [`delay`], [`reflexive`] and [`check_state`] write delayed records
//!   (CR 603.7), reflexive triggers (603.12) and state triggers (603.8).
//! - [`resolve`] is the Resolve frame's hook for a triggered ability: the
//!   intervening "if" is checked again (CR 603.4), then the effect runs.

use gx_state::event::emit::{
    NO_LKI, TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words, delayed_to_bytes, pend as pbit,
    pending_to_bytes, pflag,
};
use gx_state::event::{EmitError, EmitStore, Event, EventKind as K, bucket, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d08_triggers::{Delayed, Pending, TrigEntry};
use gx_state::zone::{self, Cause, ZoneClass, unpack_dest};
use gx_view::chars;
use gx_view::derive::{Buffer, DeriveError, PullCx, Source, ViewId};
use gx_view::trig_index::{self, ABILITY_RECORD, Bits, TrigIndex, condition, filter, flags};

/// The most matches one batch phase holds: the eight-seat pending area.
pub const MAX_MATCHES: usize = gx_state::store::n8::PENDING_ROWS;

/// Why the observe step stopped.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrigError {
    /// `trig_index` or `chars` could not be pulled.
    Derive(DeriveError),
    /// A `TriggerPend`, `DelayedAdd` or `DelayedEnd` was refused (a full
    /// pending area is a counted capacity stall, never a dropped trigger).
    Emit(EmitError),
    /// More matches in one phase than [`MAX_MATCHES`].
    Full,
}

/// The control stack's view of a [`TrigError`]: an emit error as itself
/// (a full pending area is a counted stall), anything else a derive failure.
pub fn step_error(e: TrigError) -> crate::control::StepError {
    match e {
        TrigError::Emit(err) => err.into(),
        TrigError::Full => crate::control::StepError::Stall(gx_state::journal::CapacityExceeded {
            what: gx_state::journal::Capacity::Record,
            need: MAX_MATCHES as u32 + 1,
            free: MAX_MATCHES as u32,
        }),
        TrigError::Derive(_) => crate::control::StepError::Derive,
    }
}

impl From<EmitError> for TrigError {
    fn from(e: EmitError) -> Self {
        Self::Emit(e)
    }
}

/// One match: entry `entry` of the index matched batch row `row`, whose
/// subject left zone `from`; `ctl` is the controller at the event (603.3a).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Match {
    /// The entry.
    pub entry: u16,
    /// The row of the batch.
    pub row: u16,
    /// The subject's zone before the batch.
    pub from: u8,
    /// The trigger's controller at the event.
    pub ctl: u8,
    /// The event's object: before the batch in phase 2, the new object in phase 4.
    pub subject: u32,
}

/// A fixed list of matches (D2: working memory; never crosses a decision).
pub struct Matches {
    n: usize,
    m: [Match; MAX_MATCHES],
    /// Each batch row's zone before the batch (phase 2 records it, so phase
    /// 4 still knows a member's zone-move class after the write).
    zones: [u8; MAX_MATCHES],
}

impl Matches {
    /// No matches.
    pub const EMPTY: Self = Self {
        n: 0,
        m: [Match {
            entry: 0,
            row: 0,
            from: 0,
            ctl: 0,
            subject: 0,
        }; MAX_MATCHES],
        zones: [zone::NONE; MAX_MATCHES],
    };
    /// The matches so far.
    pub fn as_slice(&self) -> &[Match] {
        self.m.get(..self.n).unwrap_or(&[])
    }
    fn push(&mut self, x: Match) -> Result<(), TrigError> {
        let slot = self.m.get_mut(self.n).ok_or(TrigError::Full)?;
        *slot = x;
        self.n += 1;
        Ok(())
    }
}

fn bits(b: &Bits) -> impl Iterator<Item = usize> + '_ {
    // Ascending, one step per set bit (not 64 tests per word).
    b.iter().enumerate().flat_map(|(w, &x)| {
        let mut m = x;
        core::iter::from_fn(move || {
            if m == 0 {
                return None;
            }
            let i = m.trailing_zeros() as usize;
            m &= m - 1;
            Some(64 * w + i)
        })
    })
}

fn is_free(words: &[u32], i: usize) -> bool {
    words.get(i / 32).is_none_or(|w| w & (1 << (i % 32)) != 0)
}

fn slot_of<G: EmitStore + ?Sized>(g: &mut G, r: u32) -> Option<usize> {
    gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(r)).map(usize::from)
}

/// The zone `ev`'s subject is in now (before the batch, in phase 2).
fn zone_now<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> u8 {
    if ev.event_kind() != Some(K::ZoneMove) {
        return zone::NONE;
    }
    slot_of(g, ev.a)
        .and_then(|si| g.regions().slots.get(si).map(|s| s.zone))
        .unwrap_or(zone::NONE)
}

/// The candidate entries for `ev`: one AND of the kind bit, the class
/// bit for a `ZoneMove`, then its bucket (08 "Per-event cost").
fn candidates<G: EmitStore + ?Sized>(
    g: &mut G,
    idx: &TrigIndex<'_>,
    ev: &Event,
    from: u8,
) -> Option<Bits> {
    let kind = ev.event_kind()?;
    if idx.kinds() & kind.mask() == 0 {
        return None;
    }
    let cl = if kind == K::ZoneMove {
        let n = g.regions().n;
        let c = zone::zone_class(ev.cause, from, unpack_dest(ev.c()).0, n);
        if idx.zq() & (1 << c as u16) == 0 {
            return None;
        }
        c
    } else {
        ZoneClass::Enter
    };
    Some(idx.bucket(bucket::id(kind, cl)))
}

/// The controller of an entry's source (CR 603.3a): the delayed record's
/// controller, or on the battlefield the source's layer-2 controller from
/// `chars` (D12, CR 613.1b; pre-batch in phase 2), else the slot's.
fn controller_of<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    e: &TrigEntry,
) -> u8 {
    if e.flags & flags::DELAYED != 0 {
        return g
            .facts()
            .delayed
            .get(e.row as usize)
            .map_or(0, |d| d.controller);
    }
    let Some(si) = slot_of(g, e.source) else {
        return 0;
    };
    let r = g.regions();
    let bf = zone::battlefield(r.n);
    r.slots.get(si).map_or(0, |s| {
        if s.zone == bf {
            chars::get(&d.view(), si).map_or(s.controller(), |c| c.controller())
        } else {
            s.controller()
        }
    })
}

/// The seat an event names: its seat operand, else the active seat (a
/// `StepBegin` names the active seat's step, CR 503).
fn event_seat<G: Source + ?Sized>(g: &G, ev: &Event) -> u8 {
    match ev.seat() {
        15 => g.facts().active,
        s => s,
    }
}

/// An event as observed: the row and its object (08 "Observe": `subject(E)`).
struct Seen<'a> {
    ev: &'a Event,
    subject: u32,
}

/// The object a row names: a `ZoneMove`'s object as it was (phase 2) or the
/// new object in the same slot (phase 4, CR 400.7); 0 for other kinds.
fn subject_of<G: EmitStore + ?Sized>(g: &mut G, ev: &Event, back: bool) -> u32 {
    if ev.event_kind() != Some(K::ZoneMove) {
        return 0;
    }
    if back {
        return ev.a;
    }
    let slot = ev.a as u16;
    g.regions().slots.get(slot as usize).map_or(0, |s| {
        ObjRef {
            slot,
            incarnation: s.incarnation,
        }
        .to_u32()
    })
}

/// The subject filter (08 "Observe": `sig_test` and the residual ops).
fn subject_ok<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    e: &TrigEntry,
    at: &Seen<'_>,
    ctl: u8,
) -> bool {
    let ev = at.ev;
    let f = e.subject_filter;
    if f & filter::YOUR_SEAT != 0 && event_seat(g, ev) != ctl {
        return false;
    }
    if f & (filter::CREATURE | filter::YOURS | filter::OTHER | filter::SELF) == 0 {
        return true;
    }
    if ev.event_kind() != Some(K::ZoneMove) {
        return false;
    }
    let same = at.subject == e.source;
    if (f & filter::OTHER != 0 && same) || (f & filter::SELF != 0 && !same) {
        return false;
    }
    let v = d.view();
    let Some(ch) = slot_of(g, at.subject).and_then(|si| chars::get(&v, si)) else {
        return false;
    };
    (f & filter::CREATURE == 0 || chars::types(&ch) & trig_index::TYPE_CREATURE != 0)
        && (f & filter::YOURS == 0 || ch.controller() == ctl)
}

/// Runs condition `c` for controller `ctl` (CR 603.4, 603.8).
pub fn condition_holds<G: Source + ?Sized, D: Buffer + ?Sized>(
    g: &G,
    d: &D,
    c: u16,
    ctl: u8,
) -> bool {
    let f = g.facts();
    match c {
        condition::NONE => true,
        condition::LIFE_10 => f.seats.get(ctl as usize).is_some_and(|s| s.life >= 10),
        condition::NO_CREATURES => {
            // The battlefield's segment, not every slot (W4B-7); a
            // phased-out creature does not exist (CR 702.26b, F15).
            let v = d.view();
            let bf = zone::battlefield(f.n);
            !zone::segment(f.order, f.zones, f.index, bf)
                .iter()
                .any(|&si| {
                    let si = usize::from(si);
                    f.slots
                        .get(si)
                        .is_some_and(|s| s.status & zone::status::PHASED_OUT == 0)
                        && chars::get(&v, si).is_some_and(|ch| {
                            ch.controller() == ctl
                                && chars::types(&ch) & trig_index::TYPE_CREATURE != 0
                        })
                })
        }
        _ => false,
    }
}

/// Whether the pending area or `m` already holds (source, ability) for this
/// batch (CR 603.2c "one or more").
fn batch_seen<G: EmitStore + ?Sized>(
    g: &mut G,
    idx: &TrigIndex<'_>,
    e: &TrigEntry,
    batch: u16,
    m: &Matches,
) -> bool {
    let r = g.regions();
    let pend = r.pending.iter().enumerate().any(|(i, p)| {
        !is_free(r.pending_free, i)
            && p.source == e.source
            && p.ability == e.ability
            && p.batch == batch
    });
    pend || m.as_slice().iter().any(|x| {
        let o = idx.entry(x.entry as usize);
        o.source == e.source && o.ability == e.ability
    })
}

/// One phase's matching over `rows` (08 "Observe"); `back` selects phase 2.
fn collect<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    rows: &[Event],
    batch: u16,
    back: bool,
    out: &mut Matches,
) -> Result<(), TrigError> {
    let idx = trig_index::read(d).map_err(TrigError::Derive)?;
    for (ri, ev) in rows.iter().enumerate() {
        let from = out.zones.get(ri).copied().unwrap_or(zone::NONE);
        let Some(c) = candidates(g, &idx, ev, from) else {
            continue;
        };
        let at = Seen {
            ev,
            subject: subject_of(g, ev, back),
        };
        for i in bits(&c) {
            let e = idx.entry(i);
            if (e.flags & flags::LOOK_BACK != 0) != back {
                continue;
            }
            if let Some(ctl) = test_entry(g, d, &idx, &e, &at, batch, out) {
                out.push(Match {
                    entry: i as u16,
                    row: ri as u16,
                    from,
                    ctl,
                    subject: at.subject,
                })?;
            }
        }
    }
    Ok(())
}

/// The tests after the bucket: qualifier, subject filter, "one or more",
/// a once-only delayed trigger, and the intervening "if" (CR 603.4).
fn test_entry<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    idx: &TrigIndex<'_>,
    e: &TrigEntry,
    at: &Seen<'_>,
    batch: u16,
    m: &Matches,
) -> Option<u8> {
    let ev = at.ev;
    if ev.event_kind() == Some(K::StepBegin)
        && e.qualifier != 0
        && ev.c() + 1 != u32::from(e.qualifier)
    {
        return None;
    }
    let ctl = controller_of(g, d, e);
    if !subject_ok(g, d, e, at, ctl) {
        return None;
    }
    let once = e.flags & (flags::BATCH | flags::ONCE) != 0;
    if once && batch_seen(g, idx, e, batch, m) {
        return None;
    }
    condition_holds(g, d, e.condition, ctl).then_some(ctl)
}

/// Phase 2 (CR 603.10a): pulls `trig_index` and `chars` (still the
/// pre-batch state: phase 1 writes nothing) and matches every member
/// against the look-back entries into `out`.
pub fn look_back<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    batch: u16,
    out: &mut Matches,
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    if rows.len() > MAX_MATCHES {
        return Err(TrigError::Full);
    }
    for (z, ev) in out.zones.iter_mut().zip(rows) {
        *z = zone_now(g, ev);
    }
    pcx.pull(&*g, &mut *d, ViewId::TrigIndex)
        .map_err(TrigError::Derive)?;
    collect(g, &*d, rows, batch, true, out)
}

/// Phase 4: pulls the index and `chars` again and emits one `TriggerPend`
/// per match of the other entries against the new state. `m` is phase 2's
/// list, pended already: it holds each member's zone before the batch, and
/// its matches are replaced by phase 4's (one list per batch, W4B-7).
pub fn after_write<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    batch: u16,
    m: &mut Matches,
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    pcx.pull(&*g, &mut *d, ViewId::TrigIndex)
        .map_err(TrigError::Derive)?;
    m.n = 0;
    collect(g, &*d, rows, batch, false, m)?;
    pend::<J, L, G>(g, d, log, rows, batch, m)
}

/// The staged `TriggerPend` payload: the record, then LKI images.
struct Staged {
    w: [u16; TRIG_RECORD_WORDS + 2 * TRIG_LKI_WORDS],
    cause: u8,
}

/// The LKI image of slot `si` as the batch found it: its pre-batch `chars`
/// entry, still in `derived` during phase 3 (D17), and its zones.
fn lki_image<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    old: u32,
    from: u8,
) -> [u8; Lki::SIZE] {
    let si = ObjRef::from_u32(old).slot as usize;
    let mut rec = Lki::ZERO;
    rec.old = old;
    rec.from = from;
    if let Some(s) = g.regions().slots.get(si) {
        rec.new_ref = ObjRef {
            slot: si as u16,
            incarnation: s.incarnation,
        }
        .to_u32();
        rec.to = s.zone;
        rec.bits_owner = s.bits_owner;
    }
    let v = d.view();
    let at = 48 * si;
    if let Some(src) = v.chars.get(at..at + 48) {
        rec.chars_copy.copy_from_slice(src);
    }
    // The controller as the object last existed (CR 603.10a, 608.2h): the
    // pre-batch `chars` entry's, not the owner the move reset it to (F14).
    if let Some(ch) = chars::get(&v, si) {
        rec.set_controller(ch.controller());
    }
    gx_state::event::emit::lki_to_bytes(&rec)
}

fn stage<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    p: &Pending,
    from: u8,
) -> Staged {
    let mut s = Staged {
        w: [0; TRIG_RECORD_WORDS + 2 * TRIG_LKI_WORDS],
        cause: 0,
    };
    bytes_to_words(&pending_to_bytes(p), &mut s.w);
    let moved = |g: &mut G, r: u32| r != 0 && slot_of(g, r).is_none();
    let mut at = TRIG_RECORD_WORDS;
    if moved(g, p.subject) {
        let img = lki_image(g, d, p.subject, from);
        if let Some(dst) = s.w.get_mut(at..) {
            bytes_to_words(&img, dst);
        }
        at += TRIG_LKI_WORDS;
        s.cause |= pbit::SUBJECT_LKI;
        if p.source == p.subject {
            s.cause |= pbit::SOURCE_IS_SUBJECT;
            return s;
        }
    }
    if p.ability & ABILITY_RECORD == 0 && moved(g, p.source) {
        let bf = zone::battlefield(g.regions().n);
        let img = lki_image(g, d, p.source, bf);
        if let Some(dst) = s.w.get_mut(at..) {
            bytes_to_words(&img, dst);
        }
        s.cause |= pbit::SOURCE_LKI;
    }
    s
}

/// The pending record of match `x` of entry `e` on event `ev`.
pub fn record(e: &TrigEntry, ev: &Event, batch: u16, x: &Match) -> Pending {
    let mut fl = 0;
    if e.flags & flags::OPTIONAL != 0 {
        fl |= pflag::OPTIONAL;
    }
    if e.flags & flags::DELAYED != 0 {
        fl |= pflag::DELAYED;
    }
    if e.flags & flags::STATE != 0 {
        fl |= pflag::STATE;
    }
    // 03 catalogue: life in `b`, damage in `c`, a count in `c`'s bits 8 up
    // (REVIEW-main F14).
    let amount = match ev.event_kind() {
        Some(K::GainLife | K::LoseLife) => ev.b as u16,
        Some(K::DamageDealt) => ev.c() as u16,
        Some(K::AddCounters) => (ev.c() >> 8) as u16,
        _ => 0,
    };
    Pending {
        source: e.source,
        subject: x.subject,
        ability: e.ability,
        amount,
        batch,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        controller: x.ctl,
        flags: fl,
        reserve: 0,
    }
}

/// Phase 3's tail (and phase 4's emit): one `TriggerPend` per match, in
/// match order, then `DelayedEnd` for a once-only delayed trigger (CR 603.7b).
pub fn pend<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    rows: &[Event],
    batch: u16,
    m: &Matches,
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    for x in m.as_slice() {
        let (e, p) = {
            let idx = trig_index::read(&*d).map_err(TrigError::Derive)?;
            let e = idx.entry(x.entry as usize);
            let ev = rows.get(x.row as usize).copied().unwrap_or(Event::ZERO);
            (e, record(&e, &ev, batch, x))
        };
        let s = stage(g, &*d, &p, x.from);
        let ev = Event::new(K::TriggerPend, batch).with_cause(s.cause);
        emit::<J, L, G>(g, d, log, &ev, &s.w)?;
        if e.flags & flags::ONCE != 0 {
            let end = Event::new(K::DelayedEnd, batch).with_c(u32::from(e.row));
            emit::<J, L, G>(g, d, log, &end, &[])?;
        }
    }
    Ok(())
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
/// `routine` of `source` for `ctl` directly, in the same resolution.
pub fn reflexive<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    source: u32,
    routine: u16,
    ctl: u8,
) -> Result<(), TrigError> {
    let p = Pending {
        source,
        subject: 0,
        ability: ABILITY_RECORD | routine,
        amount: 0,
        batch: 0,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        controller: ctl,
        flags: pflag::REFLEXIVE,
        reserve: 0,
    };
    let mut w = [0u16; TRIG_RECORD_WORDS];
    bytes_to_words(&pending_to_bytes(&p), &mut w);
    emit::<J, L, G>(g, d, log, &Event::new(K::TriggerPend, 0), &w)?;
    Ok(())
}

/// Whether (source, ability) has a trigger record with `on_stack` set.
fn on_stack<G: EmitStore + ?Sized>(g: &mut G, source: u32, ability: u16) -> bool {
    let r = g.regions();
    r.trig_records.iter().enumerate().any(|(i, m)| {
        !is_free(r.trig_free, i) && m.source == source && m.ability == ability && m.on_stack() != 0
    })
}

/// State triggers (CR 603.8), when the `Sba` frame is idle: each live state
/// entry whose record has `on_stack` clear and whose condition holds pends
/// once. Returns how many pended.
pub fn check_state<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
) -> Result<u16, TrigError>
where
    G::Derived: Buffer,
{
    pcx.pull(&*g, &mut *d, ViewId::TrigIndex)
        .map_err(TrigError::Derive)?;
    // No live state entry, nothing pends: skip building the match list
    // (sized for the largest layout's pending rows).
    {
        let idx = trig_index::read(&*d).map_err(TrigError::Derive)?;
        if !bits(&idx.live()).any(|i| idx.entry(i).flags & flags::STATE != 0) {
            return Ok(0);
        }
    }
    let mut m = Matches::EMPTY;
    {
        let idx = trig_index::read(&*d).map_err(TrigError::Derive)?;
        for i in bits(&idx.live()) {
            let e = idx.entry(i);
            if e.flags & flags::STATE == 0 || on_stack(g, e.source, e.ability) {
                continue;
            }
            let ctl = controller_of(g, &*d, &e);
            if condition_holds(g, &*d, e.condition, ctl) {
                m.push(Match {
                    entry: i as u16,
                    row: 0,
                    from: zone::NONE,
                    ctl,
                    subject: 0,
                })?;
            }
        }
    }
    let n = m.as_slice().len() as u16;
    pend::<J, L, G>(g, d, log, &[], 0, &m)?;
    Ok(n)
}

/// What [`resolve`] did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Resolved {
    /// The effect ran.
    Done,
    /// The intervening "if" was false: removed, nothing done (CR 603.4).
    Removed,
}

/// The card whose definition a stack ability `source` names (CR 113.7a):
/// the live object's card, compared by incarnation (CR 400.7). A stale
/// ObjRef names the same card while its slot holds the object that moved
/// (the slot keeps its card after a zone change, 01); a slot now holding a
/// stack ability, a new object, gives none (REVIEW-main F15).
fn source_card(slots: &[gx_state::store::d01_store_identity_zones::Slot], source: u32) -> u16 {
    let r = ObjRef::from_u32(source);
    let Some(s) = slots.get(r.slot as usize) else {
        return 0;
    };
    let live = s.incarnation == r.incarnation;
    if live || s.stack_source == 0 {
        s.card
    } else {
        0
    }
}

/// The intervening "if" of the triggered ability on the stack at slot `si`,
/// checked again at resolution (CR 603.4): its source's card definition
/// ([`source_card`]) and its controller.
pub fn still_holds<G: Source + ?Sized, D: Buffer + ?Sized>(g: &G, d: &D, si: usize) -> bool {
    let f = g.facts();
    let Some(obj) = f.slots.get(si) else {
        return false;
    };
    if obj.stack_ability & ABILITY_RECORD != 0 {
        return true;
    }
    let card = source_card(f.slots, obj.stack_source);
    let c = trig_index::stub::def(card, obj.stack_ability).map_or(condition::NONE, |x| x.condition);
    condition_holds(g, d, c, obj.controller())
}

/// The Resolve frame's hook for triggered ability `obj` on the stack:
/// checks the intervening "if" again (CR 603.4); when it holds, the stub
/// effect's events go through `act`; then the ability leaves the stack
/// (`PopStack`, CR 608.2n).
pub fn resolve<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    obj: ObjRef,
) -> Result<Resolved, crate::act::ActError>
where
    G::Derived: Buffer,
{
    let si = obj.slot as usize;
    let holds = still_holds(&*g, &*d, si);
    if holds {
        let mut ev = [Event::ZERO; 8];
        let n = effect(g, si, &mut ev);
        crate::act::act::<J, L, G>(g, d, log, pcx, ev.get(..n).unwrap_or(&[]), &[], &[])?;
    }
    let pop = Event::new(K::PopStack, 0)
        .with_a(obj.to_u32())
        .with_cause(Cause::Resolve as u8);
    let b = gx_state::event::next_batch(g).map_err(crate::act::ActError::Batch)?;
    emit::<J, L, G>(g, d, log, &Event { batch: b, ..pop }, &[])
        .map_err(|err| crate::act::ActError::Emit { row: 0, err })?;
    Ok(if holds {
        Resolved::Done
    } else {
        Resolved::Removed
    })
}

/// The stub effect of the ability at slot `si` as proposed events.
fn effect<G: EmitStore + ?Sized>(g: &mut G, si: usize, out: &mut [Event]) -> usize {
    use trig_index::stub::effect as fx;
    let r = g.regions();
    let n = r
        .seat_fields
        .first()
        .map_or(r.n, |&k| usize::from(k).clamp(1, r.n));
    let Some(obj) = r.slots.get(si).copied() else {
        return 0;
    };
    let card = source_card(r.slots, obj.stack_source);
    let ctl = obj.controller();
    // A seat that left the game is no opponent (CR 800.4a, F15).
    let left = r
        .seat_fields
        .get(core::mem::offset_of!(
            gx_state::store::d13_multiplayer::SeatHeader,
            left
        ))
        .copied()
        .unwrap_or(0);
    let code = trig_index::stub::def(card, obj.stack_ability).map_or(0, |x| x.effect);
    let mut k = 0;
    let mut put = |e: Event| {
        if let Some(x) = out.get_mut(k) {
            *x = e;
            k += 1;
        }
    };
    match code {
        fx::DRAIN_1 => {
            for s in (0..n as u8).filter(|&s| s != ctl && left & (1 << (s & 7)) == 0) {
                put(Event::new(K::LoseLife, 0).with_seat(s).with_b(1));
            }
        }
        fx::GAIN_1 => put(Event::new(K::GainLife, 0).with_seat(ctl).with_b(1)),
        fx::DRAW_1 => put(Event::new(K::Draw, 0).with_seat(ctl)),
        _ => {}
    }
    k
}
