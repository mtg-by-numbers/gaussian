//! `gx-core::control::activate::question::comes`: the life a player has more or less after damage
//! or a loss of life that a mana ability causes (CR 120.3, 614.1a, 615.5, 616.1).
//!
//! The replacement loop itself is asked ([`crate::replace::phase1`]), which writes nothing to the
//! store: the event is staged, and what it became is read.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "The judge".

use core::iter::once;

use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Ctx as Slot, Instr, Opcode};
use gx_state::event::{Event, EventKind as K, emit::shield_flag, facet};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::Buffer;
use gx_view::repl_index::{self, Bits, flags, program};

use super::exact::Gives;
use super::{Asked, Ctx, GameStore, tap};
use crate::control::combat;
use crate::control::pay::can_pay_life;
use crate::replace::{self, Chosen, Phase1, Rows, SHIELD_ALL};

/// The most ways to order the effects on one event that are tried (CR 616.1).
const WAYS: u32 = 8;

/// The life that `n` damage or loss of life by `op`, of an ability of the object in `slot`, leaves its
/// player `seat` more or less, in the best order of the effects on it; `None` when that is not known,
/// or does not come each time.
pub(super) fn one<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    op: Op,
    n: u16,
) -> Option<i64> {
    let incarnation = cx.g.regions().slots.get(usize::from(slot))?.incarnation;
    let me = ObjRef { slot, incarnation }.to_u32();
    let args = Instr::decode(op).ok()?.args;
    let to = args.get(usize::from(op.is(Opcode::DealDamage)))?;
    let to = match to {
        Arg::Ctx(Slot::Controller) => u32::from(seat),
        Arg::Ctx(Slot::Source) => me,
        _ => return None,
    };
    // Damage by another source is not read.
    if n == u16::MAX || op.is(Opcode::DealDamage) && args.first() != Some(&Arg::Ctx(Slot::Source)) {
        return None;
    }
    let ev = if op.is(Opcode::DealDamage) {
        let ev = Event::new(K::DamageDealt, 0).with_a(me).with_b(to);
        ev.with_c(n.into())
    } else {
        Event::lose_life(0, seat, n.into(), me)
    };
    dry(cx, seat, ev, i64::max)
}

/// The life that `seat` has more when an ability of the object in `slot` gives `gives`; `None` where
/// that is not known, hangs on the order that a player picks, or is not all that comes of it.
pub(in super::super) fn gained<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    gives: Gives,
) -> Option<i64> {
    let r = cx.g.regions();
    let seats = r.n as u8;
    let incarnation = r.slots.get(usize::from(slot))?.incarnation;
    let life = r.seats.get(usize::from(seat))?.life;
    // CR 119.4, 119.8: one who can pay no life can't pay with this either.
    if !can_pay_life(cx, seat, life.min(1)) {
        return Some(0);
    }
    if gives == Gives::default() || !tap::watched(cx, K::GainLife) {
        return Some(gives.own.into());
    }
    if conditional(cx) {
        return None;
    }
    let me = ObjRef { slot, incarnation }.to_u32();
    let same = |a, b| if a == b { a } else { i64::from(i32::MIN) };
    let mut life = 0;
    for p in 0..seats {
        let n = if p == seat { gives.own } else { gives.others };
        if n != 0 {
            life += dry(cx, seat, Event::gain_life(0, p, n, me), same)?;
        }
    }
    Some(life)
}

/// The life that `ev` leaves `seat` more or less: over every order of the effects on it, which
/// `seat` chooses, what `of` keeps.
fn dry<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    ev: Event,
    of: fn(i64, i64) -> i64,
) -> Option<i64> {
    let mut rows = replace::take_rows(&mut cx.env.derive.work).ok()?;
    let got = each(cx, seat, (ev, of), &mut rows);
    cx.env.derive.work.put_repl(rows.into_buf());
    got
}

/// Whether what the abilities of `a` give `seat` is sure to come, and their costs take the life they
/// name: nothing on the battlefield could turn off with a tap or with other life (CR 611.3a, 614.1),
/// and no effect changes a payment of life (CR 119.4, 118.3b).
pub(super) fn steady<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    a: &Asked,
) -> bool {
    // Engine point (wrong): what gives life now does so after every tap and at any life.
    let holds = gx_state::mutant::on("judge-gain-is-taken-to-last");
    if !holds && (a.conditions.0 || combat::turns_off(cx) || conditional(cx)) {
        return false;
    }
    // Engine point (wrong): a payment of life takes what it names.
    if !tap::watched(cx, K::LoseLife) || gx_state::mutant::on("judge-gain-pays-costs-as-named") {
        return true;
    }
    // The first is for what the play itself costs: no ability here pays it.
    once(None).chain(a.life_costs().map(Some)).all(|cost| {
        let slot = cost.and_then(|(s, _)| cx.g.regions().slots.get(usize::from(s)).zip(Some(s)));
        let by = slot.map_or(0, |(s, slot)| {
            let incarnation = s.incarnation;
            ObjRef { slot, incarnation }.to_u32()
        });
        let n = cost.map_or(1, |(_, n)| n);
        let ev = Event::lose_life(0, seat, n.into(), by);
        dry(cx, seat, ev, i64::min) == Some(-i64::from(n))
    })
}

/// Whether a replacement effect of a permanent applies only under a condition, or to objects by what
/// a tap, combat or a counter changes (CR 611.3a, 614.1).
fn conditional<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    let (v, prog, r) = (cx.d.view(), cx.env.derive.prog, cx.g.regions());
    let field = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
    field.iter().any(|&slot| {
        let at = usize::from(slot);
        let face = r.slots.get(at);
        let face = face
            .and_then(|s| chars::ability_face(prog, chars::copies(v.ce_orders), s, v.chars, at));
        face.is_some_and(|(card, face)| {
            let moves = |f| {
                let f = program::row(f).and_then(|k| prog.repl_filter(card, face, k));
                let reads = facet::TAPPED | facet::COMBAT | facet::COUNTERS;
                f.is_some_and(|f| f.self_reads & reads != 0)
            };
            let on = K::DamageDealt.mask() | K::LoseLife.mask() | K::GainLife.mask();
            let defs = prog.repl_defs(card, face).iter();
            defs.filter(|d| d.kind.mask() & on != 0).any(|d| {
                program::cond_row(d.affected).is_some() || moves(d.affected) || moves(d.source)
            })
        })
    })
}

/// [`dry`] in the buffer `rows`.
fn each<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (ev, of): (Event, fn(i64, i64) -> i64),
    rows: &mut Rows<'_>,
) -> Option<i64> {
    let (mut kept, mut way, mut ways) = (None, 0, 1);
    while way < ways {
        (rows.n, rows.result) = (0, 0);
        rows.push(ev).ok()?;
        ways = ways.max(settle(cx, seat, way, rows)?);
        // Cards that come instead of life are not told.
        let life = |r: &Event| matches!(r.event_kind(), Some(K::GainLife | K::LoseLife));
        if ev.event_kind() == Some(K::GainLife) && !rows.rows().iter().all(life) {
            return None;
        }
        let life = read(cx, seat, rows)?;
        kept = Some(kept.map_or(life, |k| of(k, life)));
        way += 1;
    }
    kept
}

/// Replaces `rows` to the end, taking at each choice the effect that `way` names; how many ways
/// there are at least. `None` past [`WAYS`], or when the choice is another's or can be declined.
fn settle<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    mut way: u32,
    rows: &mut Rows<'_>,
) -> Option<u32> {
    let (mut ways, mut at, mut chosen) = (1, 0, None);
    loop {
        let env = &mut cx.env.derive;
        match replace::phase1(&mut *cx.g, &mut *cx.d, env, rows, at, chosen).ok()? {
            Phase1::Done => return Some(ways),
            Phase1::Choose {
                cursor,
                cand,
                own_cand: false,
                decider,
            } if decider == seat => {
                let n = repl_index::count(&cand).max(1);
                ways *= n;
                let idx = repl_index::read(&*cx.d).ok()?;
                let i = nth(cand, way % n)?;
                let may = |i| idx.entry(i).flags() & flags::OPTIONAL != 0;
                if ways > WAYS || (0..n).filter_map(|k| nth(cand, k)).any(may) {
                    return None;
                }
                way /= n;
                at = cursor;
                chosen = Some(Chosen {
                    entry: i as u16,
                    amount: 0,
                });
            }
            Phase1::Choose { .. } | Phase1::Ahead { .. } => return None,
        }
    }
}

/// The member of `set` after `k` others.
fn nth(mut set: Bits, k: u32) -> Option<usize> {
    for _ in 0..k {
        let i = repl_index::first(&set)?;
        repl_index::remove(&mut set, i);
    }
    repl_index::first(&set)
}

/// The life that the final `rows` leave `seat` more or less; `None` when a shield is used up.
fn read<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    rows: &Rows<'_>,
) -> Option<i64> {
    let mut life = 0;
    for r in rows.rows() {
        match r.event_kind() {
            Some(K::GainLife) if r.seat() == seat => life += i64::from(r.b),
            Some(K::LoseLife) if r.seat() == seat => life -= i64::from(r.b),
            // CR 615.7, 615.8: a shield for some of the damage, or for the next, is there once.
            Some(K::ShieldUse) => {
                let s = cx.g.facts().shields.get(r.c() as usize)?;
                if s.remaining != SHIELD_ALL || s.flags & shield_flag::ONCE != 0 {
                    return None;
                }
            }
            _ => {}
        }
    }
    Some(life)
}
