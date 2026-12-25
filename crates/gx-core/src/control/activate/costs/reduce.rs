//! `gx-core::control::activate::costs::reduce`: "this ability costs {n}
//! less to activate for each ..." (`leg::REDUCE_EACH`, CR 601.2f, 118.7) and
//! "... less to activate if an opponent controls K or more ..."
//! (`leg::REDUCE_IF`).
//!
//! The reduction is not a cost part paid: it lowers the ability's mana cost
//! after it is determined and locked (CR 601.2f, 602.2b), so the count is
//! taken once, when the total is locked and the listing tests it. Only the
//! generic part moves: a reduction of generic mana cannot take a coloured pip
//! (CR 118.7), and the surplus is lost, never negative. The count is
//! [`super::requires::count`]'s walk: the activator's phased-in permanents
//! that pass the leg's filter, the source counting when the filter says so;
//! a leg whose count is a measure ("where X is the greatest power among ...")
//! reads it through [`measured`].
//! An ability with no leg past mana and `{T}` returns its cost at once, so
//! every compiled card keeps today's path.

use gx_prog::casting::measure;
use gx_prog::filter::{self, FilterCx};
use gx_prog::player_rule::kind as rule;
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, leg};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

use super::super::super::{Ctx, GameStore, StepError};

/// `ab`'s mana cost with every `REDUCE_EACH` leg's reduction applied to the
/// generic part (CR 601.2f, 118.7).
pub(crate) fn cost<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> Pips {
    if ab.costs.is_empty() && !is_boast(ab) {
        return ab.cost;
    }
    let generic = usize::from(ab.cost.get(GENERIC).copied().unwrap_or(0));
    let mut cut = 0usize;
    for l in ab.costs.iter().filter(|l| l.kind == leg::REDUCE_EACH) {
        if let Some(what) = measure::of_leg(l.n) {
            cut = cut.saturating_add(measured(cx, (seat, slot), what, l));
            continue;
        }
        let n = usize::from(super::requires::count(cx, seat, slot, l));
        cut = cut.saturating_add(n.saturating_mul(usize::from(l.n)));
    }
    for l in ab.costs.iter().filter(|l| l.kind == leg::REDUCE_IF) {
        if opponent_controls(cx, seat, slot, l) {
            cut = cut.saturating_add(usize::from(l.n & 0xFF));
        }
    }
    if is_boast(ab) {
        cut = cut.saturating_add(boast_cut(cx, seat, slot));
    }
    let mut out = ab.cost;
    if let Some(g) = out.get_mut(GENERIC) {
        *g = u8::try_from(generic.saturating_sub(cut)).unwrap_or(0);
    }
    out
}

/// The generic mana a leg takes off that counts a measure (CR 601.2f, 118.7a;
/// [`gx_prog::casting::measure::leg`]) for `seat` and the source in `slot`:
/// the walk a spell's own reduction reads, the cards of the seat's graveyard
/// that pass the leg's filter, the source's counters of one kind, or the
/// seat's party.
#[inline(never)]
fn measured<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    (what, kind): (u16, u8),
    l: &Leg,
) -> usize {
    // Engine point: the measure takes nothing off.
    if gx_state::mutant::on("ability-measure-ignored") {
        return 0;
    }
    if cx.pull(ViewId::Chars).is_err() {
        return 0;
    }
    let prog = cx.env.derive.prog;
    let v = cx.d.view();
    let n = match what {
        measure::PARTY => i32::from(gx_view::chars::party::size(prog, &cx.g.facts(), &v, seat)),
        measure::SOURCE_COUNTERS => {
            let f = cx.g.facts();
            let on = f.slots.get(usize::from(slot));
            on.map_or(0, |s| {
                let n = gx_view::sba_cand::counter::counters_of(&f, s, kind);
                i32::try_from(n).unwrap_or(i32::MAX)
            })
        }
        measure::GRAVEYARD => {
            let r = cx.g.regions();
            // Engine point: every graveyard counts (CR 404.1).
            let every = gx_state::mutant::on("ability-measure-reads-every-graveyard");
            let fcx = FilterCx {
                controller: seat,
                ..FilterCx::EMPTY
            };
            let mut n = 0;
            for s in (0..r.n).filter(|&s| every || s == usize::from(seat)) {
                for &si in zone::segment(r.order, r.zones, r.index, zone::graveyard(s)) {
                    let i = usize::from(si);
                    let (Some(at), Some(e)) = (r.slots.get(i), chars::get(&v, i)) else {
                        continue;
                    };
                    let o = ObjRef {
                        slot: si,
                        incarnation: at.incarnation,
                    };
                    let c = chars::candidate(prog, &e, o.to_u32(), &l.filter, Some(at));
                    n += i32::from(filter::test(&l.filter, &c, &fcx));
                }
            }
            n
        }
        _ => {
            let r = cx.g.regions();
            crate::control::cast::affinity::measure::of(prog, &r, &v, seat, (what, &l.filter))
        }
    };
    usize::try_from(n).unwrap_or(0)
}

/// Whether `ab` is a boast ability (CR 702.142a): its leg that tests the
/// source's attack carries the boast tag.
pub(in super::super) fn is_boast(ab: &Ability<'_>) -> bool {
    // Engine point `boast-cut-any-ability` (CR 702.142b): wrong, every ability
    // counts as a boast ability.
    if gx_state::mutant::on("boast-cut-any-ability") {
        return true;
    }
    ab.costs
        .iter()
        .any(|l| l.kind == leg::REQUIRES_CONTROL && l.n == leg::SOURCE_MATCHES | leg::BOAST)
}

/// The generic mana the player rules of `seat` take off a boast ability of the
/// permanent in `slot` (CR 702.142a, 601.2f, 118.7a): each fixed rule once, each
/// counted rule once for each permanent the seat controls that passes its
/// filter. Nothing in a program with no player rule.
#[inline(never)]
fn boast_cut<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> usize {
    // Engine point: the reduction never applies.
    if !cx.env.derive.prog.has_player_rules() || gx_state::mutant::on("boast-reduction-ignored") {
        return 0;
    }
    // A stall while pulling under-lists, as every listing's read does.
    if cx.pull(ViewId::Chars).is_err() {
        return 0;
    }
    let prog = cx.env.derive.prog;
    let (fixed, each) = {
        let v = cx.d.view();
        (
            crate::control::player_rules::collect(prog, cx.g, &v, seat, rule::REDUCE_BOAST),
            crate::control::player_rules::collect(prog, cx.g, &v, seat, rule::REDUCE_BOAST_EACH),
        )
    };
    let mut cut = fixed.fold(0usize, |a, r| a.saturating_add(usize::from(r.n)));
    for r in each {
        let l = Leg {
            kind: leg::REDUCE_EACH,
            n: u16::from(r.n),
            filter: r.filter,
        };
        let n = usize::from(super::requires::count(cx, seat, slot, &l));
        cut = cut.saturating_add(n.saturating_mul(usize::from(r.n)));
    }
    cut
}

/// Whether some opponent of `seat` controls at least `l.n >> 8` phased-in
/// permanents that pass `l.filter` (CR 601.2f, 118.7), each opponent counted
/// alone: the walk of [`super::requires::count`] with the opponent as the
/// controller, stopping at the count.
#[inline(never)]
fn opponent_controls<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    l: &Leg,
) -> bool {
    // Engine point: the test is never made, the reduction always applies.
    if gx_state::mutant::on("reduce-if-ignored") {
        return true;
    }
    let need = (l.n >> 8).max(1);
    // Engine point: the opponents' permanents are counted together.
    let pooled = gx_state::mutant::on("reduce-if-pooled");
    let seats = u8::try_from(cx.g.regions().n).unwrap_or(u8::MAX);
    let mut have = 0u16;
    for opp in (0..seats).filter(|&o| o != seat) {
        if !pooled {
            have = 0;
        }
        super::each_unordered(cx, l, (opp, slot, false, None, None), |_| {
            have += 1;
            have < need
        });
        if have >= need {
            return true;
        }
    }
    false
}

/// The mana total `ab` locks when it is activated (CR 601.2f): its cost with
/// every reduction leg applied ([`cost`]), the `chars` view pulled once
/// before the count so a capacity stall is a counted stall (D5).
pub(in super::super) fn reduced_total<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> Result<Pips, StepError> {
    if is_boast(ab)
        || ab
            .costs
            .iter()
            .any(|l| matches!(l.kind, leg::REDUCE_EACH | leg::REDUCE_IF))
    {
        cx.pull(ViewId::Chars)?;
    }
    Ok(cost(cx, seat, slot, ab))
}
