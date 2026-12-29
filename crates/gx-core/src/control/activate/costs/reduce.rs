//! `gx-core::control::activate::costs::reduce`: "this ability costs {n}
//! less to activate for each ..." (`leg::REDUCE_EACH`, CR 601.2f, 118.7) and
//! "... less to activate if an opponent controls K or more ..."
//! (`leg::REDUCE_IF`); and a power-up ability's own reduction by its source's
//! mana cost (`leg::BY_OWN_COST`, CR 702.193a).
//!
//! The reduction is not a cost part paid: it lowers the ability's mana cost
//! after it is determined and locked (CR 601.2f, 602.2b), so the count is
//! taken once, when the total is locked and the listing tests it. Only the
//! generic part moves: a reduction of generic mana cannot take a coloured pip
//! (CR 118.7), and the surplus is lost, never negative; only [`own_cost`] takes
//! symbols of a type too. The count is
//! [`super::requires::count`]'s walk: the activator's phased-in permanents
//! that pass the leg's filter, the source counting when the filter says so.
//! An ability with no leg past mana and `{T}` returns its cost at once, so
//! every compiled card keeps today's path.

use gx_prog::player_rule::PlayerRule;
use gx_prog::player_rule::kind as rule;
use gx_prog::spell::{Ability, FlexKind, GENERIC, Leg, Pips, SNOW, leg};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::{Buffer, ViewId};

use super::super::super::{Ctx, GameStore, StepError};
use crate::control::player_rules;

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
        let n = usize::from(super::requires::count(cx, seat, slot, l));
        cut = cut.saturating_add(n.saturating_mul(usize::from(l.n)));
    }
    let mut out = ab.cost;
    for l in ab.costs.iter().filter(|l| l.kind == leg::REDUCE_IF) {
        if leg::by_own_cost(l) {
            cut = cut.saturating_add(own_cost(cx, slot, &mut out));
        } else if opponent_controls(cx, seat, slot, l) {
            cut = cut.saturating_add(usize::from(l.n & 0xFF));
        }
    }
    if is_boast(ab) {
        cut = cut.saturating_add(boast_cut(cx, seat, slot));
    }
    if let Some(g) = out.get_mut(GENERIC) {
        *g = u8::try_from(generic.saturating_sub(cut)).unwrap_or(0);
    }
    out
}

/// Takes the mana cost of the permanent in `slot` off the coloured and colourless parts of `out`
/// when it entered this turn, and returns what comes off the generic part: its generic and snow
/// mana, and each symbol whose type `out` has no more of (CR 702.193a, 702.193b, 118.7b to 118.7g).
///
/// Not covered, and refused by name before a program is made:
/// - an added activation cost and a floor of one mana (CR 601.2f), which would come before and
///   after this: `gx-front::lower::kinds` has no `PlayerRule::ActivationCost` nor
///   `ActivationCostChange::Increase`, so a card with either does not lower;
/// - a choice of half (CR 118.7e), for a `{2/colour}` symbol or a hybrid with both halves in the
///   ability's cost: `gx-compile::layout::parts::act_mode` (`power_up_of`, and `push` for a hybrid
///   symbol in the ability's own cost), and `layout::granted` for a granted ability.
#[inline(never)]
fn own_cost<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    out: &mut Pips,
) -> usize {
    use gx_state::{facts, mutant};
    let si = usize::from(slot);
    let word = cx.g.regions().facts.get(si).copied().unwrap_or(0);
    // Engine point: the reduction lasts past the turn the permanent entered.
    let new = facts::get(word, facts::ENTERED_THIS_TURN) != 0 || mutant::on("power-up-cut-always");
    // Engine point: the reduction never applies.
    if !new || mutant::on("power-up-cut-ignored") || cx.pull(ViewId::Chars).is_err() {
        return 0;
    }
    let prog = cx.env.derive.prog;
    let Some((cost, flex)) = gx_view::chars::get(&cx.d.view(), si)
        .and_then(|e| gx_view::chars::devotion::mana_cost(prog, cx.g.regions().patches, e.copy))
    else {
        return 0;
    };
    // Takes up to `n` symbols of type `t` off `out`: how many found none there.
    let mut take = |t: usize, n: u8| {
        let took = out.get_mut(t).map_or(0, |h| {
            let took = n.min(*h);
            *h -= took;
            took
        });
        usize::from(n - took)
    };
    let mut left = 0;
    for (t, &n) in cost.iter().enumerate().take(SNOW) {
        left += take(t, n);
    }
    // Engine point: what the ability's cost has no more of is lost.
    if mutant::on("power-up-excess-lost") {
        left = 0;
    }
    for p in flex {
        left += match p.kind {
            FlexKind::TwoGeneric => 2 * take(p.a.into(), 1),
            FlexKind::Phyrexian => take(p.a.into(), 1),
            FlexKind::Hybrid | FlexKind::HybridPhyrexian if take(p.a.into(), 1) == 0 => 0,
            FlexKind::Hybrid | FlexKind::HybridPhyrexian => take(p.b.into(), 1),
        };
    }
    let plain = |i: usize| cost.get(i).map_or(0, |&n| usize::from(n));
    left + plain(GENERIC) + plain(SNOW)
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
    let mut cut = 0usize;
    // Different rules that count, each with how many permanents have it: the count is of the board, and so
    // is asked once the walk is done.
    let mut each = [(PlayerRule::NONE, 0usize); 8];
    let mut n_each = 0;
    {
        let v = cx.d.view();
        player_rules::each_of(prog, cx.g, &v, (seat, rule::REDUCE_BOAST), |r| {
            cut = cut.saturating_add(usize::from(r.n));
        });
        player_rules::each_of(prog, cx.g, &v, (seat, rule::REDUCE_BOAST_EACH), |r| {
            if let Some(x) = each.iter_mut().take(n_each).find(|x| x.0 == *r) {
                x.1 += 1;
            } else if let Some(x) = each.get_mut(n_each) {
                *x = (*r, 1);
                n_each += 1;
            }
        });
    }
    for (r, times) in each.into_iter().take(n_each) {
        let l = Leg {
            kind: leg::REDUCE_EACH,
            n: u16::from(r.n),
            filter: r.filter,
        };
        let n = usize::from(super::requires::count(cx, seat, slot, &l));
        cut = cut.saturating_add(n.saturating_mul(usize::from(r.n) * times));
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
