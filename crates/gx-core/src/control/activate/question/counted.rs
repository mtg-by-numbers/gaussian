//! `gx-core::control::activate::question::counted`: a mana ability whose amount counts the board
//! ("add {B} for each basic Swamp you control", "add {C} for each charge counter on this"), for a
//! question in which nothing can change that count before the payment ends (CR 106.4, 601.2g,
//! 605.3b).
//!
//! The amount is read when the ability resolves, so the number now is known only when no way to
//! pay can raise or lower it first. Two things together say so: what the ability reads ([`reads`])
//! and what the rest of the question does (`super::sources`).
//!
//! The ability reads one of these, and arithmetic on it that cannot fall as the count grows:
//! - the permanents of a type, subtype, colour, name, keyword or controller. Not cards elsewhere,
//!   which a cost can put into a graveyard or take from a hand; not a power, a toughness, a mana
//!   value, a counter or a status of a permanent, which can change with less than an effect;
//! - the counters on its own source, with those it puts there itself first.
//!
//! The rest of the question changes neither when every mana ability of the seat is held whole: it
//! taps, costs mana or life, and adds mana. One with any other effect (a token, a counter, a card
//! put somewhere, an untap, a type or a controller changed) or with an unread cost is left out of
//! a question, which says so (`left`), and then no counted ability is read. Nor is one beside a
//! mana ability whose cost puts or removes a counter; beside a "tapped for mana" trigger; or beside
//! a static ability with a condition paying could change. One that counts permanents is not read
//! beside a cost that gives up, exiles or discards something either.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_prog::filter::Filter;
use gx_prog::op::spec::{chars_field as cf, facet};
use gx_prog::op::{Arg, Ctx as OpCtx, Instr, Opcode};
use gx_prog::spell::{Ability, leg};
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::ce::part::zone_bit;

use super::super::potential::counted_yield;
use super::super::{Ctx, GameStore};
use crate::judge::Yield;
use crate::mana;

/// Engine point (wrong): what is counted is taken to stay, whatever the count reads and whatever a
/// cost gives up.
pub(super) fn taken_to_stay() -> bool {
    gx_state::mutant::on("judge-count-taken-to-stay")
}

/// Whether the amount of some mana `ab` adds is computed, not printed.
pub(super) fn is(ab: &Ability<'_>) -> bool {
    let mut adds = ab.effect.ops.iter().filter(|o| o.is(Opcode::AddMana));
    adds.any(|&o| Instr::decode(o).is_ok_and(|i| matches!(i.args.get(1), Some(Arg::Reg(_)))))
}

/// What the mana abilities of a question count, and what could change it.
#[derive(Default)]
pub(super) struct Reads {
    /// One counts permanents.
    field: bool,
    /// The cost of one puts counters on its source or removes some.
    counters: bool,
}

impl Reads {
    pub(super) fn note(&mut self, ab: &Ability<'_>) {
        let kinds = [leg::ADD_COUNTERS_SELF, leg::REMOVE_COUNTERS_SELF];
        self.counters |= ab.costs.iter().any(|l| kinds.contains(&l.kind));
        self.field |= ab.effect.ops.iter().any(|o| o.is(Opcode::Count));
    }

    /// Whether each count stays what it is, when costs of the question give something up or not:
    /// that changes the number of permanents, and no counter on one that stays.
    pub(super) const fn stay(&self, gives_up: bool) -> bool {
        !(self.counters || self.field && gives_up)
    }
}

/// The mana `ab` of `slot` adds for `seat` by the count now; `None` when its amount reads what a
/// payment could change, or is not read.
pub(super) fn amount<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
) -> Option<Yield> {
    let snow = mana::slot_is_snow(&*cx.d, slot);
    let (ops, consts) = (ab.effect.ops, ab.effect.consts);
    // One that puts a counter first adds more each time: `{T}` lets it be used once.
    let mut at = None;
    for (i, &op) in ops.iter().enumerate() {
        if op.is(Opcode::AddMana) {
            if at.replace(i).is_some() {
                return None;
            }
        } else if !op.is(Opcode::Ret) && !reads(op, consts, ab.tap) {
            return None;
        }
    }
    let word = counted_yield(cx, ops, consts, seat, Some(slot), at?)?;
    if word >> 24 != 0 || usize::from(unit::ty(unit::key_of(word))) >= unit::TYPES {
        return None;
    }
    let words = [mana::with_snow(word, snow), 0];
    Some(Yield {
        words,
        ..Yield::default()
    })
}

/// Whether `op` is arithmetic that cannot fall as a count in it grows, or a read of what only an
/// effect or a permanent that leaves could change.
fn reads(op: gx_prog::op::d02_ir_program_filters::Op, consts: &[u32], tap: bool) -> bool {
    let Ok(ins) = Instr::decode(op) else {
        return false;
    };
    let own = |a: Option<&Arg>| matches!(a, Some(Arg::Ctx(OpCtx::Source)));
    match ins.op {
        Opcode::Load | Opcode::Add | Opcode::Mul | Opcode::Min | Opcode::Max => true,
        Opcode::CountCounters => tap && own(ins.args.get(1)),
        Opcode::AddCounters => tap && own(ins.args.first()),
        Opcode::Count => {
            let Some(&Arg::Imm(k)) = ins.args.get(1) else {
                return false;
            };
            let f = consts.get(usize::from(k)..).and_then(Filter::decode);
            f.is_some_and(|f| still(&f))
        }
        _ => false,
    }
}

/// Whether what `f` passes on the battlefield stays the same while permanents are only tapped.
fn still(f: &Filter) -> bool {
    taken_to_stay() || f.only_zone(zone_bit::BATTLEFIELD) && lasting(f)
}

/// Whether `f` reads only what a permanent keeps while permanents are tapped and life changes: its
/// types, colours, controller, name and abilities, not its power, status or counters.
pub(in crate::control) fn lasting(f: &Filter) -> bool {
    let chars = cf::CHARS_TYPES
        | cf::CHARS_SUBTYPES
        | cf::CHARS_COLORS
        | cf::CHARS_CONTROLLER
        | cf::CHARS_ABILITIES
        | cf::CHARS_COPY;
    f.chars_reads & !chars == 0
        && f.self_reads & !(facet::ZONE | facet::OWNER) == 0
        && f.ctx_reads & !(facet::CONTROLLER | facet::ZONE) == 0
        && !f
            .atoms
            .iter()
            .take(usize::from(f.atoms_n))
            .any(|a| a.kind == gx_prog::filter::atom::MANA_VALUE)
}
