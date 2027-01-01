//! Coin-flip and die-roll replacement routines, mana-cost checks, and frame
//! settlement (CR 705.3, 706.2a, 706.2b, 706.6).

use core::mem::offset_of;
use gx_prog::spell::{GENERIC, Pips};
use gx_state::event::{EmitStore, Event, EventKind as K, Purpose, SourceFlag};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::{ChanceSource, Rng, Xoshiro256};
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::d07_replacement::ReplEntry;
use gx_view::repl_index::{self, Bits, ReplIndex, chance, routine};

use super::{ReplError, Rows, result};
use crate::act::shuffle::ShuffleSource;
use crate::control::{Ctx, FrameKind, FrameRef, GameStore, StepError, activate};
use crate::legal::{Sink, arg_of, class as act_class, code};

pub(super) fn apply<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    at: usize,
    e: &ReplEntry,
    shuf: Option<&dyn ShuffleSource>,
) -> Result<u8, ReplError> {
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let arg = routine::arg(e.routine);
    let put = |rows: &mut Rows<'_>, v| {
        if let Some(r) = rows.ev.get_mut(at) {
            *r = chance::with_result(&ev, v);
        }
        Ok(result::MODIFIED)
    };
    match routine::form(e.routine) {
        routine::DROP if gx_state::mutant::on("ignored-die-still-triggers") => Ok(0),
        routine::DROP => {
            rows.remove(at);
            Ok(result::SKIPPED)
        }
        routine::ADD if ev.cause == Purpose::Coin as u8 => {
            if gx_state::mutant::on("coin-stated-result-ignored") {
                return Ok(0);
            }
            put(rows, u32::from(arg & 1))
        }
        routine::ADD if arg == chance::REROLL_ARG => reroll(g, rows, at, &ev, shuf),
        routine::ADD if arg == chance::EXTRA_KEEP_HIGH_ARG => {
            extra_die_keep_high(g, rows, at, &ev, shuf)
        }
        routine::ADD => {
            let (cur, d) = (chance::result(&ev) as i32, i32::from(arg & 0x3F));
            let v = if arg & 0x40 != 0 { cur - d } else { cur + d };
            put(rows, v as u32)
        }
        _ => Ok(0),
    }
}

fn draw_die<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &Rows<'_>,
    ev: &Event,
    shuf: Option<&dyn ShuffleSource>,
) -> Result<(u32, SourceFlag), ReplError> {
    let err = |_| ReplError::Staging;
    let src = SourceFlag::from_u8(ev.flags()).unwrap_or(SourceFlag::Rng);
    let draw = if src == SourceFlag::Rng {
        let mut r =
            Rng::new(Xoshiro256::from_bytes(&g.regions().header.rng).ok_or(ReplError::Staging)?);
        for p in rows.rows().iter() {
            if p.event_kind() == Some(K::Chance) && p.flags() == SourceFlag::Rng as u8 {
                let purp = Purpose::from_u8(p.cause).ok_or(ReplError::Staging)?;
                r.chance(purp, p.a).map_err(err)?;
            }
        }
        r.chance(Purpose::Die, ev.a).map_err(err)?
    } else {
        shuf.and_then(|s| s.chance(Purpose::Die, ev.a))
            .ok_or(ReplError::Staging)?
    };
    Ok((draw, src))
}

fn reroll<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    at: usize,
    ev: &Event,
    shuf: Option<&dyn ShuffleSource>,
) -> Result<u8, ReplError> {
    let (draw, src) = draw_die(g, rows, ev, shuf)?;
    if let Some(r) = rows.ev.get_mut(at) {
        *r = ev.with_c(chance::SUPERSEDED);
    }
    let next = Event::chance(ev.batch, Purpose::Die, ev.a, draw, src).with_seat(ev.seat());
    rows.insert_child(at, next)?;
    Ok(result::INSTEAD)
}

/// CR 706.2b, 706.6: roll one additional die for the whole roll and ignore the lowest live die.
fn extra_die_keep_high<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    at: usize,
    ev: &Event,
    shuf: Option<&dyn ShuffleSource>,
) -> Result<u8, ReplError> {
    let (draw, src) = draw_die(g, rows, ev, shuf)?;
    let next = Event::chance(ev.batch, Purpose::Die, ev.a, draw, src).with_seat(ev.seat());
    rows.insert_child(at, next)?;
    // Engine point (CR 706.2b): wrong, ignores the highest live die instead of the lowest.
    let drop_high = gx_state::mutant::on("die-extra-keeps-lowest");
    let mut pick: Option<(usize, u32)> = None;
    for (idx, r) in rows.ev.get(..rows.n).unwrap_or(&[]).iter().enumerate() {
        if r.kind != K::Chance as u8
            || r.cause != Purpose::Die as u8
            || r.seat() != ev.seat()
            || r.c() & chance::SUPERSEDED != 0
        {
            continue;
        }
        let v = chance::result(r);
        let better = match pick {
            None => true,
            Some((_, best)) => {
                if drop_high {
                    v > best
                } else {
                    v < best
                }
            }
        };
        if better {
            pick = Some((idx, v));
        }
    }
    if let Some((drop_idx, _)) = pick
        && let Some(r) = rows.ev.get_mut(drop_idx)
    {
        *r = r.with_c(chance::SUPERSEDED);
        return Ok(if drop_idx == at {
            result::INSTEAD
        } else {
            result::MODIFIED
        });
    }
    Ok(result::MODIFIED)
}

fn plan<G: EmitStore + ?Sized>(g: &mut G, seat: u8, cost: u16) -> Option<([u32; 12], [u16; 12])> {
    let cells = crate::mana::pool(g, seat);
    let mut p: Pips = [0; 8];
    p[GENERIC] = cost as u8;
    crate::mana::plan(&cells, &p, 0).map(|t| (cells, t))
}

pub(crate) fn mana_pays<G: EmitStore + ?Sized>(g: &mut G, seat: u8, cost: u16) -> bool {
    cost == 0 || plan(g, seat, cost).is_some()
}

pub(crate) fn spend_generic<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    cost: u16,
) -> Result<(), StepError> {
    let paid = plan(cx.g, seat, cost).ok_or(StepError::OutOfRange)?;
    crate::mana::spend(cx, seat, paid).map(|_| ())
}

fn mana_open(idx: &ReplIndex<'_>, mut m: Bits) -> bool {
    if gx_state::mutant::on("die-mod-no-mana-window") {
        return false;
    }
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        if chance::mana_cost(&idx.entry(i)) > 0 {
            return true;
        }
    }
    false
}

pub(crate) fn trig_ok(ev: &Event, qual: u8) -> bool {
    if ev.kind != K::Chance as u8 {
        return true;
    }
    let asked = match qual {
        0 => true,
        chance::HEARS_FLIP_WON => chance::flip_won(ev),
        q => ev.cause + 1 == q,
    };
    ev.c() & chance::SUPERSEDED == 0 && asked
}

pub(crate) fn enumerate_apply<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    mut cand: Bits,
    sink: &mut Sink,
) -> Result<bool, StepError> {
    if !list_mana(cx, seat, cand, sink)? {
        return Ok(false);
    }
    let idx = repl_index::read(&*cx.d).map_err(crate::control::derive_error)?;
    while let Some(i) = repl_index::first(&cand) {
        repl_index::remove(&mut cand, i);
        if mana_pays(cx.g, seat, chance::mana_cost(&idx.entry(i)))
            && !sink.push(code(act_class::CHOOSE, i as u32))
        {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(crate) fn list_mana<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    cand: Bits,
    sink: &mut Sink,
) -> Result<bool, StepError> {
    let idx = repl_index::read(&*cx.d).map_err(crate::control::derive_error)?;
    if mana_open(&idx, cand) {
        activate::try_list_paying_bar(cx, seat, activate::Bar::NONE, sink)?;
    }
    Ok(sink.found().is_none())
}

pub(crate) fn activate_mana<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    action: u32,
) -> Result<(), StepError> {
    let env = &mut *cx.env;
    repl_index::refresh_only(&*cx.g, &mut *cx.d, &env.derive.prog, &mut env.derive.work)
        .map_err(crate::control::derive_error)?;
    let idx = repl_index::read(&*cx.d).map_err(crate::control::derive_error)?;
    let (slot, i) = activate::split(arg_of(action));
    if !mana_open(&idx, crate::control::replace::choices(cx.g, f))
        || !activate::try_activatable(cx, seat, slot, i, true)?
    {
        return Err(StepError::OutOfRange);
    }
    activate::begin(cx, seat, slot, i)
}

pub(crate) fn settle<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    rows: &Rows<'_>,
) -> Result<(), StepError> {
    let live = |e: &&Event| e.event_kind() == Some(K::Chance) && e.c() & chance::SUPERSEDED == 0;
    let last = rows.rows().iter().rev().find(live);
    let Some(top) = cx.top() else {
        return Ok(());
    };
    if top.kind != FrameKind::Resolve {
        return crate::control::step::visit_settled(cx, top, last);
    }
    let at = top.at as usize;
    let aux = cx.read(at + offset_of!(FrameResolve, aux), 4) as u32;
    if aux & !0xFFFF == crate::exec::arith::CHANCE_BATCH_TAG {
        let off = (aux & 0xFFFF) as usize;
        cx.set(at + offset_of!(FrameResolve, aux), 4, 0)?;
        let words = crate::control::resolve::frame_words(cx, at);
        let mut obs = crate::exec::arith::ChanceBatchObs::new(words, off);
        for ev in rows.rows() {
            obs.push_event(ev);
        }
        return obs.write_frame(cx, at);
    }
    if aux & !7 != crate::exec::arith::CHANCE_TAG {
        return Ok(());
    }
    let reg = (aux & 7) as u8;
    cx.set(at + offset_of!(FrameResolve, aux), 4, 0)?;
    let dead_at = at + offset_of!(FrameResolve, dead);
    let dead = cx.read(dead_at, 1) as u8;
    if let Some(ev) = last {
        let reg_at = at + offset_of!(FrameResolve, regs) + 4 * usize::from(reg);
        cx.set(reg_at, 4, u64::from(chance::result(ev)))?;
        cx.set(dead_at, 1, u64::from(dead & !(1 << reg)))?;
    } else if rows.result & result::SKIPPED != 0 {
        cx.set(dead_at, 1, u64::from(dead | (1 << reg)))?;
    }
    Ok(())
}

/// Applies entry `i` to a coin or die roll row `at` (the chance twin of `apply_entry`).
pub(super) fn apply_entry<G: EmitStore + ?Sized>(
    g: &mut G,
    idx: &ReplIndex<'_>,
    rows: &mut Rows<'_>,
    (at, i): (usize, usize),
    shuf: Option<&dyn crate::act::shuffle::ShuffleSource>,
) -> Result<(), ReplError> {
    let e = idx.entry(i);
    if let Some(a) = rows.applied.get_mut(at) {
        repl_index::insert(a, i);
    }
    let bit = apply(g, rows, at, &e, shuf)?;
    // CR 706.2b, 706.6: rolling an additional die and ignoring the lowest replaces
    // the roll as a whole, once per effect across every die in the batch.
    if routine::form(e.routine) == routine::ADD
        && routine::arg(e.routine) == chance::EXTRA_KEEP_HIGH_ARG
    {
        for a in rows.applied.get_mut(..rows.n).unwrap_or(&mut []) {
            repl_index::insert(a, i);
        }
    }
    rows.result |= bit;
    Ok(())
}

/// Whether coin or die qualifier `q` (CR 705.3, 706.2) hears `ev`: a roll of its own kind that a
/// reroll has not superseded (CR 706.2b). Any other qualifier id passes nothing.
pub(super) fn qual_ok(q: u8, ev: &Event) -> bool {
    let purpose = match q {
        chance::QUAL_COIN => Purpose::Coin,
        chance::QUAL_DIE => Purpose::Die,
        _ => return false,
    };
    ev.kind == K::Chance as u8 && ev.c() & chance::SUPERSEDED == 0 && ev.cause == purpose as u8
}
