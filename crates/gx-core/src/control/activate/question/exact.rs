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

use gx_prog::filter::{Filter, prop};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::spec::chars_field as cf;
use gx_prog::op::{Arg, Ctx as OpCtx, Instr, Opcode};
use gx_prog::spell::Ability;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::ce::part::zone_bit;

use super::super::potential::resolved;
use super::super::{Ctx, GameStore};
use super::counted::of_cards;
use super::lost;
use crate::control::question::steady::{by, of_filter, of_tally};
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
    let (consts, mut hurts) = (ab.effect.consts, 0u16);
    let other = |op: Op| match lost(op, consts) {
        Some(n) => {
            hurts = hurts.saturating_add(n);
            true
        }
        None => stays(op, consts, yard),
    };
    let cells = resolved(cx, at, ab, other)?;
    let mut some = cells.into_iter().filter(|&c| unit::count(c) != 0);
    let words = [some.next().unwrap_or(0), some.next().unwrap_or(0)];
    let add = Yield {
        words,
        ..Yield::default()
    };
    some.next().is_none().then_some((add, hurts))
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
        (Opcode::Count | Opcode::ForEachObj, [_, Arg::Imm(k), _]) => {
            let f = consts.get(usize::from(k)..).and_then(Filter::decode);
            f.is_some_and(|f| kept(&f) || yard && of_cards(&f))
        }
        (Opcode::CountCounters, [_, Arg::Ctx(OpCtx::Source), _]) => true,
        (Opcode::Get, [_, Arg::Ctx(OpCtx::Source), Arg::Imm(p)]) => p == u16::from(prop::POWER),
        (Opcode::GetTally, [_, Arg::Ctx(OpCtx::Controller), Arg::Imm(id)]) => {
            of_tally(id) == by::MOVE
        }
        _ => false,
    }
}

/// Whether `f` passes only permanents, by what they keep while nothing moves: their size too.
fn kept(f: &Filter) -> bool {
    let sizes = Filter {
        chars_reads: f.chars_reads & !cf::CHARS_PT,
        ..*f
    };
    f.only_zone(zone_bit::BATTLEFIELD) && of_filter(&sizes) & !(by::MOVE | by::COUNTER) == 0
}
