//! `gx-core::control::activate::question::exact`: what a mana ability adds as it would resolve now,
//! for a question in which nothing leaves its zone, no counter moves and what is played has left the
//! hand (CR 106.4, 601.2a, 601.2g, 605.3b).
//!
//! Such a payment taps permanents, takes life and adds mana. It changes no size (CR 208.1, 613.4:
//! none is told by what is tapped where [`super::sources`] may read the board), no name, and nothing
//! that a condition on types, sizes, counters or this turn's moves reads. So the board tells which
//! arm of "if you control four or more creatures, add {G}{G} instead" runs, and how much "an amount
//! of {G} equal to this creature's power" is. Beside a cost that gives something up or a counter that
//! moves such an ability is read as before, for the least it adds ([`super::counted`]).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_prog::filter::{Filter, prop, seats};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::spec::facet;
use gx_prog::op::{Arg, Ctx as OpCtx, Instr, Opcode};
use gx_prog::spell::{Ability, tally};
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::ce::part::zone_bit;

use super::super::potential::{fold_end, others_end, picked, resolved};
use super::super::{Ctx, GameStore};
use super::counted::of_cards;
use super::lost;
use crate::control::question::steady::ANYTHING;
use crate::judge::Yield;

/// The mana `ab` of the object in `slot` adds for `seat`, and the life it can take besides; `None`
/// where it does something else too, or reads what such a payment could change. `yard`: the cards of
/// a graveyard may be counted (`super::counted::Reads`).
pub(in crate::control::activate) fn amount<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    ab: &Ability<'_>,
    yard: bool,
) -> Option<(Yield, u16)> {
    let (ops, consts, mut hurts) = (ab.effect.ops, ab.effect.consts, 0u16);
    let other = |pc: usize, op: Op| match lost(op, consts) {
        Some(n) => {
            hurts = hurts.saturating_add(n);
            Some(pc + 1)
        }
        None if op.is(Opcode::ForEachObj) => {
            stays(op, consts, yard).then(|| fold_end(ops, pc)).flatten()
        }
        None => stays(op, consts, yard).then_some(pc + 1),
    };
    let cells = resolved(cx, at, ab, other)?;
    Some((added(cells)?, hurts))
}

/// The one or two sorts of mana in `cells`.
fn added(cells: [u32; unit::CELLS]) -> Option<Yield> {
    let mut some = cells.into_iter().filter(|&c| unit::count(c) != 0);
    let words = [some.next().unwrap_or(0), some.next().unwrap_or(0)];
    let add = Yield {
        words,
        ..Yield::default()
    };
    some.next().is_none().then_some(add)
}

/// The life that an effect gives each player (CR 119.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::control::activate) struct Gives {
    /// The player of the ability.
    pub(in crate::control::activate) own: u32,
    /// Each other one.
    pub(in crate::control::activate) others: u32,
}

/// [`amount`], also of an ability that gives life: what it adds, the life it can take, and what it
/// gives before any effect on that.
pub(in crate::control::activate) fn whole<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    ab: &Ability<'_>,
) -> Option<(Yield, u16, Gives)> {
    if let Some(e) = picked(cx, at, ab) {
        let add = Yield {
            key: e.key,
            mask: e.mask,
            n: e.n,
            ..Yield::default()
        };
        return Some((add, 0, Gives::default()));
    }
    let (ops, consts) = (ab.effect.ops, ab.effect.consts);
    let (mut hurts, mut gives) = (0u16, None);
    let mut give = |g: Gives| gives.replace(g).is_none().then_some(());
    let other = |pc: usize, op: Op| {
        if let Some(n) = lost(op, consts) {
            hurts = hurts.saturating_add(n);
        } else if op.is(Opcode::GainLife) {
            let [Arg::Ctx(OpCtx::Controller), n, _] = Instr::decode(op).ok()?.args else {
                return None;
            };
            let own = number(n, consts)?;
            give(Gives { own, others: 0 })?;
        } else if op.is(Opcode::ForEachSeat) {
            let (g, end) = each_seat(ops, consts, pc)?;
            give(g)?;
            return Some(end);
        } else if op.is(Opcode::ForEachObj) {
            let end = fold_end(ops, pc).or_else(|| others_end(ops, pc));
            return stays(op, consts, false).then_some(end).flatten();
        } else if !(op.is(Opcode::BatchOpen) || op.is(Opcode::BatchClose)) {
            return stays(op, consts, false).then_some(pc + 1);
        }
        Some(pc + 1)
    };
    let cells = resolved(cx, at, ab, other)?;
    Some((added(cells)?, hurts, gives.unwrap_or_default()))
}

/// What the loop over players at `pc` gives each of them, when it does no more than that, and the op
/// after it.
fn each_seat(ops: &[Op], consts: &[u32], pc: usize) -> Option<(Gives, usize)> {
    let ins = |at: usize| Instr::decode(*ops.get(at)?).ok().map(|i| (i.op, i.args));
    let (Opcode::ForEachSeat, [who, Arg::Imm(set), Arg::Imm(end)]) = ins(pc)? else {
        return None;
    };
    let (Opcode::GainLife, [to, n, _]) = ins(pc + 1)? else {
        return None;
    };
    let (Opcode::Next, [Arg::Imm(head), ..]) = ins(pc + 2)? else {
        return None;
    };
    let end = usize::from(end);
    let others = number(n, consts)?;
    let all = matches!(set, seats::ALL | seats::FROM_YOU);
    let own = if all { others } else { 0 };
    let plain = to == who && usize::from(head) == pc && end == pc + 3;
    plain.then_some((Gives { own, others }, end))
}

/// The life that `op` gives a player, `u32::MAX` where that is worked out.
pub(in crate::control::activate) fn given(op: Op, consts: &[u32]) -> u32 {
    match Instr::decode(op).map(|i| (i.op, i.args)) {
        Ok((Opcode::GainLife, [_, n, _])) => number(n, consts).unwrap_or(u32::MAX),
        _ => 0,
    }
}

/// The number `n` of an instruction, none below 0 (CR 107.1b); `None` for one that is worked out.
fn number(n: Arg, consts: &[u32]) -> Option<u32> {
    match n {
        Arg::Imm(v) => Some(v.into()),
        Arg::Const(k) => Some((*consts.get(usize::from(k))? as i32).max(0) as u32),
        _ => None,
    }
}

/// Whether `op` is arithmetic, or reads the board for what only an object that moves or a counter
/// could change.
fn stays(op: Op, consts: &[u32], yard: bool) -> bool {
    let Ok(ins) = Instr::decode(op) else {
        return false;
    };
    match (ins.op, ins.args) {
        (
            Opcode::Load
            | Opcode::Add
            | Opcode::Sub
            | Opcode::Mul
            | Opcode::Min
            | Opcode::Max
            | Opcode::Eq
            | Opcode::Ne
            | Opcode::Lt
            | Opcode::Le,
            _,
        ) => true,
        (Opcode::Count | Opcode::CountDistinct | Opcode::ForEachObj, [_, Arg::Imm(k), _]) => {
            let f = consts.get(usize::from(k)..).and_then(Filter::decode);
            f.is_some_and(|f| kept(&f) || yard && of_cards(&f))
        }
        (Opcode::CountCounters, [_, Arg::Ctx(OpCtx::Source), _]) => true,
        (Opcode::Get, [_, Arg::Ctx(OpCtx::Source), Arg::Imm(p)]) => p == u16::from(prop::POWER),
        (Opcode::GetTally, [_, Arg::Ctx(OpCtx::Controller), Arg::Imm(id)]) => {
            !tally::touch(id).but(facet::ZONE).meets(ANYTHING)
        }
        _ => false,
    }
}

/// Whether `f` passes only permanents, by what they keep while nothing moves.
fn kept(f: &Filter) -> bool {
    f.only_zone(zone_bit::BATTLEFIELD) && !f.moved_by(ANYTHING.but(facet::COUNTERS))
}
