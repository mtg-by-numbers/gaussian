//! Pre-batch event-group LKI snapshots for live members of pending triggers and
//! stack triggered abilities that leave their zone before resolution
//! (CR 608.2h, 400.7, 400.7e; #1398 item 18).
//!
//! A member that phases out is captured the same way (CR 702.26b), and again each time it departs after that:
//! the new image takes the place of the old one.
//!
//! Cost: [`group_watching`] is called only when a batch has a `ZoneMove`, a `PushSpell` or a `PhaseOut` and
//! either the stack is non-empty or a pending trigger exists, and returns
//! `false` immediately unless some pending row has `group_at != 0` or some
//! stack triggered ability holds a group handle in `choices`.

use gx_state::event::emit::{
    Regions, TRIG_LKI_WORDS, ability_group_whole, bytes_to_words, group_lki_cause, kind_of,
    lki_to_bytes,
};
use gx_state::event::{EmitStore, Event, EventKind as K, emit, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::zone;
use gx_view::derive::{Buffer, Program, View};

use super::pending::{LkiWords, has_pending, used_pending};
use super::target::Packed;
use super::{canon_chars, is_object_move, left};
use crate::act::ActError;

/// The event-group members of one batch that are captured before it, each once however many triggers wait for
/// it. Those past it are captured one at a time as the batch is written ([`emit_rest`]).
pub(super) const MAX_GROUP_SNAPS: usize = 64;

/// One departing live event-group member and its staged `Lki` image words
/// (CR 608.2h; the words carry its facts word with it, D-ARCH1). [`emit_group_snaps`]
/// finds the triggers that wait for it.
#[derive(Clone, Copy)]
pub(in crate::act) struct GroupSnap {
    old: u32,
    lki_words: LkiWords,
    /// Whether the words carry the member's facts word (D-ARCH1).
    facts: bool,
    /// Whether the member is a spell or ability that an ability of the program copies:
    /// its row keeps its image too (CR 608.2h, 707.10).
    spell: bool,
    /// Whether a trigger that waits counts the objects of its event by whom they attack: the row
    /// keeps what the member was attacking (CR 608.2h).
    attacked: bool,
}

impl GroupSnap {
    pub(super) const ZERO: Self = Self {
        old: 0,
        lki_words: [0; TRIG_LKI_WORDS + gx_state::facts::WORDS],
        facts: false,
        spell: false,
        attacked: false,
    };
}

/// Whether the group `(group_at, has_lki)` waits for `obj`: it holds the live object, or an image of it from
/// when it phased out, or the image of an ability of `obj` that has no row of its source yet. In the second case
/// what is last known of it is how it is now, if it has phased in since (CR 113.7a, 608.2h, 702.26d).
#[inline]
fn group_has<B: ?Sized>(r: &Regions<'_, B>, (group_at, has_lki): (u16, bool), obj: ObjRef) -> bool {
    if obj.incarnation == 0 {
        return false;
    }
    let Some((first, count)) = stack_word::run(group_at) else {
        return false;
    };
    let image = |t: ObjRef| {
        t.incarnation == 0
            && (has_lki && renewed(r, usize::from(t.slot), obj)
                || emit::lki_awaits(r.slots, r.lki, r.lki_free, r.lki_spill, t, obj))
    };
    r.targets
        .get(first..first + count)
        .is_some_and(|run| run.iter().any(|&t| t == obj || image(t)))
}

/// Whether a new image of the departing `obj` takes the place of the one in `row` ([`emit::image_renewed`]).
fn renewed<B: ?Sized>(r: &Regions<'_, B>, row: usize, obj: ObjRef) -> bool {
    (r.lki.get(row)).is_some_and(|l| emit::image_renewed(r.slots, l, obj))
}

/// Reports `(pending_has_group, stack_has_group)` for the current store state.
fn group_holders<B: ?Sized>(r: &Regions<'_, B>, stack: &[u16], pending_any: bool) -> (bool, bool) {
    let pend = pending_any
        && used_pending(r.pending_free, r.pending.len())
            .any(|row| r.pending.get(row).is_some_and(|p| p.group_at != 0));
    let stk = !stack.is_empty()
        && stack.iter().any(|&slot| {
            let si = usize::from(slot);
            r.slots
                .get(si)
                .is_some_and(|s| s.stack_source != 0 && s.choice_at != 0)
                && ability_group_whole(r.slots, r.choices, si).is_some()
        });
    (pend, stk)
}

/// Whether any pending trigger or stack triggered ability holds an event group.
pub(super) fn has_any_group<B: ?Sized>(
    r: &Regions<'_, B>,
    stack: &[u16],
    pending_any: bool,
) -> bool {
    let (pend, stk) = group_holders(r, stack, pending_any);
    pend || stk
}

/// Whether `ev` counters an ability (CR 701.6a, 113.9). No other way off the stack is read
/// afterwards: one that resolves is on top, so nothing that waits is about it, and one that
/// ceases to exist left with its controller or with the whole stack (CR 800.4a, 725.1b).
#[inline]
pub(super) fn counters_ability(ev: &Event) -> bool {
    kind_of(ev.kind) == Some(K::PopStack)
        && ev.a != 0
        && ev.cause == zone::Cause::Counter as u8
        // Engine point (CR 608.2h, 118.12a; wrong): nothing is known of it afterwards.
        && !gx_state::mutant::on("gone-ability-unknown")
}

/// Whether `ev` phases a permanent out: from then on it is treated as though it did not exist, so a
/// trigger about it reads it as it last was (CR 702.26b, 608.2h). It is still the same object: its
/// row's `old` names it, and once it has phased in again it is found by that
/// ([`here`](super::read::here); CR 702.26d).
#[inline]
pub(super) fn phases_out(ev: &Event) -> bool {
    // Engine point (CR 608.2h, 702.26b; wrong): nothing is known of it.
    kind_of(ev.kind) == Some(K::PhaseOut) && !gx_state::mutant::on("phased-out-member-unknown")
}

/// Whether `ev` casts a card: it leaves the zone where a trigger is about it for the stack (CR 400.7, 601.2a).
#[inline]
pub(super) fn casts(ev: &Event) -> bool {
    // Engine point (CR 608.2h, 400.7; wrong): nothing is known of it afterwards.
    kind_of(ev.kind) == Some(K::PushSpell) && !gx_state::mutant::on("cast-member-unknown")
}

/// Whether `ev` takes its object out of what a waiting trigger can look at.
#[inline]
pub(super) fn departs(ev: &Event) -> bool {
    is_object_move(ev) || counters_ability(ev) || phases_out(ev) || casts(ev)
}

/// Whether any `ZoneMove`, cast, phasing out or [countered ability](counters_ability) in `rows` is a live member
/// (`incarnation != 0`) of a pending trigger's or stack triggered ability's event group.
#[cold]
#[inline(never)]
pub(super) fn group_watching<B: ?Sized>(
    r: &Regions<'_, B>,
    stack: &[u16],
    pending_any: bool,
    rows: &[Event],
) -> bool {
    let (pend, stk) = group_holders(r, stack, pending_any);
    if !pend && !stk {
        return false;
    }
    rows.iter().any(|ev| {
        if !departs(ev) {
            return false;
        }
        let obj = ObjRef::from_u32(ev.a);
        (pend
            && used_pending(r.pending_free, r.pending.len())
                .any(|row| waits_for(r, pending_group(r, row, None), obj)))
            || (stk
                && stack
                    .iter()
                    .any(|&slot| waits_for(r, stack_group(r, slot, None), obj)))
    })
}

/// Builds the staged `Lki` image words of departing event-group member
/// `p` before `ZoneMove` `ev` runs, with canonical `chars` bytes and
/// `new_ref = 0` so a forward trigger never tracks the member into its new
/// public zone (CR 400.7e, 608.2h, 702.33d), and its facts word when it has one
/// (D-ARCH1).
pub(super) fn pack_group_lki(ev: &Event, p: &Packed<'_>) -> (LkiWords, bool) {
    let mut rec = Lki::ZERO;
    rec.old = ev.a;
    rec.from = p.slot.zone;
    rec.to = if is_object_move(ev) {
        zone::unpack_dest(ev.c()).0
    } else if kind_of(ev.kind) == Some(K::PhaseOut) {
        p.slot.zone // It goes to no other zone (CR 702.26d).
    } else {
        zone::NONE
    };
    // CR 400.7e: forward-trigger group members departing after the trigger
    // event must NOT track into their new public zone.
    rec.new_ref = ObjRef::NONE.to_u32();
    rec.bits_owner = p.slot.bits_owner;
    rec.attached = p.host;
    rec.chars_copy.copy_from_slice(p.raw);
    canon_chars(&mut rec.chars_copy, p.kept);
    rec.set_controller(p.ctl);
    let mut words = [0u16; TRIG_LKI_WORDS + gx_state::facts::WORDS];
    bytes_to_words(&lki_to_bytes(&rec), &mut words);
    words[TRIG_LKI_WORDS..].copy_from_slice(&gx_state::facts::to_words(p.facts));
    (words, p.facts != 0)
}

/// Whether the group of a trigger, or none, waits for what is last known of `obj` ([`group_has`]).
fn waits_for<B: ?Sized>(r: &Regions<'_, B>, group: Option<(u16, bool)>, obj: ObjRef) -> bool {
    group.is_some_and(|group| group_has(r, group, obj))
}

/// Whether seat `s` is out of the game. A trigger of theirs that waits, or that is on the stack below
/// one that resolves, ends in the batch that takes their objects along (CR 800.4a, 800.4d): nothing
/// asks it about them any more.
fn out<B: ?Sized>(r: &Regions<'_, B>, s: u8) -> bool {
    let at = core::mem::offset_of!(gx_state::store::d13_multiplayer::SeatHeader, left);
    let left = r.header.seat_fields.get(at).copied().unwrap_or(0);
    left & 1u8.checked_shl(u32::from(s)).unwrap_or(0) != 0
}

/// The program, for a batch in which more members leave than [`MAX_GROUP_SNAPS`]: an ability that then
/// [asks nothing](asks_nothing) of its objects waits for nothing. `None`: every ability is taken to ask.
type Wide<'a> = Option<&'a dyn Program>;

/// Whether nothing reads what the objects of the event of the triggered ability `routine` last were (CR 608.2h): it
/// only does something to them, no "if" is asked again as it resolves (CR 603.4), and no choice of a source of damage
/// can look for what an ability is about (CR 609.7a).
#[cold]
#[inline(never)]
fn asks_nothing(prog: &dyn Program, routine: u16) -> bool {
    routine & gx_view::trig_index::ABILITY_RECORD == 0
        && prog.rare() & gx_prog::rare::SOURCE_PICK == 0
        && prog.trigger_cond(routine).kind == gx_prog::spell::cond::NONE
        && (prog.trigger_by_routine(routine)).is_some_and(|t| gx_prog::spell::only_acts(&t.effect))
}

/// The group of the used pending row `row`, and whether it holds images, if it has one that is still read. An "until" return is no
/// trigger: it is done after its controller left (CR 610.3).
fn pending_group<B: ?Sized>(r: &Regions<'_, B>, row: usize, wide: Wide<'_>) -> Option<(u16, bool)> {
    let p = r.pending.get(row)?;
    if let Some(prog) = wide
        && p.flags & (emit::pflag::PROGRAM | emit::pflag::ONE_SHOT) == emit::pflag::PROGRAM
        && asks_nothing(prog, p.ability)
    {
        return None;
    }
    let once = p.flags & emit::pflag::ONE_SHOT != 0;
    (p.group_at != 0 && (once || !out(r, p.controller & 15)))
        .then_some((p.group_at, p.flags & emit::pflag::GROUP_LKI != 0))
}

/// The group of the ability in stack slot `slot`, and whether it holds images, if it has one that is still read. The one on top may be
/// resolving, and then it goes on (CR 608.2m).
fn stack_group<B: ?Sized>(r: &Regions<'_, B>, slot: u16, wide: Wide<'_>) -> Option<(u16, bool)> {
    let stack = zone::segment(r.order, r.zones, r.index, zone::stack(r.n));
    let s = r.slots.get(usize::from(slot))?;
    if stack.last() != Some(&slot) && out(r, s.controller()) {
        return None;
    }
    if let Some(prog) = wide
        && s.cast_flags
            & (gx_state::event::push_ability::ACTIVATED | gx_state::event::push_ability::PROGRAM)
            == gx_state::event::push_ability::PROGRAM
        && asks_nothing(prog, s.stack_ability)
    {
        return None;
    }
    ability_group_whole(r.slots, r.choices, usize::from(slot))
}

/// Appends one `GroupSnap` for live moving object `ev.a` when the event group of a pending trigger or
/// of a triggered ability on the stack holds it. `false`: `out` has no room for it.
pub(super) fn record_group<B: ?Sized>(
    r: &Regions<'_, B>,
    stack: &[u16],
    (pending_any, prog, v, wide): (bool, &dyn Program, &View<'_>, Wide<'_>),
    ev: &Event,
    p: &Packed<'_>,
    out: &mut [GroupSnap],
    n: &mut usize,
) -> bool {
    let obj = ObjRef::from_u32(ev.a);
    let pends = pending_any
        && used_pending(r.pending_free, r.pending.len())
            .any(|row| waits_for(r, pending_group(r, row, wide), obj));
    if !pends && !(stack.iter()).any(|&slot| waits_for(r, stack_group(r, slot, wide), obj)) {
        return true;
    }
    if out.iter().take(*n).any(|x| x.old == ev.a) {
        return true;
    }
    let Some(room) = out.get_mut(*n) else {
        return false;
    };
    let (lki_words, facts) = pack_group_lki(ev, p);
    *room = GroupSnap {
        old: ev.a,
        lki_words,
        facts,
        // A spell or an activated ability on the stack, in a program that copies one: one test, no walk.
        spell: prog.has_spell_copy()
            && (p.slot.stack_source == 0
                || p.slot.cast_flags & gx_state::event::push_ability::ACTIVATED != 0)
            && p.slot.zone == zone::stack(r.n),
        attacked: left::attacks_no_battle(r, v, ev.a)
            && ((pending_any
                && used_pending(r.pending_free, r.pending.len()).any(|row| {
                    waits_for(r, pending_group(r, row, wide), obj)
                        && left::pending_counts(r, prog, row)
                }))
                || stack.iter().any(|&slot| {
                    waits_for(r, stack_group(r, slot, wide), obj)
                        && left::stack_counts(r, prog, slot)
                })),
    };
    *n += 1;
    true
}

/// The members of a batch with more than [`MAX_GROUP_SNAPS`], one at a time: each is captured and told to its triggers
/// before the next is read. An ability that [asks nothing](asks_nothing) of them is told nothing, so any number may
/// leave while such abilities wait.
///
/// Limit, for abilities that ask: a game of four players has room for 80 members that entered this turn, one entry each of the pool of
/// extra facts (`gx-state`'s `triggers/spill.rs`), and for 96 looks at all (`LKI_ROWS`). Past either the batch
/// is a counted capacity stall.
#[cold]
#[inline(never)]
pub(super) fn emit_rest<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    rows: &[Event],
    (prog, batch): (&dyn Program, u16),
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    // Engine point (CR 608.2h): wrong, nothing is known of the members of such a batch.
    if gx_state::mutant::on("wide-departure-forgets-the-rest") {
        return Ok(());
    }
    for ev in rows {
        if !departs(ev) {
            continue;
        }
        let (mut one, mut n) = ([GroupSnap::ZERO], 0);
        {
            let v = d.view();
            let (r, (piles, _)) = g.regions_piles();
            let stack = zone::segment(r.order, r.zones, r.index, zone::stack(r.n));
            let holders = (
                has_pending(r.pending.len(), r.pending_free),
                prog,
                &v,
                Some(prog),
            );
            if let Some(p) = super::packed(&r, (&v, prog, piles), ev, true) {
                record_group(&r, stack, holders, ev, &p, &mut one, &mut n);
            }
        }
        emit_group_snaps::<J, L, G>(g, d, log, one.get(..n).unwrap_or(&[]), (batch, Some(prog)))?;
    }
    Ok(())
}

/// Emits `GroupLki` for every captured event-group member and each trigger whose group holds it, the
/// pending ones first, inside the batch's undo guard, after `snaps.stack` (a stack ability's source row and its group
/// word are separate storage, so the order only keeps the two event runs alike)
/// and before the batch's `ZoneMove` rows run. An event takes the member out of one group only and moves
/// nothing, so the triggers are read again for each.
pub(super) fn emit_group_snaps<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    groups: &[GroupSnap],
    (batch, wide): (u16, Wide<'_>),
) -> Result<(), ActError> {
    for gs in groups {
        let obj = ObjRef::from_u32(gs.old);
        let cause = if gs.facts { group_lki_cause::FACTS } else { 0 }
            | if gs.spell { group_lki_cause::SPELL } else { 0 }
            | if gs.attacked {
                group_lki_cause::ATTACKED
            } else {
                0
            };
        let n = TRIG_LKI_WORDS + if gs.facts { gx_state::facts::WORDS } else { 0 };
        let words = gs.lki_words.get(..n).unwrap_or(&gs.lki_words);
        // Engine point (CR 603.2c, 608.2h): wrong, only the first trigger that waits is told.
        let one = gx_state::mutant::on("leaving-member-told-to-one-trigger");
        let mut told = false;
        let mut from = 0;
        loop {
            let r = g.regions();
            let row = used_pending(r.pending_free, r.pending.len())
                .find(|&row| row >= from && waits_for(&r, pending_group(&r, row, wide), obj));
            let Some(row) = row.filter(|_| !(one && told)) else {
                break;
            };
            let ev = Event::new(K::GroupLki, batch)
                .with_cause(group_lki_cause::PENDING | cause)
                .with_c(row as u32);
            emit::<J, L, G>(g, d, log, &ev, words).map_err(|err| ActError::Emit { row: 0, err })?;
            (told, from) = (true, row + 1);
        }
        let mut from = 0;
        loop {
            let r = g.regions();
            let stack = zone::segment(r.order, r.zones, r.index, zone::stack(r.n));
            let mut rest = stack.iter().enumerate().skip(from);
            let next = rest.find(|&(_, &slot)| waits_for(&r, stack_group(&r, slot, wide), obj));
            let Some((k, &slot)) = next.filter(|_| !(one && told)) else {
                break;
            };
            let incarnation = r.slots.get(usize::from(slot)).map_or(0, |s| s.incarnation);
            let ev = Event::new(K::GroupLki, batch)
                .with_cause(group_lki_cause::STACK | cause)
                .with_b(ObjRef { slot, incarnation }.to_u32());
            emit::<J, L, G>(g, d, log, &ev, words).map_err(|err| ActError::Emit { row: 0, err })?;
            (told, from) = (true, k + 1);
        }
    }
    Ok(())
}
