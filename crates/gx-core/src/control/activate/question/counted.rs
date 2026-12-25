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
//! a question, which says so (`left`), and then no counted ability is read. Nor is one of a source
//! with a mana ability whose cost puts or removes a counter; one beside a "tapped for mana" trigger;
//! or one beside a static ability with a condition paying could change. One that counts permanents is not read
//! beside a cost that gives up, exiles or discards something either.
//!
//! Where one of these changes the count, the ability can still be read for the least it adds: what
//! stays and enters only raises a count of permanents, so one without every object that some cost of
//! the question could take ([`Reads::least`]) is no more than the count at any time of the payment.
//! An amount that depends on a condition ("add {C}; if you control two others, add {C}{C}{C}
//! instead") is read so too ([`floor`]). A yes for the least stands, and a no is not known. No
//! count is read while the cost in hand moves something, beside a counter in a cost, or where a
//! condition or an effect could end with what leaves.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_prog::filter::Filter;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::spec::{chars_field as cf, facet};
use gx_prog::op::{Arg, Ctx as OpCtx, Instr, Opcode};
use gx_prog::spell::{Ability, Leg, leg};
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::ce::part::zone_bit;

use super::super::potential::{chosen_ty, counted_without, each::different, least_branched};
use super::super::{Ctx, GameStore, SLOT_WORDS};
use super::condition;
use crate::control::question::hand::mark;
use crate::control::question::{Asked, turn};
use crate::judge::Yield;
use crate::mana;

/// Engine point (wrong): what is counted is taken to stay, whatever the count reads and whatever a
/// cost gives up.
pub(super) fn taken_to_stay() -> bool {
    gx_state::mutant::on("judge-count-taken-to-stay")
}

/// Whether the amount of some mana `ab` adds is computed, not printed, or depends on a condition, or
/// its colours are to differ ([`super::differ`]).
pub(super) fn is(ab: &Ability<'_>) -> bool {
    different(ab, false).is_some() || computed(ab)
}

/// The same without those colours, which nothing on the board changes.
fn computed(ab: &Ability<'_>) -> bool {
    ab.effect.ops.iter().any(|&o| {
        let by = |i: Instr| matches!(i.args.get(1), Some(Arg::Reg(_)));
        o.is(Opcode::JumpIf) || o.is(Opcode::AddMana) && Instr::decode(o).is_ok_and(by)
    })
}

/// What the mana abilities of a question count, and what could change it.
#[derive(Clone, Copy)]
pub(super) struct Reads {
    /// The board may be counted: nothing in the question changes a count but what leaves.
    pub(super) board: bool,
    /// What a payment could take away, by slot: in no count but that of its own ability.
    gone: [u32; SLOT_WORDS],
    /// The same for the later question ([`turn`]), where that takes away more.
    pub(super) wide: Option<[u32; SLOT_WORDS]>,
    /// Mana of different colours is read ([`super::differ`]).
    pub(super) split: bool,
    /// The amount of one is computed or has a condition.
    pub(super) any: bool,
    /// One counts permanents.
    field: bool,
    /// The cost of one puts counters on its source or removes some: whether, which sources, and those
    /// of the amounts that are computed.
    counters: bool,
    marks: [u32; SLOT_WORDS],
    own: [u32; SLOT_WORDS],
    /// The cards of a graveyard may be counted: what is played is no longer among them (CR 601.2a).
    /// Only a cost takes one from there while paying, and what else goes there raises the count.
    pub(super) yard: bool,
    /// What an ability adds may be read as it is now ([`super::exact`]).
    pub(super) now: bool,
}

impl Reads {
    pub(super) const fn new(board: bool, gone: [u32; SLOT_WORDS], split: bool) -> Self {
        Self {
            board,
            gone,
            wide: None,
            split,
            any: false,
            field: false,
            counters: false,
            marks: [0; SLOT_WORDS],
            own: [0; SLOT_WORDS],
            yard: false,
            now: false,
        }
    }

    /// The counts of one of the two questions ([`turn`]).
    pub(super) fn of(self, t: u8) -> Self {
        let wide = self.wide.filter(|_| t == turn::LATE);
        Self {
            gone: wide.unwrap_or(self.gone),
            ..self
        }
    }

    /// Whether what `gone` names is left out of the counts.
    pub(super) fn holds(&self, gone: &[u32; SLOT_WORDS]) -> bool {
        let out = self.wide.as_ref().unwrap_or(&self.gone);
        gone.iter().zip(out).all(|(g, h)| g & !h == 0)
    }

    /// Whether each count is the least it can become while a payment takes away only `gone`.
    pub(super) fn least(&self, gone: &[u32; SLOT_WORDS]) -> bool {
        self.holds(gone) && !(self.board && self.marked())
    }

    /// The objects in no count of `ab`, an ability of the object in `slot`: that one is there when
    /// it resolves, unless its cost could take it (CR 605.3b).
    fn without(&self, slot: u16, ab: &Ability<'_>) -> [u32; SLOT_WORDS] {
        let mut gone = self.gone;
        let stays = |l: &Leg| condition(l.kind) || matches!(l.kind, leg::LIFE | leg::TAP_UNTAPPED);
        if ab.costs.iter().all(stays)
            && let Some(w) = gone.get_mut(usize::from(slot) / 32)
        {
            *w &= !(1 << (slot % 32));
        }
        gone
    }

    /// Notes `ab`, a mana ability of the object in `slot`.
    pub(super) fn note(&mut self, slot: u16, ab: &Ability<'_>) {
        let kinds = [leg::ADD_COUNTERS_SELF, leg::REMOVE_COUNTERS_SELF];
        if ab.costs.iter().any(|l| kinds.contains(&l.kind)) {
            self.counters = true;
            mark(&mut self.marks, slot);
        }
        if computed(ab) {
            self.any = true;
            mark(&mut self.own, slot);
        }
        self.field |= ab.effect.ops.iter().any(|o| o.is(Opcode::Count));
    }

    /// Whether such a cost changes a count: only the counters of its own source are ever counted.
    fn marked(&self) -> bool {
        // Engine point (CR 122.1, wrong): a counter elsewhere could change it.
        let all = self.counters && gx_state::mutant::on("judge-count-feels-any-counter");
        all || self.marks.iter().zip(&self.own).any(|(m, o)| m & o != 0)
    }

    /// Whether each count stays what it is, when costs of the question give something up or not:
    /// that changes the number of permanents, and no counter on one that stays.
    pub(super) fn stay(&self, gives_up: bool) -> bool {
        !(self.marked() || self.field && gives_up)
    }

    /// Whether every amount read as it is now ([`Asked::sized`]) is that at any time of the payment
    /// `a`: nothing leaves its zone and no counter moves.
    pub(super) fn is_now(&self, a: &Asked) -> bool {
        let lasts = a.left == 0 && !a.counters && !self.counters && !super::gives_up(a);
        // Engine point (wrong): a size stays whatever is given up.
        !a.sized || lasts || gx_state::mutant::on("judge-size-taken-to-stay")
    }
}

/// The mana `ab` of `slot` adds for `seat` by the count now, without what `r` says can leave, and
/// whether it is another with that; `None` when its amount reads what else a payment could change, or
/// is not read.
pub(super) fn amount<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    r: &Reads,
) -> Option<(Yield, bool)> {
    if !r.board {
        return None;
    }
    let snow = mana::slot_is_snow(&*cx.d, slot);
    let (ops, consts) = (ab.effect.ops, ab.effect.consts);
    // One that puts a counter first adds more each time: `{T}` lets it be used once.
    let mut at = None;
    for (i, &op) in ops.iter().enumerate() {
        if op.is(Opcode::AddMana) {
            if at.replace(i).is_some() {
                return None;
            }
        } else if !op.is(Opcode::Ret) && !reads(op, consts, ab.tap, r.yard) {
            return None;
        }
    }
    let gone = r.without(slot, ab);
    let word = counted_without(cx, ab, (seat, slot), &gone, at?)?;
    // What leaves can go to a graveyard that is counted.
    let varies = gone != [0; SLOT_WORDS]
        && (of_yard(ab)
            || counted_without(cx, ab, (seat, slot), &[0; SLOT_WORDS], at?) != Some(word));
    if word >> 24 != 0 || usize::from(unit::ty(unit::key_of(word))) >= unit::TYPES {
        return None;
    }
    let add = Yield {
        words: [mana::with_snow(word, snow), 0],
        ..Yield::default()
    };
    Some((add, varies))
}

/// The least `ab` of `slot` adds for `seat`, whatever the condition its amount depends on is when it
/// resolves: that of its condition where `r` says that no payment can end it, else what both ways
/// add. `None` when that is nothing or not read.
pub(super) fn floor<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    r: &Reads,
) -> Option<Yield> {
    // Engine point (wrong): a mana ability with a condition on its amount is not read.
    if gx_state::mutant::on("judge-least-of-a-condition-unread") {
        return None;
    }
    let (ops, consts) = (ab.effect.ops, ab.effect.consts);
    let src = (chosen_ty(cx, slot), mana::slot_is_snow(&*cx.d, slot));
    let gone = r.without(slot, ab);
    // One that holds for what stays holds with more besides.
    let grows = |op: &Op| {
        let at_least = |i: Instr| matches!(i.args.get(1), Some(Arg::Imm(_) | Arg::Const(_)));
        op.is(Opcode::Le) && Instr::decode(*op).is_ok_and(at_least)
            || reads(*op, consts, false, r.yard)
    };
    let jump = ops.iter().position(|o| o.is(Opcode::JumpIf))?;
    let lasts = r.board && ops.get(..jump)?.iter().all(grows);
    let surely = lasts.then_some((seat, slot, &gone));
    let cells = least_branched(cx, ab, src, surely);
    let mut some = cells.into_iter().filter(|&c| unit::count(c) != 0);
    let words = [some.next()?, some.next().unwrap_or(0)];
    Some(Yield {
        words,
        ..Yield::default()
    })
}

/// Whether `op` is arithmetic that cannot fall as a count in it grows, or a read of what only an
/// effect or a permanent that leaves could change.
fn reads(op: Op, consts: &[u32], tap: bool, yard: bool) -> bool {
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
            f.is_some_and(|f| still(&f) || yard && of_cards(&f))
        }
        _ => false,
    }
}

/// Whether `f` passes only cards of a graveyard, by what they keep there.
pub(super) fn of_cards(f: &Filter) -> bool {
    f.only_zone(zone_bit::GRAVEYARD) && lasting(f)
}

/// Whether the amount of `ab` counts cards of a graveyard.
pub(super) fn of_yard(ab: &Ability<'_>) -> bool {
    ab.effect.ops.iter().any(|&op| {
        let Some(Arg::Imm(k)) = (op.is(Opcode::Count).then(|| Instr::decode(op).ok()))
            .flatten()
            .and_then(|i| i.args.get(1).copied())
        else {
            return false;
        };
        let f = ab
            .effect
            .consts
            .get(usize::from(k)..)
            .and_then(Filter::decode);
        f.is_some_and(|f| of_cards(&f))
    })
}

/// Whether that is so, and nothing else of the board is counted.
pub(super) fn of_yard_alone(ab: &Ability<'_>) -> bool {
    let other = |o: &Op| {
        o.is(Opcode::CountCounters)
            || o.is(Opcode::AddCounters)
            || o.is(Opcode::Count) && {
                let k = Instr::decode(*o).ok().and_then(|i| i.args.get(1).copied());
                let of = |k: u16| ab.effect.consts.get(usize::from(k)..);
                !matches!(k, Some(Arg::Imm(k))
                    if of(k).and_then(Filter::decode).is_some_and(|f| of_cards(&f)))
            }
    };
    of_yard(ab) && !ab.effect.ops.iter().any(other)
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
        | cf::CHARS_NAME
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
