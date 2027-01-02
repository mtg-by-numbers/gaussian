//! What an object was linked to before the batch that moves it: its host (CR 603.10c),
//! what it was attacking (CR 608.2h, 113.7a), the counters it had (CR 122.2) and what it fought
//! (CR 509.1g), for the triggers the batch makes; and which waiting abilities read what it was
//! attacking.
//!
//! The store keeps what a departed object was attacking only for an ability of that object
//! that reads it (`GET` of `prop::ATTACKED`; `gx_state`'s `spill::attacking`): [`awaited`]
//! asks the abilities that wait as it leaves, [`heard`] those its leaving triggers. For an object
//! of a waiting trigger's event it is kept when that trigger counts those objects by whom they
//! attack ([`pending_counts`], [`stack_counts`]).
//!
//! The counters go with a trigger only when an ability that reads counters triggered on the
//! object or is its own ([`any_kept`]): the trigger is written after the move, which clears
//! them, and an ability that waited already has them from the fold before the move. So do the
//! blockers of an attacker and what a blocker blocked, when an ability of the creature's own
//! triggered in a game with an ability that asks (`rare::FOUGHT`).
//!
//! Cost: one status bit for an object that leaves and is no attacker. The routines are read
//! only for an attacking creature that leaves with an ability of its own waiting or triggering,
//! and for an object with counters, or a creature that fights, whose leaving triggers something.

use gx_prog::filter::{self as pf, prop};
use gx_prog::op::{Arg, Instr, Opcode, next_attack};
use gx_prog::spell::Spell;
use gx_state::event::emit::{
    EmitError, FIGHTS, KeptCells, Regions, attached_to, attacked_kept_unread, combat_attacked,
    kind_of, pflag,
};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{Capacity, CapacityExceeded};
use gx_state::store::{ObjRef, d01_store_identity_zones::Slot};
use gx_state::zone::{self, status};
use gx_view::chars;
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
    /// that reads counters, and what the creatures fought that had a trigger of their own: one entry of
    /// a `TriggerPend` tail each ([`KeptCells::put`], `Regions::put_fought`).
    pub(crate) kept: &'a [u16],
}

/// Words for what one batch keeps: an entry of six kinds, or of six creatures, for as many objects as the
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
    // The same for what is about to enter: any defender will do.
    let next = |i: usize| {
        let o = s.ops.get(i).filter(|o| o.is(Opcode::EnterAttacking));
        o.and_then(|o| Instr::decode(*o).ok())
            .is_some_and(|x| matches!(x.args[2], Arg::Imm(how) if how & next_attack::ANY != 0))
    };
    s.ops.iter().enumerate().any(|(i, o)| {
        o.is(Opcode::Get)
            && Instr::decode(*o).is_ok_and(|x| x.args[2] == Arg::Imm(u16::from(prop::ATTACKED)))
            && !next(i + 1)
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

/// Whether effect `s` counts, or goes through, the objects of its event by whom they attack, or asks
/// one of them, or reads what it attacks (CR 608.2h).
fn counts(s: &Spell<'_>) -> bool {
    s.ops.iter().any(|o| {
        // Engine point (CR 608.2h): wrong, whom the object of the event attacked is not kept.
        let member = o.is(Opcode::Get) && !gx_state::mutant::on("subject-attack-not-kept");
        if member {
            return Instr::decode(*o).is_ok_and(|x| {
                x.args[2] == Arg::Imm(u16::from(prop::ATTACKED)) && matches!(x.args[1], Arg::Reg(_))
            });
        }
        // A test names its one object in a register, whatever its filter says of the event.
        let asks = o.is(Opcode::Test) && !gx_state::mutant::on("asked-attack-not-kept");
        (asks || o.is(Opcode::Count) || o.is(Opcode::ForEachObj))
            && Instr::decode(*o).is_ok_and(|i| match i.args[1] {
                Arg::Imm(k) => (s.consts.get(usize::from(k)..).and_then(pf::Filter::decode))
                    .is_some_and(|f| (asks || f.is_event_group()) && f.reads_attacked()),
                _ => false,
            })
    })
}

/// How many of the objects attached to the permanent in slot `s`, of controller `ctl`, the `COUNT` of an ability
/// of it that waits would find, plus 1: as it leaves, whatever becomes of them after (CR 113.7a, 608.2h). 0 when
/// none asks, or two ask for other numbers: then the record of the objects answers.
#[cold]
pub(super) fn attached_asked<B: ?Sized>(
    r: &Regions<'_, B>,
    (v, prog): (&View<'_>, &dyn Program),
    (si, s, ctl): (usize, &Slot, u8),
) -> u32 {
    let (slot, incarnation) = (si as u16, s.incarnation);
    let source = ObjRef { slot, incarnation }.to_u32();
    let stack = zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).iter();
    let stack = (stack.filter_map(|&i| r.slots.get(usize::from(i))))
        .filter(|x| x.stack_source == source)
        .filter_map(|x| Some((crate::control::resolve::effect_of(prog, x)?, x.controller())));
    let pending = (used_pending(r.pending_free, r.pending.len()).filter_map(|i| r.pending.get(i)))
        .filter(|p| p.source == source && p.flags & pflag::PROGRAM != 0)
        .filter(|p| p.ability & ABILITY_RECORD == 0)
        .filter_map(|p| Some((prog.trigger_by_routine(p.ability)?.effect, p.controller)));
    let mut numbers = (stack.chain(pending)).flat_map(|(effect, controller)| {
        let counts = effect.ops.iter().filter(|o| o.is(Opcode::Count));
        counts.filter_map(move |o| {
            let Ok(Arg::Imm(k)) = Instr::decode(*o).map(|i| i.args[1]) else {
                return None;
            };
            let f = pf::Filter::decode(effect.consts.get(usize::from(k)..)?)?;
            let mut cx = pf::FilterCx::default();
            (cx.controller, cx.source) = (controller, source);
            let passes = |&x: &usize| {
                (r.slots.get(x).zip(chars::get(v, x))).is_some_and(|(a, e)| {
                    a.status & status::PHASED_OUT == 0
                        && pf::test(&f, &chars::candidate(prog, &e, 0, &f, Some(a)), &cx)
                })
            };
            f.counts_attached(controller == ctl)
                .then(|| attached_to(r.slots, si).filter(passes).count() as u32 + 1)
        })
    });
    let n = numbers.next().unwrap_or(0);
    // Engine point (CR 608.2h): wrong, of more than six only six are counted.
    if gx_state::mutant::on("attached-number-stops-at-six") {
        return n.min(7);
    }
    if numbers.all(|k| k == n) { n } else { 0 }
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

/// Whether effect `s` deals damage in a game where a replacement asks for the counters of a source of
/// damage that has left ([`gx_prog::side::WORN_KEPT`]; CR 608.2h, 614.1a).
fn damages(prog: &dyn Program, s: &Spell<'_>) -> bool {
    use Opcode::{DealDamage, DealDamageExcess, DealDamageUnpreventable};
    prog.side_flags() & gx_prog::side::flag(gx_prog::side::WORN_KEPT) != 0
        && (s.ops.iter()).any(|o| {
            [DealDamage, DealDamageExcess, DealDamageUnpreventable]
                .iter()
                .any(|d| o.is(*d))
        })
}

/// The slot of `obj`, when it has counters and an ability that phase 2 matched in `m`, on `obj`
/// or of `obj`, reads counters or deals damage that a replacement may ask them of.
fn counted<B: ?Sized, D: Buffer + ?Sized>(
    r: &Regions<'_, B>,
    d: &D,
    prog: &dyn Program,
    m: &Matches<'_>,
    obj: u32,
) -> Option<Slot> {
    // Engine point (CR 122.2, 603.10a): wrong, an object that left had no counters.
    if gx_state::mutant::on("leaving-counters-not-kept") {
        return None;
    }
    let si = gx_state::store::resolve(r.slots, ObjRef::from_u32(obj))?;
    let s = r.slots.get(usize::from(si)).filter(|s| KeptCells::any(s))?;
    let idx = trig_index::read(d).ok()?;
    m.as_slice()
        .iter()
        .any(|x| {
            let e = idx.entry(usize::from(x.entry));
            let delayed = e.ability & ABILITY_RECORD != 0;
            // Engine point (CR 122.8, 608.2h, 603.7): wrong, delayed triggers drop the leaving object's counters.
            if delayed && gx_state::mutant::on("delayed-leaving-counters-not-kept") {
                return false;
            }
            (e.source == obj || x.subject == obj)
                && (e.subject_filter & filter::PROGRAM != 0 || delayed)
                && prog
                    .trigger_by_routine(e.ability & !ABILITY_RECORD)
                    .is_some_and(|t| reads_counters(&t.effect) || damages(prog, &t.effect))
        })
        .then_some(*s)
}

/// Whether `obj` is an attacker or a blocker, an ability of its own matched in phase 2 (`m`), and
/// some ability of the game asks what its source fights.
fn fought<B: ?Sized, D: Buffer + ?Sized>(
    r: &Regions<'_, B>,
    d: &D,
    prog: &dyn Program,
    m: &Matches<'_>,
    obj: u32,
) -> bool {
    prog.rare() & gx_prog::rare::FOUGHT != 0
        && gx_state::store::resolve(r.slots, ObjRef::from_u32(obj))
            .and_then(|i| r.slots.get(usize::from(i)))
            .is_some_and(|s| s.status & FIGHTS != 0)
        && trig_index::read(d).is_ok_and(|idx| {
            let mut own = m.as_slice().iter();
            own.any(|x| idx.entry(usize::from(x.entry)).source == obj)
        })
}

/// Whether a row moves an object whose counters a trigger of the batch reads, or a creature whose
/// own trigger may ask what it fought.
#[inline]
pub(in crate::act) fn any_kept<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    rows: &[Event],
    m: &Matches<'_>,
) -> bool {
    if !m.any_kept || m.as_slice().is_empty() {
        return false;
    }
    let r = g.regions();
    rows.iter().any(|ev| {
        super::is_object_move(ev)
            && (counted(&r, d, prog, m, ev.a).is_some() || fought(&r, d, prog, m, ev.a))
    })
}

/// [`with_left`]'s `f` with what is kept of the objects that [`any_kept`] found.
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
    let full = EmitError::Capacity(CapacityExceeded {
        what: Capacity::Pool,
        need: 1,
        free: 0,
    });
    for ev in rows.iter().filter(|ev| super::is_object_move(ev)) {
        if let Some(s) = counted(&r, &*d, prog, m, ev.a) {
            let to = kept.get_mut(n..).unwrap_or(&mut []);
            n += KeptCells::put(ev.a, &s, r.counter_spill, to)
                .ok_or(ActError::Trigger(full.into()))?;
        }
        if fought(&r, &*d, prog, m, ev.a) {
            let to = kept.get_mut(n..).unwrap_or(&mut []);
            n += r
                .put_fought(ev.a, to)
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
    (m, keeps): (&mut Matches<'_>, bool),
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
    if keeps {
        return with_kept((g, d, prog), rows, left, m, f);
    }
    let kept = &[];
    f(g, d, m, LeftRows { rows: left, kept })
}
