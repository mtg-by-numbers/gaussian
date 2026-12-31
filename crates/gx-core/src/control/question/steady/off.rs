//! `gx-core::control::question::steady::off`: whether what is off stays off while a cost is paid
//! (CR 601.2g, 602.5b, 611.3a).
//!
//! [`super::stays`] asks that no condition changes. Here one may, if it can only end, and what ends
//! only gave: a bonus that lasts while its source is untapped, or is there; or a size that counts
//! what is untapped. With less power and fewer permanents, no ability that waits for more comes on,
//! and one that adds as much as its source has power adds no more. What is not named here could turn
//! something on.
//!
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md), "Flow".

use gx_prog::count::COUNT_UNTAPPED;
use gx_prog::filter::{Filter, atom, cmp, prop};
use gx_prog::op::spec::{chars_field as cf, facet};
use gx_prog::op::{Arg, Ctx as OpCtx, Instr, Opcode};
use gx_prog::part::Takes;
use gx_prog::spell::{Ability, Leg, leg, tally};
use gx_prog::spell_legs;
use gx_prog::static_cond::zone_bit;
use gx_prog::touch::Touch;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::ce::{self, part::Op, part::static_cond as cond};
use gx_view::chars;
use gx_view::chars::ch_flag::{RULE_SPARE_SHIFT, spare};
use gx_view::derive::{Buffer, Program, View};
use gx_view::repl_index;

use super::super::super::activate::question::{lasting, life_replaced};
use super::super::super::{Ctx, GameStore, StepError, activate};
use super::super::{Asked, condition, how, left, passive};
use super::{apart_from, does};
use crate::judge::How;

/// Whether no mana ability of `seat` that is off can come on while it pays what `a` asks, and none
/// whose amount `a` does not hold can add more than the count of the mana there could be says.
pub(in crate::control) fn stays_off<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    a: &Asked,
) -> Result<bool, StepError> {
    // Engine point (wrong): what is off is taken to stay off.
    if gx_state::mutant::on("attack-cost-nothing-turns-on") {
        return Ok(true);
    }
    let does = does(cx, a);
    let more = a.idle || a.dry || a.unfed || a.counters;
    if more || life_replaced(cx, a) || starts(cx, seat, does) {
        return Ok(false);
    }
    let unread = a.left & left::AMOUNT != 0;
    let on = |_, ab: &Ability<'_>| {
        !ab.costs.iter().all(|l| waits_in_vain(l, does)) || unread && !falls(ab)
    };
    Ok(!activate::any_mana_ability(cx, seat, on)?)
}

/// Whether the mana that `ab` adds is printed, or is counted from the size of its source or from
/// permanents, so that it can only become less with them (CR 605.3b, 608.2h).
fn falls(ab: &Ability<'_>) -> bool {
    // Engine point (wrong): an amount that is counted could become more.
    if gx_state::mutant::on("attack-cost-size-in-doubt") {
        return false;
    }
    let mut counts = false;
    let known = ab.effect.ops.iter().all(|&op| {
        let Ok(i) = Instr::decode(op) else {
            return false;
        };
        match i.op {
            Opcode::AddMana => {
                counts |= matches!(i.args.get(1), Some(Arg::Reg(_)));
                true
            }
            Opcode::Ret | Opcode::ChooseValue | Opcode::DealDamage | Opcode::LoseLife => true,
            Opcode::Load | Opcode::Add | Opcode::Mul | Opcode::Min | Opcode::Max => true,
            Opcode::Get => {
                let size = [prop::POWER, prop::TOUGHNESS].map(|p| Arg::Imm(p.into()));
                i.args.get(1) == Some(&Arg::Ctx(OpCtx::Source))
                    && i.args.get(2).is_some_and(|p| size.contains(p))
            }
            Opcode::Count => {
                let Some(&Arg::Imm(k)) = i.args.get(1) else {
                    return false;
                };
                let f = ab.effect.consts.get(usize::from(k)..);
                f.and_then(Filter::decode).is_some_and(|f| lasting(&f))
            }
            _ => false,
        }
    });
    known && (!counts || ab.costs.iter().all(|l| condition(l.kind)))
}

/// Whether part `l` of a cost, or a condition, that is not met now is not met either once what
/// paying `does` has happened and no power has grown.
fn waits_in_vain(l: &Leg, does: Touch) -> bool {
    let modes = spell_legs::FEWER
        | leg::LIFE_ABOVE_START
        | leg::YOUR_TURN
        | leg::CARDS_IN
        | leg::MAX_SPEED
        | tally::ACT_HISTORY;
    // What leaves makes no permanent and no card in hand that would do.
    let sized = || !without_size(&l.filter).moved_by(does);
    if condition(l.kind) {
        let counts = l.kind == leg::REQUIRES_CONTROL && l.n & modes == 0;
        return !l.touch().meets(does) || counts && sized();
    }
    let comes = does.zones & zone_bit::GRAVEYARD != 0;
    let takes = how(l.kind).is_some_and(|h| h != How::Yard || !comes);
    matches!(l.kind, leg::SACRIFICE_SELF | leg::LIFE) || (takes || passive(l)) && sized()
}

/// Whether what `f` takes depends on how large it is (CR 208.1): 0 for no, 1 when it takes nothing more once it
/// is smaller, else 2. A part that only keeps the size of what it took takes any.
pub(in crate::control) fn by_size(f: &Filter) -> u8 {
    let reads = |f: &Filter| f.chars_reads & cf::CHARS_PT != 0;
    u8::from(reads(f)) + u8::from(reads(&without_size(f)))
}

/// The same of what the part `l` takes: one that adds up the power of what it taps is paid by larger ones
/// (CR 702.194a).
pub(in crate::control) fn by_part(l: &Leg) -> u8 {
    let p = l.part();
    let power = p.takes == Takes::Sum && !p.gives() && !p.among();
    by_size(&l.filter).max(power.into())
}

/// `f` without its tests for a power or toughness of at least so much; `f` itself if it has another.
fn without_size(f: &Filter) -> Filter {
    let size = |k| k == atom::POWER || k == atom::TOUGHNESS;
    let mut rest = *f;
    let atoms = || f.atoms.iter().take(usize::from(f.atoms_n));
    let both = f.holds(atom::POWER_OVER_TOUGHNESS) || f.holds(atom::POWER_PLUS_TOUGHNESS);
    if both || !atoms().all(|a| !size(a.kind) || matches!(a.cmp, cmp::GE | cmp::GT)) {
        return rest;
    }
    rest.atoms_n = 0;
    for (to, a) in rest.atoms.iter_mut().zip(atoms().filter(|a| !size(a.kind))) {
        *to = *a;
        rest.atoms_n += 1;
    }
    rest.chars_reads &= !cf::CHARS_PT;
    rest
}

/// Whether paying could start an effect of a permanent, or end one whose end gives something: any
/// condition it could change but that of a bonus ([`gives`]) which lasts while its source is
/// untapped, or while enough permanents are there; and where a permanent can leave, what one of
/// the seat does and is no bonus.
fn starts<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    does: Touch,
) -> bool {
    let (v, prog) = (cx.d.view(), cx.env.derive.prog);
    // CR 611.2b: an effect of a spell or an ability can last for as long as something stays.
    let lasts = ce::entries(&v).any(|e| e.record != ce::NO_RECORD);
    lasts
        || ce::status_scoped(&v) && grows(&v, prog)
        || chars::field_faces(&cx.g.facts(), &v, prog).any(|(_, s, id)| {
            let theirs = s.controller() != seat;
            let leaves = !theirs && does.zones & zone_bit::BATTLEFIELD != 0;
            let mut statics = (0u8..).zip(prog.statics(id.0, id.1));
            let mut defs = prog.repl_defs(id.0, id.1).iter();
            statics.any(|(i, st)| {
                if apart_from(prog, st, theirs) {
                    return false;
                }
                let could = ce::cond_touch(prog, (id.0, id.1, i), theirs).both(does);
                let any = could != Touch::NONE;
                any && !ends(prog, id, i, could) || (any || leaves) && !gives(prog, id, i)
            }) || defs.any(|d| {
                let cond = repl_index::program::cond_row(d.affected).is_some();
                d.class == repl_index::class::CANT && (leaves || cond)
            })
        })
}

/// Whether an effect could give more once something is tapped: any on what is tapped or granted, but
/// not a size that counts untapped permanents, which is less then (CR 110.5, 604.3).
fn grows(v: &View<'_>, prog: &dyn Program) -> bool {
    let falls = |p: ce::part::Part| {
        let more = p.p >= 0 && p.t >= 0 && p.ext == 0;
        // Engine point (wrong): a count of what is untapped could become more.
        p.arg & COUNT_UNTAPPED == 0
            || more && !gx_state::mutant::on("attack-cost-untapped-count-in-doubt")
    };
    ce::entries(v).any(|e| {
        let part = prog.part(e.routine, e.part);
        let f = prog.part_filter(e.routine, e.part);
        part.is_none_or(|p| p.op == Op::GrantStatic || p.op.is_pt_count() && !falls(p))
            || f.is_some_and(|f| f.self_reads & facet::TAPPED != 0)
    })
}

/// Whether what paying could do to the condition of static ability `i` of `(card, face)`, `could`,
/// can only end it.
fn ends(prog: &dyn Program, (card, face): (u16, u8), i: u8, could: Touch) -> bool {
    prog.static_cond_arg(card, face, i).1 & cond::NOT == 0
        && could.facets & !cond::gate(prog.static_cond(card, face, i)).ends == 0
}

/// Whether static ability `i` of `(card, face)` does no more than give power, toughness and
/// keywords, or forbid attacks and blocks.
pub(in crate::control) fn gives(prog: &dyn Program, (card, face): (u16, u8), i: u8) -> bool {
    let only = |p: ce::part::Part| match p.op {
        Op::AddKeywords => true,
        // CR 602.5: once it ends, there are abilities to activate that there were not.
        Op::Rule => p.arg & (u64::from(spare::CANT_ACTIVATE) << RULE_SPARE_SHIFT) == 0,
        Op::ModPt => !p.from_regs && p.p >= 0 && p.t >= 0,
        _ => false,
    };
    let of = prog.statics(card, face).get(usize::from(i));
    of.is_some_and(|s| (0..s.parts).all(|p| prog.part(s.routine, p).is_some_and(only)))
}
