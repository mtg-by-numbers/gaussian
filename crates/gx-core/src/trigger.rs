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
use gx_state::event::{EmitError, EmitStore, Event, EventKind as K, designation, emit, next_batch};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d08_triggers::{Delayed, Pending, TrigEntry};
use gx_state::zone::{self, Cause, status};
use gx_view::chars;
use gx_view::derive::{Buffer, DeriveError, Program, PullCx, Source, ViewId};
use gx_view::trig_index::state_seen;
use gx_view::trig_index::{self, ABILITY_RECORD, Bits, condition, filter, flags};
pub(crate) mod activated;
mod again;
mod attack;
pub(crate) mod becomes_target;
mod daynight;
pub(crate) use again::times;
pub use attack::observe_batch;
pub use group::other_object;
pub(crate) use group::{BESIDE, beside, counts_all, named_giver};
mod carry;
mod subject;
use subject::event_object;
pub(crate) mod cond;
pub(crate) mod dilemma;
mod dmgtrig;
pub(crate) mod expend;
mod group;
pub(crate) mod held;
pub(crate) mod host;
mod image;
pub(crate) mod its_turn;
mod kept;
mod operand;
use crate::act::lki::LeftRows;
use image::{
    Before, attacked_before, facts_before, gone_image, left_source, lki_image, put_image, stage,
};
pub mod inherent;
pub mod initiative;
pub(crate) mod link;
pub use link::{delay, reflexive, reflexive_for, reflexive_group, reflexive_with};
pub mod door;
pub mod keyword;
mod last_removed;
pub(crate) mod layer6;
pub mod madness;
pub mod miracle;
mod observe;
pub(crate) mod player;
pub(crate) mod program;
pub mod rebound;
pub mod repl_reflex;
pub mod room;
pub use observe::condition_holds;
use observe::{Seen, collect, controller_of, event_seat};
mod resolving;
pub mod siege;
pub mod suspend;
pub(crate) mod tapped;
pub use resolving::{Resolved, resolve, still_holds};

/// The rows and matches an ordinary batch's list holds in place: the
/// eight-seat pending area. A longer batch has a [`Spill`] ([`with_matches`]).
pub const MATCHES_INLINE: usize = gx_state::store::n8::PENDING_ROWS;

/// The most rows, and the most matches, one batch phase holds: a batch that
/// moves every permanent of a full board (four event kinds each, 512 objects).
/// Working memory of its own (D2), no layout; not the store's pending rows.
pub const MAX_MATCHES: usize = 2048;

/// Why the observe step stopped.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrigError {
    /// `trig_index` or `chars` could not be pulled.
    Derive(DeriveError),
    /// A `TriggerPend`, `DelayedAdd` or `DelayedEnd` was refused (a full
    /// pending area is a counted capacity stall, never a dropped trigger).
    Emit(EmitError),
    /// Another working buffer is full (a counted stall).
    Full,
    /// The match list of a batch phase, of the given capacity, is full: more
    /// rows or matches than it holds ([`MATCHES_INLINE`] or [`MAX_MATCHES`]).
    Matches(u32),
}

/// The control stack's view of a [`TrigError`]: an emit error as itself
/// (a full pending area is a counted stall), anything else a derive failure.
pub fn step_error(e: TrigError) -> crate::control::StepError {
    match e {
        TrigError::Emit(err) => err.into(),
        TrigError::Matches(cap) => {
            crate::control::StepError::Stall(gx_state::journal::CapacityExceeded {
                what: gx_state::journal::Capacity::Matches,
                need: cap + 1,
                free: cap,
            })
        }
        TrigError::Full => crate::control::StepError::Stall(gx_state::journal::CapacityExceeded {
            what: gx_state::journal::Capacity::Matches,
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
pub use matches::{Matches, Spill, with_matches, with_spill};

pub(crate) fn bits(b: &Bits) -> impl Iterator<Item = usize> + '_ {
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
    attached_of_slot(slots, usize::from(si))
}

/// Live, phased-in host (or player host) of resolved slot `si`; 0 when none.
#[inline]
pub(crate) fn attached_of_slot(
    slots: &[gx_state::store::d01_store_identity_zones::Slot],
    si: usize,
) -> u32 {
    let host = slots.get(si).map_or(0, |s| s.attached);
    // CR 303.4, 701.3a: a player host has no slot to resolve; the atom reads it.
    if gx_state::event::emit::host_seat(host).is_some()
        && !gx_state::mutant::on("curse-trigger-host-unread")
    {
        return host;
    }
    let ok = host != 0
        && gx_state::store::resolve(slots, ObjRef::from_u32(host))
            .and_then(|hi| slots.get(usize::from(hi)))
            .is_some_and(|s| s.status & status::PHASED_OUT == 0);
    if ok { host } else { 0 }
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
    if rows.len() > out.capacity() {
        return Err(TrigError::Matches(out.capacity() as u32));
    }
    let mut any_kicks = false;
    let mut any_facts = false;
    let mut any_attached = false;
    let mut any_kept = 0;
    for (i, (b, ev)) in out.before_for(rows.len()).iter_mut().zip(rows).enumerate() {
        let (mut row, att, kept) = crate::act::lki::BeforeRow::capture(g, ev);
        // CR 121.4: a draw from an empty library draws no card, so nothing
        // triggers on it; `a` is only the proposal here, the library says.
        if kind_of(ev.kind) == Some(K::Draw) && crate::act::resolved(g, rows, i, batch).a == 0 {
            row = row.with_no_card();
        }
        *b = row;
        any_kicks |= row.kicks() != 0 && !crate::act::lki::names_its_card(ev);
        any_facts |= row.facts() != 0;
        any_attached |= att;
        any_kept |= kept;
    }
    out.any_kicks = any_kicks;
    out.any_facts = any_facts;
    out.any_kept = any_kept != 0;
    pcx.pull(&*g, &mut *d, ViewId::TrigIndex)
        .map_err(TrigError::Derive)?;
    out.fresh = gx_view::derive::fresh_or_answered(&*d, ViewId::TrigIndex);
    out.source_pick = pcx.prog.rare() & gx_prog::rare::SOURCE_PICK != 0;
    collect(g, &*d, pcx.prog, rows, batch, true, out)?;
    group::mark_others(&*d, pcx.prog, rows, out)?;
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
    (rows, left): (&[Event], LeftRows<'_>),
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
    observe::collect_new(g, &*d, pcx.prog, rows, batch, m)?;
    if (m.as_slice().iter()).any(|x| x.ctl & group::BATCH_CONT != 0) {
        group::add_later::<J, L, G>(g, d, log, pcx.prog, (m, batch))?;
    }
    pend::<J, L, G>(g, d, log, (rows, left), batch, m)
}

/// The amount of the `Act` row `ev`, `summed` what its match folded of it, 0 for none.
fn act_amount(ev: &Event, summed: u16) -> u32 {
    match ev.cause {
        // CR 509.3e, 509.3g: the declaration of blockers counts the
        // attacker's blockers in `c`, the amount the trigger tests at
        // resolution (`ctx.event_n`).
        act_kind::BLOCKERS_DECLARED => ev.c(),
        // CR 606.4, 603.4: the loyalty counters removed to activate the ability ([`activated::heard`]).
        act_kind::ACTIVATED => ev.c() >> 8,
        // CR 615.13: all the damage one prevention effect prevented, folded in `observe`.
        act_kind::DAMAGE_PREVENTED if summed != 0 => u32::from(summed),
        act_kind::DAMAGE_PREVENTED => ev.b,
        // CR 603.2: the amount recorded with an act of a player: the cards looked at while scrying or
        // surveilling (CR 701.22d, 701.25d), the highest result of a roll.
        cause if act_kind::counts(cause) => ev.b,
        _ => 0,
    }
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
    if e.flags & flags::ONCE_EACH_TURN != 0 && group::grant_key(e).is_none() {
        fl |= pflag::ONCE_EACH_TURN;
    }
    if e.subject_filter & filter::PROGRAM != 0 {
        fl |= pflag::PROGRAM;
    }
    // 03 catalogue: life in `b`, damage in `c`, a count in `c`'s bits 8 up.
    // A count past the row's two bytes saturates, never wraps (F28).
    let amount = match kind_of(ev.kind) {
        // CR 603.2c, 120.3a: a seat's summed damage losses, folded in `observe`.
        Some(K::LoseLife) if x.amount != 0 => u32::from(x.amount),
        Some(K::GainLife | K::LoseLife) => ev.b,
        Some(K::DamageDealt) => ev.c(),
        // CR 603.2c, 608.2h: the sum of the batch's placements on this object.
        Some(K::AddCounters | K::RemoveCounters) if x.amount != 0 => u32::from(x.amount),
        Some(K::AddCounters | K::RemoveCounters) => ev.c() >> 8,
        Some(K::Act) => act_amount(ev, x.amount),
        // CR 706.2: the result of the die.
        Some(K::Chance) => gx_view::repl_index::chance::result(ev),
        // CR 603.10a, 702.37e, 107.3: what the match kept (`carry`: LKI counters, cast/cycle/morph X).
        Some(K::ZoneMove | K::TurnFaceUp) => u32::from(x.amount),
        // CR 701.37c: the X of the ability that made the permanent monstrous.
        Some(K::Designate) if ev.c() & 0xff == u32::from(designation::MONSTROUS) => ev.c() >> 8,
        _ => 0,
    };
    let amount = u16::try_from(amount).unwrap_or(u16::MAX);
    Pending {
        // CR 113.7: an ability given to a spell is the spell's own.
        source: if x.ctl & group::SPELL_SOURCE != 0 && x.subject != 0 {
            x.subject
        } else {
            e.source
        },
        subject: x.subject,
        ability: e.ability,
        amount,
        batch,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        controller: x.ctl & !group::MARKS,
        flags: fl,
        group_at: 0,
        reserve: player::subject_byte(e, ev, x, obj_ctl),
    }
}

/// CR 508.5, 603.7c: a trigger of an attack, of a block, of combat damage or of an attacker that
/// leaves the battlefield keeps the defending
/// player of the attacker it is about ([`Pending::defending`]), for when that attacker is gone or
/// attacks no more by the time the ability asks (CR 113.7a). An attack names the player in its own
/// row; the others read the attacker's.
///
/// Cost: one byte compare for a trigger of any other event; for a zone move, while no attacker has
/// `left` this combat, a test of that.
fn keep_defender<G: EmitStore + ?Sized>(g: &mut G, ev: &Event, left: bool, p: &mut Pending) {
    // Only an ability compiled from text asks for one.
    if p.flags & pflag::PROGRAM == 0 {
        return;
    }
    let seat = match kind_of(ev.kind) {
        Some(K::DeclareAttacker) if ev.c() != 0 => ev.c(),
        Some(K::DeclareAttacker) if ev.b < crate::exec::SEAT_LIMIT => ev.b + 1,
        Some(K::DamageDealt) => row_seat(g, ev.a),
        // CR 508.5, 603.10a: an attacker that leaves the battlefield.
        Some(K::ZoneMove) if left => {
            u32::from(crate::control::combat::defended::defending_of_left(g, ev.a))
        }
        Some(K::Act) if ev.cause == act_kind::BLOCKERS_DECLARED && !drops_defender(ev) => {
            row_seat(g, ev.a)
        }
        _ => return,
    };
    p.set_defending(u8::try_from(seat).unwrap_or(0));
}

/// The defending player of attacker `a`, seat + 1; 0 when it does not attack.
fn row_seat<G: EmitStore + ?Sized>(g: &mut G, a: u32) -> u32 {
    let s = crate::control::combat::defended::defending_of_source(g, a);
    if s == gx_prog::filter::NO_DEFENDING {
        0
    } else {
        u32::from(s) + 1
    }
}

/// Engine points (CR 509.3c, 509.3g): the row of a creature that an effect made blocked, and that
/// of one no creature blocks, keep no defending player.
fn drops_defender(ev: &Event) -> bool {
    if ev.flags() & crate::control::combat::BLOCKERS_CHANGED != 0 {
        return gx_state::mutant::on("become-blocked-saves-no-defender");
    }
    ev.c() == 0 && gx_state::mutant::on("unblocked-keeps-no-defender")
}

/// CR 702.40a: a cast's pending row carries the spells cast this turn by every
/// player through that cast (`ctx.event_n`), so a later one is not in it: the
/// tally of the folded batch, less the casts after this one in the batch.
fn cast_amount<G: EmitStore + ?Sized>(
    g: &mut G,
    ev: &Event,
    at: (&[Event], usize),
    x: &Match,
    p: &mut Pending,
) {
    if ev.kind != K::CastCommitted as u8 || p.amount != 0 {
        return;
    }
    // CR 601.2i, 608.2h: instant/sorcery spells cast before this spell this turn (`carry` stored
    // `count + 1`). Engine point: fall through to every spell cast this turn.
    if x.amount != 0 && !gx_state::mutant::on("cast-before-reads-all-casts") {
        p.amount = x.amount - 1;
        return;
    }
    // CR 107.3e, 601.2b: the X the spell has as it becomes cast. Engine point: the count stands.
    if x.ctl & group::SPELL_X != 0 && !gx_state::mutant::on("cast-x-reads-the-cast-count") {
        p.amount = u16::try_from(cond::source_cast_x(g, x.subject)).unwrap_or(u16::MAX);
        return;
    }
    let col = usize::from(gx_prog::spell::tally::CASTS);
    let all: usize = (g.regions().history.iter())
        .map(|r| usize::from(r.get(col).copied().unwrap_or(0)))
        .sum();
    let later = at.0.iter().skip(at.1 + 1).filter(|e| e.kind == ev.kind);
    p.amount = u16::try_from(all.saturating_sub(later.count())).unwrap_or(u16::MAX);
}

/// Sets `p`'s event player to the player and its amount to the number delayed
/// record `row` keeps, if any (CR 603.7c).
#[cold]
#[inline(never)]
fn kept_player<G: EmitStore + ?Sized>(g: &mut G, row: u16, p: &mut Pending) {
    let Some(r) = g.regions().delayed.get(usize::from(row)).copied() else {
        return;
    };
    // Engine point (CR 603.7c): the kept player is the trigger's controller.
    let kept = match gx_state::mutant::on("delayed-player-is-controller") && r.player != 0 {
        true => r.controller + 1,
        false => r.player,
    };
    if kept != 0 {
        p.set_event_seat(kept);
    }
    if r.number != 0 && !gx_state::mutant::on("delayed-number-forgotten") {
        p.amount = r.number;
    }
}

/// Whether look-back entry `e` matched `ev` on an object that stays on the
/// battlefield: an `Unattach` or host-change `Attach` (CR 603.10c), whose
/// pending row holds the object's LKI with its pre-batch host (608.2h).
fn live_unattach(e: &TrigEntry, ev: &Event) -> bool {
    e.flags & flags::LOOK_BACK != 0 && matches!(kind_of(ev.kind), Some(K::Unattach | K::Attach))
}

/// A grouped damage trigger's summed amount (CR 120.3, 120.10), when the
/// match carries one.
fn damage_amount(ev: &Event, x: &Match, p: &mut Pending) {
    if ev.kind == K::DamageDealt as u8 && x.amount != 0 {
        p.amount = x.amount;
    }
}

/// Engine points (CR 702.24b, 702.46b): a second ability of one source on the
/// same event does not trigger, as if the instances were one.
fn merged_instance(last: &mut u32, source: u32, flag_bits: u8) -> bool {
    let look_back = flag_bits & flags::LOOK_BACK != 0;
    let again = source == *last && source != 0;
    *last = source;
    if !again {
        false
    } else if look_back {
        gx_state::mutant::on("second-dies-instance-merged")
    } else {
        gx_state::mutant::on("second-upkeep-instance-merged")
    }
}

/// Phase 3's tail (and phase 4's emit): one `TriggerPend` per match, in
/// match order, then `DelayedEnd` for a once-only delayed trigger (CR 603.7b).
pub fn pend<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    (rows, left): (&[Event], LeftRows<'_>),
    batch: u16,
    m: &Matches,
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    // Engine point (CR 603.2a): wrong, an event while no player could cast a
    // spell (a step's turn-based actions) triggers nothing.
    if wrong_in_turn_action(g) {
        return Ok(());
    }
    let mut last_source = 0u32;
    // Pending rows change no combat, so one look serves every match.
    let left_combat = gx_state::event::emit::left_rows(g.regions().combatants) != 0;
    for (mi, x) in m.as_slice().iter().enumerate() {
        if x.ctl & group::BATCH_CONT != 0 {
            continue;
        }
        let (e, live_unattach, mut p, ev) = {
            let idx = trig_index::read(&*d).map_err(TrigError::Derive)?;
            let e = idx.entry(x.entry as usize);
            let ev = rows.get(x.row as usize).copied().unwrap_or(Event::ZERO);
            let live_unattach = live_unattach(&e, &ev);
            let obj_ctl = player::event_controller(&*d, &e, &ev, x.subject);
            let mut p = record(&e, &ev, batch, x, obj_ctl);
            if e.flags & flags::DELAYED != 0 {
                kept_player(g, e.row, &mut p);
            }
            // CR 605.4a: the activation runs this row at once, after its ability.
            if x.ctl & group::MANA_NOW != 0 {
                p.flags |= pflag::ONE_SHOT;
            }
            // CR 120.3, 120.10: a grouped damage trigger's summed amount, or an
            // excess-damage trigger's excess, carried on the match.
            damage_amount(&ev, x, &mut p);
            cast_amount(g, &ev, (rows, x.row as usize), x, &mut p);
            keep_defender(g, &ev, left_combat, &mut p);
            (e, live_unattach, p, ev)
        };
        if merged_instance(&mut last_source, p.source, e.flags) {
            continue;
        }
        let named = link::named_of(g, (&e, &ev, x.subject), &mut p);
        // CR 603.7c: a trigger on the event of one object may be about others, which its record holds.
        let is_held = held::is_held(g, &e, &mut p);
        if named != 0 && !is_held || group::other_alone(&e, x) {
            link::pend_named::<J, L, G>(
                g,
                d,
                log,
                (&p, (named, group::kept_other(x.ctl, &ev)), batch),
                (x.from, x.subject, live_unattach, (m, rows, left)),
            )?;
        } else if is_held {
            debug_assert!(
                e.flags & flags::GROUP == 0,
                "delayed record row {} has both HELD and a batch event group (CR 603.7c)",
                e.row
            );
            held::pend::<J, L, G>(
                g,
                d,
                log,
                (&p, e.row, batch),
                (x.from, x.subject, live_unattach, (m, rows, left)),
            )?;
        } else if group::is_grouped(&e, x) {
            let one = (&p, (group::kept_other(x.ctl, &ev), zone::NONE, false));
            group::emit_group::<J, L, G>(g, d, log, (rows, left, batch), (m, mi), one)?;
        } else {
            let s = stage(
                g,
                &*d,
                &p,
                (x.from, x.subject, live_unattach),
                (m, rows, left),
            );
            let ev = s.event(batch);
            kept::emit_pend::<J, L, G>(g, d, log, (ev, &s.w), left, kept::own(&p))?;
        }
        mark_once::<J, L, G>(g, d, log, &e, p.source, batch)?;
        if e.flags & ONE_DELAYED == ONE_DELAYED
            && !is_free(g.regions().delayed_free, usize::from(e.row))
            // Engine point (CR 603.7b): a once held record is not ended when it fires.
            && !(is_held && gx_state::mutant::on("held-not-once"))
        {
            let end = Event::new(K::DelayedEnd, batch).with_c(u32::from(e.row));
            emit::<J, L, G>(g, d, log, &end, &[])?;
            if is_held {
                held::clear_rows::<J, L, G>(g, d, log, e.row, batch)?;
            }
        }
    }
    Ok(())
}

/// The flags of a delayed trigger that ends as it triggers (CR 603.7b): "triggers only once" of a printed
/// ability is no such one.
const ONE_DELAYED: u8 = flags::DELAYED | flags::ONCE;

/// Records that a limited trigger fired on a still-live source: a per-turn `TRIG_ONCE_GRANT` mark for a
/// granted once-each-turn one (CR 113.2c, 602.5c, 400.7), a `TRIG_ONCE_EVER` mark for one that triggers
/// only once (CR 603.2h). A full pool of links is a capacity error of the whole action, never a lost mark.
#[inline]
fn mark_once<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    e: &TrigEntry,
    source: u32,
    batch: u16,
) -> Result<(), TrigError> {
    use crate::marks::link::{TRIG_ONCE_EVER, TRIG_ONCE_GRANT};
    let mark = match group::grant_key(e) {
        Some(key) => Some((TRIG_ONCE_GRANT, key)),
        // Engine point (CR 603.2h): wrong, no mark is kept.
        None if group::is_once_ever(e) && !gx_state::mutant::on("once-ever-forgotten") => {
            Some((TRIG_ONCE_EVER, e.ability))
        }
        None => None,
    };
    if let Some((link, value)) = mark
        && slot_of(g, source).is_some()
    {
        let ev = Event::new(K::LinkSet, batch)
            .with_cause(gx_state::event::emit::LINK_BY_VALUE)
            .with_a(source)
            .with_b(u32::from(link) | (u32::from(value) << 16));
        emit::<J, L, G>(g, d, log, &ev, &[])?;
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

/// Whether the `trig_index` as last built holds a live state entry: one word,
/// no pull. A view not built yet reads as none.
pub fn state_live<D: Buffer + ?Sized>(d: &D) -> bool {
    trig_index::read(d).is_ok_and(|i| i.state_count() != 0)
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
        let again = pcx.prog.has_trigger_again();
        let no_event = Event {
            kind: 0xFF,
            ..Event::ZERO
        };
        let at = Seen {
            ev: &no_event,
            rows: &[],
            subject: 0,
            from: 0,
            ri: 0,
            card: 0,
            pile_comp: 0,
        };
        for i in bits(&idx.live()) {
            let e = idx.entry(i);
            if e.flags & flags::STATE == 0 || program::state_held(g, &e) {
                continue;
            }
            let ctl = controller_of(g, &*d, &e);
            if program::state_holds(g, &*d, pcx.prog, &e, ctl) {
                let match_ = Match {
                    entry: i as u16,
                    row: 0,
                    from: zone::NONE,
                    ctl,
                    subject: 0,
                    amount: 0,
                };
                m.push(match_)?;
                if again {
                    for _ in 0..again::extra(g, d, pcx.prog, &e, &at) {
                        m.push(match_)?;
                    }
                }
            }
        }
    }
    let n = m.as_slice().len() as u16;
    if n != 0 {
        // One batch with its own id (03 "Event batches"; replay, #486).
        let batch = next_batch(g)?;
        pend::<J, L, G>(g, d, log, (&[], LeftRows::default()), batch, &m)?;
    }
    if let Some(f) = gate {
        state_seen::stamp(d, f);
    }
    Ok(n)
}

/// Whether engine point `triggers-only-at-casting-time` (CR 603.2a) is on and
/// a turn-based action's frame is on top (a step beginning, the declarations,
/// combat damage), so no player holds priority. The frames are read only when
/// the point is on.
#[inline(always)]
fn wrong_in_turn_action<G: EmitStore + ?Sized>(g: &mut G) -> bool {
    gx_state::mutant::on("triggers-only-at-casting-time") && in_turn_action(g)
}

#[cold]
fn in_turn_action<G: EmitStore + ?Sized>(g: &mut G) -> bool {
    use crate::control::FrameKind as F;
    let r = g.regions();
    r.control.depth != 0
        && crate::control::frame_at(r.frames, r.control.used, r.control.top).is_some_and(|t| {
            matches!(
                t.kind,
                F::Step | F::DeclareAttackers | F::DeclareBlockers | F::CombatDamage
            )
        })
}
