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

use gx_state::event::emit::act_kind;
use gx_state::event::emit::kind_of;
use gx_state::event::emit::{NO_LKI, TRIG_RECORD_WORDS, bytes_to_words, pending_to_bytes, pflag};
use gx_state::event::{EmitError, EmitStore, Event, EventKind as K, bucket, emit, next_batch};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d08_triggers::{Delayed, Pending, TrigEntry};
use gx_state::zone::{self, Cause, ZoneClass, status, unpack_dest};
use gx_view::chars;
use gx_view::derive::{Buffer, DeriveError, Program, PullCx, Source, ViewId};
use gx_view::trig_index::state_seen;
use gx_view::trig_index::{self, ABILITY_RECORD, Bits, TrigIndex, condition, filter, flags};
mod attack;
pub(crate) mod becomes_target;
pub use attack::observe_batch;
mod carry;
mod subject;
use subject::{event_object, subject_of};
pub(crate) mod cond;
mod dmgtrig;
mod group;
mod operand;
use group::{EntryMatch, batch_in_matches, batch_in_pending};
mod image;
use image::{Before, facts_before, lki_image, put_image, stage};
pub mod inherent;
pub(crate) mod link;
pub use link::{delay, reflexive, reflexive_with};
pub mod keyword;
pub(crate) mod layer6;
pub mod madness;
pub(crate) mod player;
pub(crate) mod program;
pub mod rebound;
mod resolving;
pub mod siege;
pub mod suspend;
pub use resolving::{Resolved, resolve, still_holds};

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
        TrigError::Derive(d) => crate::control::derive_error(d),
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
    /// A count the match carries to the pending row's amount: the +1/+1
    /// counters a program trigger's source had as it left (`carry`, CR
    /// 603.10a); 0 otherwise.
    pub amount: u16,
}

mod matches;
pub use matches::Matches;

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

/// The live, phased-in object `source` is attached to now (CR 301.5, 303.4,
/// 702.26b), or 0 when `source` is absent, departed, unattached or its host
/// is gone or phased out.
#[cold]
#[inline(never)]
pub(crate) fn attached_of(
    slots: &[gx_state::store::d01_store_identity_zones::Slot],
    source: u32,
) -> u32 {
    if source == 0 {
        return 0;
    }
    let Some(si) = gx_state::store::resolve(slots, ObjRef::from_u32(source)) else {
        return 0;
    };
    let host = slots.get(usize::from(si)).map_or(0, |s| s.attached);
    let ok = host != 0
        && gx_state::store::resolve(slots, ObjRef::from_u32(host))
            .and_then(|hi| slots.get(usize::from(hi)))
            .is_some_and(|s| s.status & status::PHASED_OUT == 0);
    if ok { host } else { 0 }
}

/// The candidate entries for `ev`: one AND of the kind bit, the class
/// bit for a `ZoneMove`, then its bucket (08 "Per-event cost").
fn candidates<G: EmitStore + ?Sized>(
    g: &mut G,
    idx: &TrigIndex<'_>,
    ev: &Event,
    from: u8,
) -> Option<Bits> {
    let kind = kind_of(ev.kind)?;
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
    /// The events of the batch after `ev`: their folds are already in the
    /// seat tallies (CR 603.2, 119.9).
    later: &'a [Event],
    subject: u32,
    from: u8, // `Match::from`
    /// The row's place in the batch (its `Matches::before` slot).
    ri: usize,
}

/// Whether delayed entry `e`'s event names the object its record follows,
/// when it follows one (CR 603.7c; `link::NAMED`).
fn named_ok<G: Source + ?Sized>(g: &G, e: &TrigEntry, at: &Seen<'_>) -> bool {
    g.facts().delayed.get(e.row as usize).is_none_or(|r| {
        r.flags & link::NAMED == 0
                || r.named == at.subject
                // Engine point (CR 603.7c): any object's event triggers it.
                || gx_state::mutant::on("delayed-named-ignored")
    })
}

/// The subject filter (08 "Observe": `sig_test` and the residual ops).
fn subject_ok<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    e: &TrigEntry,
    at: &Seen<'_>,
    ctl: u8,
) -> bool {
    let ev = at.ev;
    let f = e.subject_filter;
    if f & filter::PROGRAM != 0 {
        // A delayed record's entry names its row's routine past `ABILITY_RECORD`.
        let row = TrigEntry {
            ability: e.ability & !ABILITY_RECORD,
            ..*e
        };
        return program::subject_ok(g, d, prog, &row, at, ctl);
    }
    if f & filter::YOUR_SEAT != 0 && event_seat(g, ev) != ctl {
        return false;
    }
    if f & (filter::CREATURE | filter::YOURS | filter::OTHER | filter::SELF) == 0 {
        return true;
    }
    if kind_of(ev.kind) != Some(K::ZoneMove) {
        return false;
    }
    let same = at.subject == e.source;
    if (f & filter::OTHER != 0 && same) || (f & filter::SELF != 0 && !same) {
        return false;
    }
    if f & filter::SELF != 0 && f & (filter::CREATURE | filter::YOURS) == 0 {
        return true;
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
        // The stack's segment, not every slot (W4B-7, CR 603.8).
        condition::STACK_EMPTY => {
            zone::segment(f.order, f.zones, f.index, zone::stack(f.n)).is_empty()
        }
        _ => false,
    }
}

/// One phase's matching over `rows` (08 "Observe"); `back` selects phase 2.
fn collect<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    rows: &[Event],
    batch: u16,
    back: bool,
    out: &mut Matches,
) -> Result<(), TrigError> {
    let idx = trig_index::read(d).map_err(TrigError::Derive)?;
    for (ri, ev) in rows.iter().enumerate() {
        let from = out.before().get(ri).map_or(zone::NONE, |b| b.zone());
        let Some(c) = candidates(g, &idx, ev, from) else {
            continue;
        };
        let at = Seen {
            ev,
            later: rows.get(ri + 1..).unwrap_or(&[]),
            subject: subject_of(g, ev, back),
            from,
            ri,
        };
        for i in bits(&c) {
            let e = idx.entry(i);
            if (e.flags & flags::LOOK_BACK != 0) != back {
                continue;
            }
            match test_entry(g, d, prog, (&idx, &e), &at, batch, out) {
                EntryMatch::Leader(ctl) => {
                    // CR 603.2, 510.2: a per-recipient damage row's later
                    // occurrence to the same recipient joins its leader, and a
                    // damage row's "that creature" is the object its entry tests
                    // (CR 603.2, 120.3).
                    let (cont, subject) = if ev.kind == K::DamageDealt as u8 {
                        (
                            dmgtrig::continues(prog, (&e, i as u16), rows, ev, out),
                            if e.flags & flags::GROUP != 0 {
                                dmgtrig::subject(prog, &e, ev)
                            } else {
                                at.subject
                            },
                        )
                    } else if e.flags & flags::GROUP != 0
                        && ev.cause == gx_state::event::emit::act_kind::BLOCKERS_DECLARED
                        && gx_state::mutant::on("blocked-group-unnamed")
                    {
                        // Engine point (CR 509.3c, 603.2): the declaration of blockers
                        // names no attacker for its group.
                        (false, 0)
                    } else if ev.kind == K::StepBegin as u8 && e.flags & flags::GROUP != 0 {
                        // CR 303.4, 603.2: a step row about the controller of the
                        // enchanted object reads that object as "that creature".
                        (false, subject::step_host(g, &e))
                    } else {
                        (false, at.subject)
                    };
                    let m = Match {
                        entry: i as u16,
                        row: ri as u16,
                        from,
                        ctl: if cont { ctl | group::BATCH_CONT } else { ctl },
                        subject,
                        amount: if back { carry::amount(g, &e, &at) } else { 0 },
                    };
                    out.push(m)?;
                    // Engine point (CR 702.29d): a cycled card's discard matches twice.
                    if gx_state::mutant::on("cycled-discard-triggers-twice")
                        && ev.flags() & gx_state::event::emit::CYCLED != 0
                    {
                        out.push(m)?;
                    }
                }
                EntryMatch::GroupMember(ctl) => {
                    group::append_continuation(
                        &idx, out, i as u16, ri as u16, from, ctl, at.subject,
                    )?;
                }
                EntryMatch::None => {}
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
    prog: &dyn Program,
    (idx, e): (&TrigIndex<'_>, &TrigEntry),
    at: &Seen<'_>,
    batch: u16,
    m: &Matches,
) -> EntryMatch {
    let ev = at.ev;
    if kind_of(ev.kind) == Some(K::StepBegin)
        && e.qualifier != 0
        && ev.c() + 1 != u32::from(e.qualifier)
    {
        return EntryMatch::None;
    }
    // CR 121.4: a draw from an empty library draws no card, so
    // nothing triggers; the row itself stays for 704.5b and draw replacements.
    if kind_of(ev.kind) == Some(K::Draw) && m.before().get(at.ri).is_some_and(|b| b.no_card()) {
        return EntryMatch::None;
    }
    // CR 122.1a: a counters row's qualifier is the counter kind it hears
    // (`gx-view::trig_index::program_entry`), never a step id.
    if kind_of(ev.kind) == Some(K::AddCounters)
        && e.qualifier != 0
        && ev.c() & 0xff != u32::from(e.qualifier)
    {
        return EntryMatch::None;
    }
    // CR 603.2h: a once-each-turn row that fired this turn is spent (once a batch below).
    if e.flags & flags::ONCE_EACH_TURN != 0 {
        let turn = turn_no(g);
        if turn != 0 && last_turn(g, e.source, e.ability) == Some(turn) {
            return EntryMatch::None;
        }
    }
    if e.flags & flags::DELAYED != 0 && !named_ok(g, e, at) {
        return EntryMatch::None;
    }
    let ctl = controller_of(g, d, e);
    if !subject_ok(g, d, prog, e, at, ctl) {
        return EntryMatch::None;
    }
    let is_batch = e.flags & flags::BATCH != 0 && !gx_state::mutant::on("batch-trigger-per-event");
    let is_once = e.flags & flags::ONCE != 0;
    if is_batch || is_once || e.flags & flags::ONCE_EACH_TURN != 0 {
        if batch_in_pending(g, e, batch) {
            return EntryMatch::None;
        }
        if batch_in_matches(idx, e, m) {
            return if e.flags & flags::GROUP != 0 && !is_once {
                EntryMatch::GroupMember(ctl)
            } else {
                EntryMatch::None
            };
        }
    }
    if condition_holds(g, d, e.condition, ctl) {
        EntryMatch::Leader(ctl)
    } else {
        EntryMatch::None
    }
}

/// Phase 2 (CR 603.10a): pulls `trig_index` and `chars` (still the
/// pre-batch state: phase 1 writes nothing) and matches every member
/// against the look-back entries into `out`. Reports whether any `ZoneMove`
/// row's pre-batch slot had an attachment link (`attached != ObjRef::NONE`).
pub fn look_back<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    batch: u16,
    out: &mut Matches,
) -> Result<bool, TrigError>
where
    G::Derived: Buffer,
{
    if rows.len() > MAX_MATCHES {
        return Err(TrigError::Full);
    }
    let mut any_kicks = false;
    let mut any_facts = false;
    let mut any_attached = false;
    for (i, (b, ev)) in out.before_for(rows.len()).iter_mut().zip(rows).enumerate() {
        let (mut row, att) = crate::act::lki::BeforeRow::capture(g, ev);
        // CR 121.4: a draw from an empty library draws no card, so nothing
        // triggers on it; `a` is only the proposal here, the library says.
        if kind_of(ev.kind) == Some(K::Draw) && crate::act::resolved(g, rows, i, batch).a == 0 {
            row = row.with_no_card();
        }
        *b = row;
        any_kicks |= row.kicks() != 0;
        any_facts |= row.facts() != 0;
        any_attached |= att;
    }
    out.any_kicks = any_kicks;
    out.any_facts = any_facts;
    pcx.pull(&*g, &mut *d, ViewId::TrigIndex)
        .map_err(TrigError::Derive)?;
    out.fresh = gx_view::derive::fresh_by_mask(&*d, ViewId::TrigIndex);
    collect(g, &*d, pcx.prog, rows, batch, true, out)?;
    Ok(any_attached)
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
    (rows, hosts): (&[Event], &[u32]),
    batch: u16,
    m: &mut Matches,
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    if pcx.prog.has_ascend() {
        crate::control::ascend::grant_before_triggers::<J, L, G>(g, d, log, pcx, batch)?;
    }
    // CR 603.6b: the probe reads the characteristics the entered permanent has
    // on the battlefield, so the view is refreshed first.
    if !gx_state::mutant::on("after-write-stale-view") {
        pcx.pull(&*g, &mut *d, ViewId::TrigIndex)
            .map_err(TrigError::Derive)?;
    }
    m.n = 0;
    collect(g, &*d, pcx.prog, rows, batch, false, m)?;
    pend::<J, L, G>(g, d, log, (rows, hosts), batch, m)
}

/// The pending record of match `x` of entry `e` on event `ev`; `obj_ctl` is
/// the seat of the player an object event names ([`player::event_controller`]).
pub fn record(e: &TrigEntry, ev: &Event, batch: u16, x: &Match, obj_ctl: u8) -> Pending {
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
    if e.flags & flags::ONCE_EACH_TURN != 0 {
        fl |= pflag::ONCE_EACH_TURN;
    }
    if e.subject_filter & filter::PROGRAM != 0 {
        fl |= pflag::PROGRAM;
    }
    // 03 catalogue: life in `b`, damage in `c`, a count in `c`'s bits 8 up.
    // A count past the row's two bytes saturates, never wraps (F28).
    let amount = match kind_of(ev.kind) {
        Some(K::GainLife | K::LoseLife) => ev.b,
        Some(K::DamageDealt) => ev.c(),
        Some(K::AddCounters) => ev.c() >> 8,
        // CR 509.3e, 509.3g: the declaration of blockers counts the
        // attacker's blockers in `c`, the amount the trigger tests at
        // resolution (`ctx.event_n`).
        Some(K::Act) if ev.cause == act_kind::BLOCKERS_DECLARED => ev.c(),
        // CR 603.10a: what the look-back match kept (`carry`).
        Some(K::ZoneMove) => u32::from(x.amount),
        _ => 0,
    };
    let amount = u16::try_from(amount).unwrap_or(u16::MAX);
    Pending {
        source: e.source,
        subject: x.subject,
        ability: e.ability,
        amount,
        batch,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        controller: x.ctl & !group::BATCH_CONT,
        flags: fl,
        group_at: 0,
        reserve: player::subject_byte(e, ev, x, obj_ctl),
    }
}

/// Whether look-back entry `e` matched `ev` on an object that stays on the
/// battlefield: an `Unattach` or host-change `Attach` (CR 603.10c), whose
/// pending row holds the object's LKI with its pre-batch host (608.2h).
fn live_unattach(e: &TrigEntry, ev: &Event) -> bool {
    e.flags & flags::LOOK_BACK != 0 && matches!(kind_of(ev.kind), Some(K::Unattach | K::Attach))
}

/// Phase 3's tail (and phase 4's emit): one `TriggerPend` per match, in
/// match order, then `DelayedEnd` for a once-only delayed trigger (CR 603.7b).
pub fn pend<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    (rows, hosts): (&[Event], &[u32]),
    batch: u16,
    m: &Matches,
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    for (mi, x) in m.as_slice().iter().enumerate() {
        if x.ctl & group::BATCH_CONT != 0 {
            continue;
        }
        let (e, live_unattach, mut p) = {
            let idx = trig_index::read(&*d).map_err(TrigError::Derive)?;
            let e = idx.entry(x.entry as usize);
            let ev = rows.get(x.row as usize).copied().unwrap_or(Event::ZERO);
            let live_unattach = live_unattach(&e, &ev);
            let obj_ctl = player::event_controller(&*d, &e, &ev);
            let mut p = record(&e, &ev, batch, x, obj_ctl);
            // CR 120.3: a per-recipient damage trigger's amount is the group's sum.
            if ev.kind == K::DamageDealt as u8 {
                let n = dmgtrig::amount(rows, m, mi, x);
                p.amount = u16::try_from(n).unwrap_or(u16::MAX);
            }
            (e, live_unattach, p)
        };
        let named = link::named_of(g, &e, &mut p);
        if named != 0 {
            link::pend_named::<J, L, G>(
                g,
                d,
                log,
                (&p, named, batch),
                (x.from, x.subject, live_unattach, (m, rows, hosts)),
            )?;
        } else if e.flags & flags::GROUP != 0 && x.subject != 0 {
            group::emit_grouped::<J, L, G>(g, d, log, (rows, hosts, batch), (m, mi), &p)?;
        } else {
            let s = stage(
                g,
                &*d,
                &p,
                (x.from, x.subject, live_unattach),
                (m, rows, hosts),
            );
            let ev = Event::new(K::TriggerPend, batch).with_cause(s.cause);
            emit::<J, L, G>(g, d, log, &ev, &s.w)?;
        }
        if e.flags & flags::ONCE != 0 {
            let end = Event::new(K::DelayedEnd, batch).with_c(u32::from(e.row));
            emit::<J, L, G>(g, d, log, &end, &[])?;
        }
    }
    Ok(())
}

/// Whether (source, ability) has a trigger record with `on_stack` set.
fn on_stack<G: EmitStore + ?Sized>(g: &mut G, source: u32, ability: u16) -> bool {
    let r = g.regions();
    r.trig_records.iter().enumerate().any(|(i, m)| {
        !is_free(r.trig_free, i) && m.source == source && m.ability == ability && m.on_stack() != 0
    })
}

/// The current turn number, as a trigger record's `last_turn` holds it
/// (15 bits; 0 before the first turn).
fn turn_no<G: EmitStore + ?Sized>(g: &mut G) -> u16 {
    (g.regions().turn_plan.turn_no & u32::from(u16::MAX >> 1)) as u16
}

/// The turn (source, ability) last triggered, from its trigger record
/// (CR 603.2h); `None` when it has no record.
fn last_turn<G: EmitStore + ?Sized>(g: &mut G, source: u32, ability: u16) -> Option<u16> {
    let r = g.regions();
    r.trig_records.iter().enumerate().find_map(|(i, m)| {
        (!is_free(r.trig_free, i) && m.source == source && m.ability == ability)
            .then(|| m.last_turn())
    })
}

/// State triggers (CR 603.8), when the `Sba` frame is idle: each live state
/// entry whose record has `on_stack` clear and whose condition holds pends
/// once. Returns how many pended. Skipped while no facet a condition reads
/// moved since the last check (`state_seen`; 08 "Algorithms").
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
    // No live state entry: one word the build keeps (08 "Data").
    let idx = trig_index::read(&*d).map_err(TrigError::Derive)?;
    if idx.state_count() == 0 {
        return Ok(0);
    }
    let gate = state_seen::read_sets(&*d);
    if gate.is_some_and(|f| state_seen::unchanged(&*d, f)) {
        return Ok(0);
    }
    let mut m = Matches::new();
    {
        for i in bits(&idx.live()) {
            let e = idx.entry(i);
            if e.flags & flags::STATE == 0 || program::state_held(g, &e) {
                continue;
            }
            let ctl = controller_of(g, &*d, &e);
            if program::state_holds(g, &*d, pcx.prog, &e, ctl) {
                m.push(Match {
                    entry: i as u16,
                    row: 0,
                    from: zone::NONE,
                    ctl,
                    subject: 0,
                    amount: 0,
                })?;
            }
        }
    }
    let n = m.as_slice().len() as u16;
    if n != 0 {
        // One batch with its own id (03 "Event batches"; replay, #486).
        let batch = next_batch(g)?;
        pend::<J, L, G>(g, d, log, (&[], &[]), batch, &m)?;
    }
    if let Some(f) = gate {
        state_seen::stamp(d, f);
    }
    Ok(n)
}
