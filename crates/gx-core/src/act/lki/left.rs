//! What an object was linked to before the batch that moves it: its host (CR 603.10c),
//! what it was attacking (CR 608.2h, 113.7a) and the counters it had (CR 122.2), for the
//! triggers the batch makes; and which waiting abilities read what it was attacking.
//!
//! The store keeps what a departed object was attacking only for an ability of that object
//! that reads it (`GET` of `prop::ATTACKED`; `gx_state`'s `spill::attacking`): [`awaited`]
//! asks the abilities that wait as it leaves, [`heard`] those its leaving triggers. For an object
//! of a waiting trigger's event it is kept when that trigger counts those objects by whom they
//! attack ([`pending_counts`], [`stack_counts`]).
//!
//! The counters go with a trigger only when an ability that reads counters triggered on the
//! object or is its own ([`any_counted`]): the trigger is written after the move, which clears
//! them, and an ability that waited already has them from the fold before the move.
//!
//! Cost: one status bit for an object that leaves and is no attacker. The routines are read
//! only for an attacking creature that leaves with an ability of its own waiting or triggering,
//! and for an object with counters whose leaving triggers something.

use gx_prog::filter::{self as pf, prop};
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::spell::Spell;
use gx_state::event::emit::{
    EmitError, KeptCells, Regions, attacked_kept_unread, combat_attacked, kind_of, pflag,
};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{Capacity, CapacityExceeded};
use gx_state::store::{ObjRef, d01_store_identity_zones::Slot};
use gx_state::zone::status;
use gx_view::derive::{Buffer, Program, View};
use gx_view::trig_index::{self, ABILITY_RECORD, filter};

use super::pending::used_pending;
use crate::act::ActError;
use crate::trigger::Matches;

/// One batch row's object as it was before the batch.
#[derive(Clone, Copy)]
pub struct Left {
    /// The host it was attached to, 0 for none.
    pub(crate) host: u32,
    /// What it was attacking, plus 1, when an ability its leaving triggers reads it; else 0.
    pub(crate) attacked: u32,
}

/// What a batch's objects were before it.
#[derive(Clone, Copy, Default)]
pub struct LeftRows<'a> {
    /// One a row; none when no object of the batch had a link.
    pub(crate) rows: &'a [Left],
    /// The counters of the objects that left with some and whose leaving triggered an ability
    /// that reads counters: one entry of a `TriggerPend` tail each ([`KeptCells::put`]).
    pub(crate) kept: &'a [u16],
}

/// Words for the counters one batch keeps: an entry of six kinds for as many objects as the
/// last-known spill pool of the largest store has entries. The rows of one batch hold less in a
/// full pool, so it is the pool that ends first.
pub(crate) const KEPT_TAIL: usize = gx_state::store::n8::S / 8 * 15;

/// Whether effect `s` reads what an object is attacking and does something else when it does
/// not know. A creature put onto the battlefield attacking, for which the text has a defender of
/// its own at hand and its controller then chooses (CR 508.4), is no such read: two
/// `ENTER_ATTACKING` of one object follow it.
fn reads(s: &Spell<'_>) -> bool {
    let enters = |i: usize| {
        s.ops
            .get(i)
            .filter(|o| o.is(Opcode::EnterAttacking))
            .and_then(|o| Instr::decode(*o).ok())
            .map(|i| i.args[0])
    };
    s.ops.iter().enumerate().any(|(i, o)| {
        o.is(Opcode::Get)
            && Instr::decode(*o).is_ok_and(|x| x.args[2] == Arg::Imm(u16::from(prop::ATTACKED)))
            && (enters(i + 1).is_none() || enters(i + 1) != enters(i + 2))
    })
}

/// [`reads`] of the triggered ability whose routine is `ability`.
fn trigger_reads(prog: &dyn Program, ability: u16) -> bool {
    ability & ABILITY_RECORD == 0
        && prog
            .trigger_by_routine(ability)
            .is_some_and(|t| reads(&t.effect))
}

/// Whether effect `s` counts, or goes through, the objects of its event by whom they attack
/// (CR 608.2h).
fn counts(s: &Spell<'_>) -> bool {
    s.ops.iter().any(|o| {
        (o.is(Opcode::Count) || o.is(Opcode::ForEachObj))
            && Instr::decode(*o).is_ok_and(|i| match i.args[1] {
                Arg::Imm(k) => (s.consts.get(usize::from(k)..).and_then(pf::Filter::decode))
                    .is_some_and(|f| f.is_event_group() && f.reads_attacked()),
                _ => false,
            })
    })
}

/// Whether the ability of the used pending row `row` reads whom the objects of its event attack.
pub(super) fn pending_counts<B: ?Sized>(
    r: &Regions<'_, B>,
    prog: &dyn Program,
    row: usize,
) -> bool {
    r.pending.get(row).is_some_and(|p| {
        p.flags & pflag::PROGRAM != 0
            && p.ability & ABILITY_RECORD == 0
            && prog
                .trigger_by_routine(p.ability)
                .is_some_and(|t| counts(&t.effect))
    })
}

/// Whether the ability in stack slot `slot` reads whom the objects of its event attack.
pub(super) fn stack_counts<B: ?Sized>(r: &Regions<'_, B>, prog: &dyn Program, slot: u16) -> bool {
    r.slots
        .get(usize::from(slot))
        .and_then(|s| crate::control::resolve::effect_of(prog, s))
        .is_some_and(|s| counts(&s))
}

/// Whether attacking creature `obj` attacks a player or a planeswalker now: a battle is neither
/// (CR 310.8).
pub(super) fn attacks_no_battle<B: ?Sized>(r: &Regions<'_, B>, v: &View<'_>, obj: u32) -> bool {
    attacks(r, obj)
        && combat_attacked(r, obj).checked_sub(1).is_some_and(|t| {
            t < crate::exec::SEAT_LIMIT
                || gx_state::store::resolve(r.slots, ObjRef::from_u32(t))
                    .and_then(|i| gx_view::chars::get(v, usize::from(i)))
                    .is_some_and(|e| {
                        gx_view::chars::types(&e) & crate::control::combat::ty::PLANESWALKER != 0
                    })
        })
}

/// Whether `obj` is on the battlefield and was chosen as an attacker.
fn attacks<B: ?Sized>(r: &Regions<'_, B>, obj: u32) -> bool {
    gx_state::store::resolve(r.slots, ObjRef::from_u32(obj))
        .and_then(|i| r.slots.get(usize::from(i)))
        .is_some_and(|s| s.status & status::ATTACKING != 0)
}

/// Whether a stack ability or pending trigger of attacking creature `obj` reads what it is
/// attacking (CR 113.7a, 608.2h).
pub(super) fn awaited<B: ?Sized>(
    r: &Regions<'_, B>,
    prog: &dyn Program,
    stack: &[u16],
    obj: u32,
) -> bool {
    attacks(r, obj)
        && (attacked_kept_unread()
            || stack.iter().any(|&si| {
                r.slots
                    .get(usize::from(si))
                    .filter(|s| s.stack_source == obj)
                    .and_then(|s| crate::control::resolve::effect_of(prog, s))
                    .is_some_and(|s| reads(&s))
            })
            || used_pending(r.pending_free, r.pending.len()).any(|row| {
                r.pending.get(row).is_some_and(|p| {
                    p.source == obj
                        && p.flags & pflag::PROGRAM != 0
                        && trigger_reads(prog, p.ability)
                })
            }))
}

/// Whether an ability of `obj` that phase 2 matched in `m` reads what `obj` is attacking.
fn heard<D: Buffer + ?Sized>(d: &D, prog: &dyn Program, m: &Matches<'_>, obj: u32) -> bool {
    trig_index::read(d).is_ok_and(|idx| {
        m.as_slice().iter().any(|x| {
            let e = idx.entry(usize::from(x.entry));
            e.source == obj
                && (attacked_kept_unread()
                    || e.subject_filter & filter::PROGRAM != 0 && trigger_reads(prog, e.ability))
        })
    })
}

/// Whether a row moves an attacking creature, one of whose abilities phase 2 matched in `m`
/// and which reads what it is attacking.
#[inline]
pub(in crate::act) fn any_heard<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    rows: &[Event],
    m: &Matches<'_>,
) -> bool {
    if m.as_slice().is_empty() || crate::control::combat::rows(&*g.regions().combat) == 0 {
        return false;
    }
    let r = g.regions();
    rows.iter()
        .any(|ev| super::is_object_move(ev) && attacks(&r, ev.a) && heard(d, prog, m, ev.a))
}

/// Whether effect `s` reads the counters on an object.
fn reads_counters(s: &Spell<'_>) -> bool {
    s.ops.iter().any(|o| {
        o.is(Opcode::CountCounters)
            || o.is(Opcode::AddCounters)
                && Instr::decode(*o)
                    .is_ok_and(|x| x.args[1] == Arg::Imm(crate::exec::KINDS_OF_COUNTER))
    })
}

/// The slot of `obj`, when it has counters and an ability that phase 2 matched in `m`, on `obj`
/// or of `obj`, reads counters.
fn counted<B: ?Sized, D: Buffer + ?Sized>(
    r: &Regions<'_, B>,
    d: &D,
    prog: &dyn Program,
    m: &Matches<'_>,
    obj: u32,
) -> Option<Slot> {
    let si = gx_state::store::resolve(r.slots, ObjRef::from_u32(obj))?;
    let s = r.slots.get(usize::from(si)).filter(|s| KeptCells::any(s))?;
    let idx = trig_index::read(d).ok()?;
    m.as_slice()
        .iter()
        .any(|x| {
            let e = idx.entry(usize::from(x.entry));
            (e.source == obj || x.subject == obj)
                && e.subject_filter & filter::PROGRAM != 0
                && e.ability & ABILITY_RECORD == 0
                && prog
                    .trigger_by_routine(e.ability)
                    .is_some_and(|t| reads_counters(&t.effect))
        })
        .then_some(*s)
}

/// Whether a row moves an object whose counters a trigger of the batch reads.
#[inline]
pub(in crate::act) fn any_counted<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    rows: &[Event],
    m: &Matches<'_>,
) -> bool {
    // Engine point (CR 122.2, 603.10a): wrong, an object that left had no counters.
    if !m.any_counters
        || m.as_slice().is_empty()
        || gx_state::mutant::on("leaving-counters-not-kept")
    {
        return false;
    }
    let r = g.regions();
    rows.iter()
        .any(|ev| super::is_object_move(ev) && counted(&r, d, prog, m, ev.a).is_some())
}

/// [`with_left`]'s `f` with the counters of the objects that [`any_counted`] found.
#[cold]
#[inline(never)]
fn with_kept<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    (g, d, prog): (&mut G, &mut D, &dyn Program),
    rows: &[Event],
    left: &[Left],
    m: &mut Matches<'_>,
    f: impl FnOnce(&mut G, &mut D, &mut Matches<'_>, LeftRows<'_>) -> Result<(), ActError>,
) -> Result<(), ActError> {
    let mut kept = [0u16; KEPT_TAIL];
    let mut n = 0usize;
    let r = g.regions();
    for ev in rows.iter().filter(|ev| super::is_object_move(ev)) {
        if let Some(s) = counted(&r, &*d, prog, m, ev.a) {
            let full = EmitError::Capacity(CapacityExceeded {
                what: Capacity::Pool,
                need: 1,
                free: 0,
            });
            let to = kept.get_mut(n..).unwrap_or(&mut []);
            n += KeptCells::put(ev.a, &s, r.counter_spill, to)
                .ok_or(ActError::Trigger(full.into()))?;
        }
    }
    let kept = kept.get(..n).unwrap_or(&[]);
    f(g, d, m, LeftRows { rows: left, kept })
}

/// Captures, for each row that moves an object or changes what it is attached to, what
/// [`Left`] says, into a cold stack array, and invokes `f` with it. Kept `#[cold]` and
/// `#[inline(never)]` so that a batch with nothing to say pays no stack space and no fill
/// (CR 603.10c, 608.2h).
#[cold]
#[inline(never)]
pub(in crate::act) fn with_left<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    (g, d, prog): (&mut G, &mut D, &dyn Program),
    rows: &[Event],
    (m, counters): (&mut Matches<'_>, bool),
    f: impl FnOnce(&mut G, &mut D, &mut Matches<'_>, LeftRows<'_>) -> Result<(), ActError>,
) -> Result<(), ActError> {
    const NONE: Left = Left {
        host: 0,
        attacked: 0,
    };
    let mut left = [NONE; crate::trigger::MAX_MATCHES];
    {
        let r = g.regions();
        for (dst, ev) in left.iter_mut().zip(rows) {
            let kind = kind_of(ev.kind);
            if !matches!(kind, Some(K::ZoneMove | K::Unattach | K::Attach)) {
                continue;
            }
            let Some(si) = gx_state::store::resolve(r.slots, ObjRef::from_u32(ev.a)) else {
                continue;
            };
            let host = r.slots.get(usize::from(si)).map_or(0, |s| s.attached);
            if host != 0
                && (gx_state::event::emit::host_seat(host).is_some()
                    || gx_state::store::resolve(r.slots, ObjRef::from_u32(host)).is_some())
            {
                dst.host = host;
            }
            if kind == Some(K::ZoneMove) && attacks(&r, ev.a) && heard(&*d, prog, m, ev.a) {
                dst.attacked = combat_attacked(&r, ev.a);
            }
        }
    }
    let n = rows.len().min(crate::trigger::MAX_MATCHES);
    let left = left.get(..n).unwrap_or(&[]);
    if counters {
        return with_kept((g, d, prog), rows, left, m, f);
    }
    let kept = &[];
    f(g, d, m, LeftRows { rows: left, kept })
}
