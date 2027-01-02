//! `gx-core::control::activate::costs::reduce`: the total mana cost of an activation (CR 601.2f,
//! 602.2b): the ability's own, with what changes it.
//!
//! - "This ability costs {1} less to activate for each ...", "{2} less if ...", "{1} more for each ...":
//!   a number that the ability's routine counts (`leg::MANA_CHANGE`), read like the number of a spell's
//!   cost record (`cast::affinity`). "{1}{U} less" takes a blue mana off, and generic mana where the cost
//!   has no blue one more (CR 118.7c). A number may ask about the target ("{1} less for each colour of the
//!   creature it targets"): the total that is locked asks the target chosen ([`locked`]), and a listing takes
//!   the least total that a legal target gives ([`total`]); the target decision offers those whose total can
//!   be paid (`activate::targets::priced`).
//! - A power-up ability's reduction by its source's mana cost (`leg::LESS_BY_OWN_COST`, CR 702.193a).
//! - What a player rule takes off a boast ability (CR 702.142a).
//! - What the modifiers of other objects change (`costmods::abilities`): counted in the ability's cost by [`price`]
//!   where the ability is read, so that whoever asks whether it costs mana sees it, but for what asks about its
//!   target, which is counted here. [`priced`] says how far an ability is.
//!
//! None of them is a cost part paid. The number is counted once, when the total is determined and
//! locked, and a listing counts it the same way; mana made for the payment changes it no more. More
//! comes before less (CR 601.2f). Less generic mana cannot take a coloured symbol (CR 118.7), and what is
//! over is lost; [`own_cost`] and a change of a colour take symbols of a type too.
//! An ability with none of them ([`moves`]) returns its cost at once.

use gx_prog::player_rule::PlayerRule;
use gx_prog::player_rule::kind as rule;
use gx_prog::spell::{
    Ability, CountRead, FlexKind, GENERIC, Leg, Pips, SNOW, ability_sort, leg, priced,
};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::{Buffer, Program, ViewId};

use super::super::super::{Ctx, GameStore, StepError};
use crate::control::cast::costmods::abilities::{self, Asked};
use crate::control::player_rules;
use crate::control::trigger::count::read_count_of;
use crate::marks::routine::{COST_KEY_DOOR, COST_KEY_PLOT};

/// Whether something may change the mana cost of `ab`, so that its total is not `ab.cost` (CR 601.2f).
/// The scan is the whole cost for most abilities, which have no cost parts.
#[inline]
pub(in super::super) fn moves(ab: &Ability<'_>) -> bool {
    ab.costs
        .iter()
        .any(|l| matches!(l.kind, leg::MANA_CHANGE | leg::LESS_BY_OWN_COST))
        || is_boast(ab)
        || ab.priced() & (priced::OPEN | priced::BY_TARGET) != 0
}

/// The sort of the ability `ab`, a mana ability marked as one (`ability_sort`).
pub(in super::super) fn sort_of(prog: &dyn Program, ab: &Ability<'_>) -> u8 {
    let loyalty = |l: &Leg| l.part().does == gx_prog::part::Does::Loyalty;
    let sort = match ab.costs.iter().any(loyalty) {
        true => ability_sort::LOYALTY,
        // Plotting and unlocking are no abilities: the key of the cost says it (CR 116.2k, 116.2m).
        false if ab.effect.routine == COST_KEY_PLOT => ability_sort::PLOT,
        false if (COST_KEY_DOOR.0..=COST_KEY_DOOR.1).contains(&ab.effect.routine) => {
            // Engine point (CR 116.2m): wrong, to unlock a door is to activate an ability.
            match gx_state::mutant::on("unlocking-costs-as-an-ability") {
                true => 0,
                false => ability_sort::UNLOCK,
            }
        }
        false => prog.ability_sort(ab.effect.routine),
    };
    if ab.mana {
        sort | ability_sort::MANA
    } else {
        sort
    }
}

/// `ab` of the object in `slot`, activated by `seat`, with what other objects change in its cost counted
/// (CR 601.2f, 602.2b); [`priced::BY_TARGET`] is left where one of them asks about its target. The caller has pulled
/// `chars`.
#[cold]
#[inline(never)]
pub(in crate::control) fn price<'p, G: GameStore>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    prog: &dyn Program,
    (seat, slot): (u8, u16),
    ab: Ability<'p>,
) -> Ability<'p> {
    let mut ab = ab.with_priced(0);
    let at = g.regions_ref().slots.get(usize::from(slot));
    let Some(incarnation) = at.map(|s| s.incarnation) else {
        return ab;
    };
    let asked = Asked {
        seat,
        source: ObjRef { slot, incarnation },
        sort: sort_of(prog, &ab),
    };
    let c = abilities::change(g, v, prog, asked, None);
    let had = ab.cost != [0; 8];
    // Engine point (CR 118.5, 601.2f): wrong, what cost no mana costs none.
    let free = !had && gx_state::mutant::on("free-ability-stays-free");
    let mut carried = (0u8, 0u8, 0u8, 0usize);
    if !free {
        let mut out = ab.cost;
        let defer = has_generic_x(&ab);
        carried = settle(
            &mut out,
            ab.cost[GENERIC],
            c.more,
            c.less,
            c.floored,
            (c.floor, ab.hybrids()),
            defer,
        );
        // Engine point (CR 601.2f): wrong, what the printed cost has no more of is lost to the mana of X.
        if gx_state::mutant::on("ability-cost-cut-spares-x") {
            carried.0 = 0;
        }
        ab.cost = out;
    }
    let by_target = c.by_target && !ab.effect.targets.is_empty();
    let bits = if by_target { priced::BY_TARGET } else { 0 };
    ab.with_priced(bits | if had { priced::HAD_MANA } else { 0 })
        .with_cut_left(carried.0)
        .with_floor_cut(carried.1)
        .with_floor(carried.2)
}

/// [`price`] of `ab`, `None` where nothing is left to count in its cost: one byte test for most programs.
#[inline]
pub(in super::super) fn known<
    'p,
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    ab: &Ability<'p>,
) -> Result<Option<Ability<'p>>, StepError> {
    if ab.priced() & priced::OPEN == 0 {
        return Ok(None);
    }
    cx.pull(ViewId::Chars)?;
    Ok(Some(price(cx.g, &cx.d.view(), cx.env.derive.prog, at, *ab)))
}

/// Whether `ab` has a `{X}` that any mana pays (CR 107.3a): its reductions wait for the X to be added.
fn has_generic_x(ab: &Ability<'_>) -> bool {
    ab.costs.iter().any(|l| {
        l.kind == leg::X_MANA
            && gx_prog::spell::x_colour(l.n).is_none()
            && gx_prog::spell::x_symbols(l.n) > 0
    })
}

/// Applies `more` and then the reductions `floored` (with `floor`) and `less` to `out`, with `n` its generic
/// count before them (CR 601.2f): the increases first, then the floored reduction (the whole mana cost stays at
/// least `floor` when it is not zero, and never above what it has; `hybrids` symbols of it are not in `out`), then the
/// others. With `defer`, for a `{X}` cost, the increases apply and the reductions are handed back to the X instead. Returns what is left to the
/// mana that is added later: the ordinary excess, the floored excess, and the floor.
fn settle(
    out: &mut Pips,
    n: u8,
    more: usize,
    less: usize,
    floored: usize,
    (floor, hybrids): (u8, usize),
    defer: bool,
) -> (u8, u8, u8, usize) {
    let all = usize::from(n).saturating_add(more);
    if defer {
        out[GENERIC] = u8::try_from(all).unwrap_or(u8::MAX);
        let cut = u8::try_from(less).unwrap_or(u8::MAX);
        let fc = u8::try_from(floored).unwrap_or(u8::MAX);
        return (cut, fc, floor, 0);
    }
    let typed = gx_prog::spell::typed_mana(out) + hybrids;
    let mut left = all;
    let mut floor_cut = 0usize;
    if floored != 0 && !gx_state::mutant::on("ability-cost-floor-reduction-lost") {
        let after = all.saturating_sub(floored);
        let need = usize::from(floor).saturating_sub(typed);
        let cap = if gx_state::mutant::on("ability-cost-floor-raises-zero") {
            need
        } else {
            need.min(all)
        };
        left = after.max(cap);
        let used = all.saturating_sub(left).min(floored);
        floor_cut = floored - used;
    }
    let newg = left.saturating_sub(less);
    let excess = less.saturating_sub(left);
    out[GENERIC] = u8::try_from(newg).unwrap_or(u8::MAX);
    let cut = u8::try_from(excess).unwrap_or(u8::MAX);
    let fc = u8::try_from(floor_cut).unwrap_or(u8::MAX);
    (cut, fc, floor, excess)
}

/// The generic mana that `added` more by X leaves in the cost of `ab`: the reductions its price carried come off
/// the whole, the floor met (CR 107.3a, 601.2f). Beside it, what the floor still keeps from its reduction.
pub(in super::super) fn with_added(ab: &Ability<'_>, added: u8) -> (u8, u8) {
    let mut out = ab.cost;
    let (_, kept, _, _) = settle(
        &mut out,
        ab.cost[GENERIC],
        usize::from(added),
        usize::from(ab.cut_left()),
        usize::from(ab.floor_cut()),
        (ab.floor(), ab.hybrids()),
        false,
    );
    (out[GENERIC], kept)
}

/// Takes off `total`, the cost of `ab` with its symbols added as they are paid, what the floor of a reduction kept
/// from it before: a Phyrexian symbol paid with mana is mana of the cost too (CR 107.4f, 601.2b, 601.2f).
/// `ab` is [`super::super::xcost::said`] for an ability with `{X}`.
#[inline]
pub(in super::super) fn refloor(ab: &Ability<'_>, total: &mut Pips) {
    if ab.floor_cut() != 0 {
        again(ab, total);
    }
}

/// [`refloor`] where the floor kept something.
#[cold]
#[inline(never)]
fn again(ab: &Ability<'_>, total: &mut Pips) {
    // Engine point (CR 601.2f): wrong, the floor is met before the symbols are.
    if gx_state::mutant::on("ability-cost-floor-forgets-phyrexian-mana") {
        return;
    }
    let floor = (ab.floor(), ab.hybrids());
    let n = total[GENERIC];
    settle(total, n, 0, 0, ab.floor_cut().into(), floor, false);
}

/// The total mana cost of `ab` of the object in `slot`, activated by `seat` (CR 601.2f, 602.2b). Before its
/// target is chosen, the least that a legal one gives, if the cost asks about it.
#[inline]
pub(in super::super) fn total<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> Result<Pips, StepError> {
    if by_target(ab) {
        super::super::targets::priced::least(cx, (seat, slot), ab)
    } else {
        locked(cx, seat, slot, ab, 0)
    }
}

/// Whether the mana cost of `ab` asks about its target (CR 601.2c, 601.2f).
#[inline]
pub(in super::super) fn by_target(ab: &Ability<'_>) -> bool {
    ab.costs
        .iter()
        .any(|l| l.kind == leg::MANA_CHANGE && l.n & leg::CHANGE_BY_TARGET != 0)
        || ab.priced() & priced::BY_TARGET != 0
}

/// The number X a text-defined activation cost of `ab` counts for `slot`, when it has one: the count
/// of its "costs more" leg(s) that name no target (CR 107.3c, 602.2b), else `None`.
pub(in crate::control::activate) fn text_x<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> Result<Option<u32>, StepError> {
    let mut found = None;
    for l in ab.costs {
        if l.kind == leg::MANA_CHANGE && l.n & leg::MORE != 0 && l.n & leg::CHANGE_BY_TARGET == 0 {
            let n = counted(cx, (seat, slot, 0), (ab, l))?;
            found = Some(
                found
                    .unwrap_or(0u32)
                    .saturating_add(u32::try_from(n).unwrap_or(u32::MAX)),
            );
        }
    }
    Ok(found)
}

/// [`total`] with `target` as the ability's first target, 0 for none.
#[inline]
pub(in super::super) fn locked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
    target: u32,
) -> Result<Pips, StepError> {
    if moves(ab) {
        changed(cx, (seat, slot, target), ab)
    } else {
        Ok(ab.cost)
    }
}

/// [`locked`] of an ability whose cost [`moves`].
#[inline(never)]
fn changed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, target): (u8, u16, u32),
    ab: &Ability<'_>,
) -> Result<Pips, StepError> {
    cx.pull(ViewId::Chars)?;
    let prog = cx.env.derive.prog;
    let now = known(cx, (seat, slot), ab)?;
    let ab = now.as_ref().unwrap_or(ab);
    let mut out = ab.cost;
    let (mut more, mut less) = (0usize, 0usize);
    let (mut floored, mut floor) = (0usize, 0u8);
    if target != 0 && ab.priced() & priced::BY_TARGET != 0 {
        let asked = Asked {
            seat,
            source: ObjRef {
                slot,
                incarnation: 0,
            },
            sort: sort_of(prog, ab),
        };
        let c = abilities::change(
            cx.g,
            &cx.d.view(),
            prog,
            asked,
            Some(ObjRef::from_u32(target)),
        );
        (more, less, floored, floor) = (c.more, c.less, c.floored, c.floor);
    }
    // Engine point: what costs more costs less.
    let more_bit = if gx_state::mutant::on("activation-cost-more-is-less") {
        0
    } else {
        leg::MORE
    };
    for l in ab.costs {
        match l.kind {
            leg::MANA_CHANGE if l.n & more_bit != 0 => {
                more = more.saturating_add(counted(cx, (seat, slot, target), (ab, l))?);
            }
            leg::MANA_CHANGE => {
                let n = counted(cx, (seat, slot, target), (ab, l))?;
                less = less.saturating_add(coloured(&mut out, l, n));
            }
            leg::LESS_BY_OWN_COST => less = less.saturating_add(own_cost(cx, slot, &mut out)),
            _ => {}
        }
    }
    if is_boast(ab) {
        less = less.saturating_add(boast_cut(cx, seat, slot));
    }
    // What other objects take off beyond the printed cost comes off what is added here (CR 601.2f).
    more = usize::from(ab.after_cut(u8::try_from(more).unwrap_or(u8::MAX)));
    let defer = has_generic_x(ab);
    let (m, l, f, fl) = if defer {
        (
            more,
            less.saturating_add(usize::from(ab.cut_left())),
            floored.saturating_add(usize::from(ab.floor_cut())),
            floor.max(ab.floor()),
        )
    } else {
        (more, less, floored, floor)
    };
    let n = out[GENERIC];
    let (_, _, _, excess) = settle(&mut out, n, m, l, f, (fl, ab.hybrids()), defer);
    // Engine point: what the generic part has no more of takes coloured mana.
    if excess > 0 && gx_state::mutant::on("activation-cost-less-takes-colours") {
        out = [0; 8];
    }
    Ok(out)
}

/// Takes `n` mana of the type that the `MANA_CHANGE` leg `l` names off `out`: how much comes off the generic
/// part, all of it for a change of generic mana and else what `out` has no more of (CR 118.7a, 118.7c).
fn coloured(out: &mut Pips, l: &Leg, n: usize) -> usize {
    let of = usize::from((l.n & leg::CHANGE_TYPE) >> leg::CHANGE_TYPE.trailing_zeros());
    let Some(t) = of.checked_sub(1) else {
        return n;
    };
    // Engine point: a change of coloured mana is one of generic mana.
    if gx_state::mutant::on("activation-cost-colour-kept") {
        return n;
    }
    take(out, t, n)
}

/// Takes up to `n` symbols of type `t` off `out`: how many found none there.
fn take(out: &mut Pips, t: usize, n: usize) -> usize {
    let Some(have) = out.get_mut(t) else {
        return n;
    };
    let took = n.min(usize::from(*have));
    *have = have.saturating_sub(u8::try_from(took).unwrap_or(u8::MAX));
    n - took
}

/// The number that the routine of `ab` counts for its `MANA_CHANGE` leg `l`, with the activator as "you"
/// the object in `slot` as the source and `target` as the target (CR 601.2f, 109.5).
fn counted<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, target): (u8, u16, u32),
    (ab, l): (&Ability<'_>, &Leg),
) -> Result<usize, StepError> {
    // Engine point: the number changes nothing.
    if gx_state::mutant::on("activation-cost-number-ignored") {
        return Ok(0);
    }
    // Engine point: "you" is the next player.
    let seat = if gx_state::mutant::on("activation-cost-number-of-the-next-seat") {
        (seat + 1) % u8::try_from(cx.g.regions().n).unwrap_or(1).max(1)
    } else {
        seat
    };
    let Some(incarnation) =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .map(|s| s.incarnation)
    else {
        return Ok(0);
    };
    // The next number starts where one ends, and one empty op stands behind the text of every routine.
    let from = l.n & leg::CHANGE_AT;
    let next = ab.costs.iter().filter(|l| l.kind == leg::MANA_CHANGE);
    let next = next.map(|l| l.n & leg::CHANGE_AT).filter(|&at| at > from);
    let end = ab.effect.ops.len().saturating_sub(1);
    let read = CountRead {
        from,
        to: match next.min() {
            Some(at) => at,
            None => u16::try_from(end).map_err(|_| StepError::Exec(0))?,
        },
        ..CountRead::default()
    };
    // The source is read as a spell reads itself: there is no object on the stack yet.
    let o = ObjRef { slot, incarnation };
    read_count_of(cx, (o, seat), (false, &ab.effect), read, target)
}

/// Takes the mana cost of the permanent in `slot` off the coloured and colourless parts of `out`
/// when it entered this turn, and returns what comes off the generic part: its generic and snow
/// mana, and each symbol whose type `out` has no more of (CR 702.193a, 702.193b, 118.7b to 118.7g).
///
/// Not covered, and refused by name before a program is made:
/// - a floor of one mana (CR 601.2f), which would come after this: `gx-front::lower::costred::abilities`
///   has none, and neither does a change of the cost of power-up abilities compile, so nothing comes before it;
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
    if !new || mutant::on("power-up-cut-ignored") {
        return 0;
    }
    let prog = cx.env.derive.prog;
    let Some((cost, flex)) = gx_view::chars::get(&cx.d.view(), si)
        .and_then(|e| gx_view::chars::devotion::mana_cost(prog, cx.g.regions().patches, e.copy))
    else {
        return 0;
    };
    let mut take = |t: usize, n: u8| take(out, t, n.into());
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
fn is_boast(ab: &Ability<'_>) -> bool {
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
            kind: leg::REQUIRES_CONTROL,
            n: u16::from(r.n),
            filter: r.filter,
        };
        let n = usize::from(super::requires::count(cx, seat, slot, &l));
        cut = cut.saturating_add(n.saturating_mul(usize::from(r.n) * times));
    }
    cut
}
