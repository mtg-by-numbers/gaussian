//! `gx-core::control::question::steady`: whether a condition stays what it is while a cost is paid
//! (CR 601.2g, 602.5b, 611.3a).
//!
//! Each condition, of a static ability or of a mana ability that is off, says in its own row what it
//! looks at (`gx_prog::touch`). A question is told by what the ways to pay it could change ([`does`]). A
//! condition is in doubt when the two meet. No kind of condition is named here.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_prog::filter::Filter;
use gx_prog::op::spec::facet;
use gx_prog::player_rule::gate;
use gx_prog::spell::ability_sort;
use gx_prog::static_cond::zone_bit;
use gx_prog::touch::{OTHERS_LIFE, PRODUCES, SIZE, Touch};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_view::ce;
use gx_view::ce::part::{Op, Part, Static};
use gx_view::chars;
use gx_view::chars::ch_flag::{RULE_BITS, RULE_SPARE_SHIFT, spare};
use gx_view::derive::{Buffer, Program, ViewId};
use gx_view::repl_index;

use super::super::activate::question::{gives_up, leaving, life_replaced};
use super::super::activate::{SLOT_WORDS, rows};
use super::super::{Ctx, GameStore, StepError};
use super::Asked;
use super::hand::{has, mark};

mod apart;
mod felt;
pub(in crate::control) mod off;
pub(super) mod on;
#[cfg(test)]
mod tests;
pub(in crate::control) use apart::{anew, holders, lands_count, marks, of_own_leg};
pub(in crate::control) use felt::{felt, missed};
pub(in crate::control) use off::stays_off;

/// What every payment with a mana ability changes: a permanent is tapped and has been used, the pool
/// fills, and what is on the stack keeps what paid for it (CR 605.1a, 605.3b).
pub(in crate::control) const PAYS: Touch =
    Touch::of(facet::TAPPED | facet::ACT_LOG | facet::POOL | facet::STACK);

/// A card that is cast leaves one of `zones` for the stack (CR 601.2a).
pub(super) const fn casts(zones: u8) -> Touch {
    Touch::at(zones | zone_bit::STACK).and(Touch::of(SIZE))
}

/// [`casts`] from the hand.
pub(in crate::control) const CASTS: Touch = casts(zone_bit::HAND);

/// All that a payment can change.
pub(in crate::control) const ANYTHING: Touch = Touch::leaves(zone_bit::ALL)
    .and(PAYS)
    .and(Touch::HURTS)
    .and(Touch::of(OTHERS_LIFE))
    .and(Touch::COUNTS);

/// What `seat` could change while it pays `a`: the ways to pay tap permanents, take or give life, add
/// mana, move counters and give up what `a` names, and what is begun already goes on ([`Asked::begun`]).
/// An ability with any other effect (a card milled, drawn or put somewhere, a token, an untap) is in no
/// question, which says so ([`super::left`]). What is on the stack waits (CR 603.3), and a trigger that
/// is a mana ability adds mana alone. What takes the place of life could be anything (CR 614.1a).
fn does<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: &Asked,
) -> Touch {
    let uses = || a.uses.iter().take(a.n);
    let mut does = PAYS.and(a.begun);
    // Engine point (wrong): any condition could change.
    if gx_state::mutant::on("judge-any-condition-in-doubt") || life_replaced(cx, a) {
        does = does.and(ANYTHING);
    }
    // Engine point (wrong): a card that left the hand for the stack is taken to be there still.
    if a.in_hand || gx_state::mutant::on("judge-hand-in-doubt") {
        does = does.and(CASTS);
    }
    if a.due != 0 || uses().any(|u| u.life != 0 || u.gives != 0) {
        does = does.and(Touch::of(facet::LIFE));
    }
    // What gives the one who pays life can give it to others too.
    // Engine point (CR 119.3, wrong): what the one who pays loses could be any player's.
    let any = gx_state::mutant::on("judge-any-life-in-doubt") && does.meets(Touch::of(facet::LIFE));
    if any || uses().any(|u| u.gives != 0) {
        does = does.and(Touch::of(OTHERS_LIFE));
    }
    if uses().any(|u| u.hurts != 0) {
        does = does.and(Touch::HURTS);
    }
    if a.counters {
        does = does.and(Touch::COUNTS).and(Touch::of(facet::SEAT_COUNTERS));
    }
    if a.q.delves || a.q.delve != 0 {
        does = does.and(Touch::leaves(zone_bit::GRAVEYARD));
    }
    if leaves(a) {
        does = does.and(goes(cx.g, &leaving(a)));
    }
    // Engine point (wrong): a tap could attach something.
    if gx_state::mutant::on("judge-attachment-in-doubt") {
        does = does.and(Touch::of(facet::ATTACH));
    }
    does
}

/// What changes when some of the objects `gone` leave the zones they are in.
pub(in crate::control) fn goes<G: GameStore>(g: &mut G, gone: &[u32; SLOT_WORDS]) -> Touch {
    let r = g.regions();
    let slots = (0..).zip(r.slots).filter(|(i, _)| has(gone, *i));
    let from = slots.fold(0, |z, (_, s)| z | ce::zone_bit_of(s.zone, r.n));
    if from == 0 {
        return Touch::NONE;
    }
    // Engine point (wrong): what leaves a graveyard could end a count of permanents.
    let any = gx_state::mutant::on("judge-move-felt-in-any-zone");
    Touch::leaves(if any { zone_bit::ALL } else { from })
}

/// Whether some way to pay gives up a card or a permanent.
fn leaves(a: &Asked) -> bool {
    gives_up(a) && !taken_to_stay()
}

/// Engine point (wrong): what is given up is taken to stay.
pub(super) fn taken_to_stay() -> bool {
    gx_state::mutant::on("judge-given-up-taken-to-stay")
}

/// Whether every condition stays what it is until `seat` has paid what `a` asks: those of the
/// permanents, and those of its mana abilities that are off ([`Asked::waits`]).
pub(in crate::control) fn stays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    a: &Asked,
) -> bool {
    let mut does = does(cx, a);
    let lands = a.waits.both(Touch::of(PRODUCES));
    // Which lands what is begun changes is not told.
    let told = lands.meets(does) && !lands.meets(a.begun);
    if told && !apart::lands(cx, seat, a) {
        does = does.but(PRODUCES);
    }
    // Engine point (wrong): any mana ability that is off could be on after a tap.
    let off = a.conditions.1 && gx_state::mutant::on("judge-off-ability-in-doubt");
    let waits = off || a.waits.meets(does);
    !waits && !changes(cx, seat, does, Some(a))
}

/// Whether a static ability or a prohibition of a permanent could start, end or change while `seat` pays
/// `a`, for its condition (CR 611.3a).
pub(in crate::control) fn turns<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    a: &Asked,
) -> bool {
    let does = does(cx, a);
    changes(cx, seat, does, Some(a))
}

/// Whether a permanent has a static ability or a prohibition with a condition that some payment of `seat` could
/// change, met or not (CR 611.3a), or an effect reads what is tapped or fights: with none nothing has to
/// be asked. What this payment changes, [`stays`] and [`turns`] say.
pub(in crate::control) fn conditional<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> bool {
    changes(cx, seat, ANYTHING, None)
}

/// Whether how large a permanent is could change with what a payment gives up (CR 601.2g, 604.3, 611.3a).
pub(in crate::control) fn resizes<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<bool, StepError> {
    // Both read the effects there are, which a loaded game has not worked out yet.
    cx.pull(ViewId::Chars)?;
    Ok(!sizes_of_now() && (rows::total::counted(cx) || conditional(cx, seat)))
}

/// Engine point (CR 601.2h, wrong): a cost takes what is large enough before its mana is made.
pub(super) fn sizes_of_now() -> bool {
    gx_state::mutant::on("cost-measures-sizes-of-now")
}

/// What of a change in the cost of mana abilities that `(card, face)` makes could be another as the next one is
/// activated (CR 601.2f, 605.3b): the condition it holds under, and whether the source of the ability passes.
fn prices(prog: &dyn Program, (card, face): (u16, u8)) -> Touch {
    let when = |n: u8| {
        gate::index(n).map_or(Touch::NONE, |k| {
            let row = prog.repl_cond(card, face, k);
            row.map_or(Touch::ALL, |(c, _)| c.touch())
        })
    };
    let mods = prog.cost_mods(card, face).iter();
    mods.filter(|m| m.which & ability_sort::MANA != 0)
        .fold(Touch::NONE, |t, m| {
            t.and(when(m.when)).and(m.filter.touch(0).but(facet::ZONE))
        })
}

/// Whether part `p` of an effect says how large its own source is, which keywords it has or what it may do in
/// combat, and nothing else (CR 604.3, 613.1f, 613.4): that ends with its source, and what is left has what
/// it had.
pub(in crate::control) fn of_itself(p: Option<Part>) -> bool {
    p.is_some_and(|p| {
        let alone = matches!(p.op, Op::AddKeywords | Op::RemoveKeywords | Op::Rule);
        p.op.is_pt_op() && (p.filter.self_only || p.cda) || alone && p.filter.self_only
    })
}

/// Whether every part of static ability `s` is [`of_itself`].
pub(in crate::control) fn all_of_itself(prog: &dyn Program, s: &Static) -> bool {
    s.parts != 0 && (0..s.parts).all(|k| of_itself(prog.part(s.routine, k)))
}

/// Whether nothing that a player pays with reads what static ability `s` of another player gives: only what its
/// own source is. A cost takes what its payer has (CR 118.3), and a count that tests a size is worked out anew
/// with every step ([`Filter::touch`]).
fn apart_from(prog: &dyn Program, s: &Static, theirs: bool) -> bool {
    // Engine point (CR 611.3a, wrong): what another player's creature gives itself could matter to any payment.
    let all = gx_state::mutant::on("judge-others-own-size-in-doubt");
    idle(prog, s) || theirs && !all && all_of_itself(prog, s)
}

/// Whether static ability `s` says only that something does not untap in an untap step, where no
/// payment is made (CR 502.3, 502.4), or how its objects attack and block, which no cost and no mana
/// ability reads (CR 506.1, 605.1a).
fn idle(prog: &dyn Program, s: &Static) -> bool {
    let spare = u64::from(spare::IGNORE_DEFENDER) << RULE_SPARE_SHIFT;
    let rules = u64::from(RULE_BITS >> 4) | spare;
    let fights = |p: Part| p.op == Op::Rule && p.arg & !rules == 0;
    let all =
        |is: &dyn Fn(Part) -> bool| (0..s.parts).all(|k| prog.part(s.routine, k).is_some_and(is));
    s.parts != 0 && (all(&stays_tapped) || all(&fights))
}

fn stays_tapped(p: Part) -> bool {
    p.op == Op::Rule && p.arg == u64::from(spare::CANT_UNTAP) << RULE_SPARE_SHIFT
}

/// Whether a condition, or an effect on some objects only, could read a counter that a mana ability of
/// `seat` puts on its source while it pays `a` (CR 122.1, 611.3a).
pub(in crate::control) fn reads_counters<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    a: &Asked,
) -> bool {
    let prog = cx.env.derive.prog;
    let v = cx.d.view();
    let reads = |f: &Filter| (f.self_reads | f.ctx_reads) & facet::COUNTERS != 0;
    let anew = ce::entries(&v).any(|e| {
        let untaps = || prog.part(e.routine, e.part).is_some_and(stays_tapped);
        // What changes its condition is asked below.
        let more = || anew((&*cx.g, prog, seat), &e).is_none();
        let anew = e.flags & ce::flag::FULL_WALK != 0 && more()
            || prog.part_filter(e.routine, e.part).is_some_and(reads);
        anew && !untaps()
    });
    anew || changes(cx, seat, Touch::of(facet::COUNTERS), Some(a))
}

/// [`conditional`] for `seat`, where paying `a` changes no more than `does`, and only of the objects that
/// this question names; without `a`, whatever it is.
pub(in crate::control) fn changes<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    does: Touch,
    a: Option<&Asked>,
) -> bool {
    let (mut there, mut marked) = ([0; SLOT_WORDS], [0; SLOT_WORDS]);
    let (v, prog) = (cx.d.view(), cx.env.derive.prog);
    // Engine point (wrong): no condition changes.
    let none = gx_state::mutant::on("judge-no-condition-changes");
    let mods = cx.env.has_cost_mods;
    let has = |(si, s, id): (u16, &Slot, (u16, u8))| {
        let theirs = a.is_some() && s.controller() != seat;
        let mut statics = 0..prog.statics(id.0, id.1).len() as u8;
        let mut defs = prog.repl_defs(id.0, id.1).iter();
        let cant = repl_index::class::CANT;
        let row = |f| repl_index::program::cond_row(f).is_some();
        let rows = prog.statics(id.0, id.1);
        if mods && !none && prices(prog, id).meets(does) {
            return true;
        }
        statics.any(|i| {
            let at = (id.0, id.1, i);
            let could = ce::cond_touch(prog, at, theirs).both(does);
            if could == Touch::NONE
                || none
                || rows
                    .get(usize::from(i))
                    .is_some_and(|s| apart_from(prog, s, theirs))
            {
                return false;
            }
            let own = could.but(facet::ZONE | facet::COUNTERS) == Touch::NONE
                && ce::cond_of_itself(prog, at);
            // What is begun already is not told apart by its objects.
            if !own || a.is_none_or(|a| a.begun.meets(could)) {
                return true;
            }
            if could.facets & facet::ZONE != 0 {
                mark(&mut there, si);
            }
            if could.facets & facet::COUNTERS != 0 {
                mark(&mut marked, si);
            }
            false
        }) || defs.any(|d| d.class == cant && row(d.affected))
    };
    // CR 506.4: a creature attacks or blocks on while it is only tapped.
    // Engine point (wrong): a tap could start or end an attack.
    let fights = a.is_none() || gx_state::mutant::on("judge-attack-in-doubt");
    let scoped = ce::status_scoped(&v) && (fights || ce::tap_scoped(&v, prog));
    if scoped || chars::field_faces(&cx.g.facts(), &v, prog).any(has) {
        return true;
    }
    a.is_some_and(|a| apart::feels(cx, (seat, does), (&there, &marked), a))
}
