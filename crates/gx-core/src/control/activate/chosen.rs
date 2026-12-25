//! `gx-core::control::activate::chosen`: automatic payment through a mana
//! ability whose cost gives up another object it chooses (a sacrifice of a
//! permanent, an exile from the graveyard; CR 605.1a, 601.2g, 118.10).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Automatic payment", rule 3.
//!
//! The listing counts such an ability as one unit per object it can use
//! (`potential::legs`), each object once. The rule tries it after the
//! self-sacrificing ones, and only while the potential (the pool, what every
//! source can still add) pays the locked total:
//!
//! 1. The ability is the lowest slot and index that is ready, adds constant
//!    mana, has one chosen leg of the kinds above, for one object, and leaves
//!    the total payable once both are spent.
//! 2. Its object is the lowest-slot one among those that are no source the
//!    payment may still use, then the lowest among the mechanical sources,
//!    then the source (the ability's own or another) that leaves the potential
//!    the most units. The pick is the rule's, never posed (the
//!    frame carries [`super::flag::AUTO`]): [`victim`].
//! 3. A ready source about to be given up is first activated for its own
//!    mana when it is mechanical, so what it adds is in the pool: [`step`]
//!    returns that activation, and the next opening gives the tapped source up.

use gx_prog::spell::{Ability, Leg, leg};
use gx_prog::spell_legs;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::costs::{self, SLOT_BASE, Who};
use super::{
    Bar, Ctx, FrameRef, GameStore, SLOT_WORDS, StepError, ability_of, bits, flag, mana_mask,
    potential::{chosen_ty, free, life_cost, merge_all},
    try_potential_into_bar, try_potential_into_without_life, try_ready, walk,
};
use crate::control::cast::autopay::{mechanical_admit, pure_ops_admit};
use crate::control::question::hand::has;
use crate::legal::{class, code};
use crate::mana::{self, Supply};

/// The one chosen leg of `ab` this rule pays, if it has exactly that and no
/// other chosen or tap leg.
fn the_leg(ab: &Ability<'_>) -> Option<Leg> {
    let mut found = None;
    for l in ab.costs {
        match l.kind {
            leg::SACRIFICE | leg::SACRIFICE_OTHER | spell_legs::EXILE_FROM_GRAVEYARD => {
                if found.replace(*l).is_some() {
                    return None;
                }
            }
            k if costs::takes_objects(k) || k == leg::TAP_UNTAPPED || spell_legs::taps_power(k) => {
                return None;
            }
            _ => {}
        }
    }
    found
}

/// Whether the permanent in `slot` has a ready, unbarred mana ability, and the
/// lowest index of a ready mechanical one (`admit`).
fn ready_source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    bar: &Bar,
    admit: u128,
) -> Result<(bool, Option<u8>), StepError> {
    let prog = cx.env.derive.prog;
    let (mut any, mut mech) = (false, None);
    let mut want = mana_mask(cx, slot)?;
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
            break;
        };
        if bar.bars(slot, &ab) {
            continue;
        }
        // A source that costs mana is live while it is on the battlefield:
        // what pays it is not decided yet.
        if ab.mana && (ab.cost != [0; 8] || try_ready(cx, seat, slot, &ab, true)?) {
            any = true;
            if mech.is_none() && mechanical_admit(&ab, admit) != 0 {
                mech = Some(i);
            }
        }
    }
    Ok((any, mech))
}

/// The object the rule gives up for leg `l` of the ability of `who`'s source
/// (module doc, rule 2): its slot, the index of its ready mechanical ability
/// when it has one (to be activated first, else it is given up as it is), and
/// whether it is a source the payment may still use (so giving it up has to
/// keep the total payable).
pub(super) struct Pick {
    pub(super) slot: u16,
    pub(super) mech: Option<u8>,
    live: bool,
}

/// How much the potential still adds without the permanent in `slot` (and `bar`).
fn units_without<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    bar: &Bar,
) -> Result<u32, StepError> {
    let mut s = Supply::of([0; gx_state::event::mana::CELLS]);
    try_potential_into_without_life(
        cx,
        seat,
        (
            [Some(slot), bar.reserved()],
            bar.lost.as_ref(),
            bar.outer_reserved(),
        ),
        bar.spends(0),
        (&mut s, None, None),
    )?;
    Ok(s.units())
}

/// The rank of the candidate in `slot` (0: no source; 1: a mechanical source,
/// made first; 2: the ability's own source; 3: another source) and its ready
/// mechanical ability.
fn rank_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: Who,
    slot: u16,
    bar: &Bar,
    admit: u128,
) -> Result<(u8, Option<u8>), StepError> {
    let own = slot == who.1;
    Ok(match ready_source(cx, who.0, slot, bar, admit)? {
        (false, _) if !own => (0, None),
        (true, Some(m)) if !own => (1, Some(m)),
        _ => (if own { 2 } else { 3 }, None),
    })
}

/// The object the rule gives up (module doc, rule 2).
pub(super) fn victim<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    who: Who,
    bar: &Bar,
    admit: u128,
) -> Result<Option<Pick>, StepError> {
    victim_but(cx, l, who, bar, (admit, None))
}

/// [`victim`], not one of the slots `not`.
pub(super) fn victim_but<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    who: Who,
    bar: &Bar,
    (admit, not): (u128, Option<&[u32; SLOT_WORDS]>),
) -> Result<Option<Pick>, StepError> {
    let mut set = [0u32; SLOT_WORDS];
    costs::each_unordered(cx, l, who, |s| {
        if !bar.bars_victim(s)
            && not.is_none_or(|n| !has(n, s))
            && let Some(w) = set.get_mut(usize::from(s) / 32)
        {
            *w |= 1 << (s % 32);
        }
        true
    });
    let battlefield = l.kind != spell_legs::EXILE_FROM_GRAVEYARD;
    let mut best: Option<(u8, u16, Option<u8>)> = None;
    let mut live_set = [0u32; SLOT_WORDS];
    let mut any_live = false;
    for slot in bits(&set) {
        let (rank, mech) = if battlefield {
            rank_of(cx, who, slot, bar, admit)?
        } else {
            (0, None)
        };
        if rank == 0 {
            return Ok(Some(Pick {
                slot,
                mech,
                live: false,
            }));
        }
        if rank < 2 {
            if best.is_none_or(|(r, _, _)| rank < r) {
                best = Some((rank, slot, mech));
            }
            continue;
        }
        if best.is_none()
            && let Some(w) = live_set.get_mut(usize::from(slot) / 32)
        {
            *w |= 1 << (slot % 32);
            any_live = true;
        }
    }
    if let Some((_, slot, mech)) = best {
        return Ok(Some(Pick {
            slot,
            mech,
            live: false,
        }));
    }
    if !any_live {
        return Ok(None);
    }
    // Only when no rank 0/1 candidate existed do we evaluate `units_without`.
    let mut live: Option<(u32, u8, u16)> = None;
    for slot in bits(&live_set) {
        let (rank, _) = rank_of(cx, who, slot, bar, admit)?;
        let left = units_without(cx, who.0, slot, bar)?;
        if live.is_none_or(|(n, r, _)| left > n || (left == n && rank < r)) {
            live = Some((left, rank, slot));
        }
    }
    Ok(live.map(|(_, _, slot)| Pick {
        slot,
        mech: None,
        live: true,
    }))
}

/// Pays the chosen leg `l` of the mana ability in frame `f` by the rule's
/// pick, when automatic payment began the activation ([`super::flag::AUTO`])
/// and the leg is one this rule pays; whether it did.
pub(super) fn auto_pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    l: &Leg,
    who: Who,
) -> Result<bool, StepError> {
    let auto = cx.read(f.at as usize + super::FLAGS, 1) as u8 & flag::AUTO != 0;
    if !auto || l.n != 1 || the_leg(ab).is_none() {
        return Ok(false);
    }
    let bar = match cx
        .frame(f.below)
        .filter(|p| p.kind == super::super::FrameKind::Activate)
    {
        Some(outer) => super::try_frame_bar(cx, outer)?,
        None => Bar::NONE,
    };
    let Some(p) = victim(cx, l, who, &bar, 0)? else {
        return Ok(false);
    };
    let slot = super::sacrifice::auto::object(cx, f, (ab, l), (who, &bar), p.slot)?;
    costs::resume(cx, f, ab, code(class::CHOOSE, u32::from(slot) + SLOT_BASE))?;
    Ok(true)
}

/// Runs the filter step then the chosen step sharing one `full` potential walk.
pub(crate) fn try_first_filter_or_chosen<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    total: &crate::cost::WidePips,
    admit: u128,
) -> Result<Option<(u16, u8)>, StepError> {
    let mut full = Supply::of([0; gx_state::event::mana::CELLS]);
    try_potential_into_bar(cx, seat, &bar, &mut full)?;
    if !mana::pays(&full, total, admit) {
        return Ok(None);
    }
    if full.coupled.len != 0
        && let Some(hit) = super::filter::try_first_filter_with(cx, seat, bar, total, admit, full)?
    {
        return Ok(Some(hit));
    }
    try_first_chosen_body(cx, seat, bar, total, admit)
}

fn try_first_chosen_body<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    total: &crate::cost::WidePips,
    admit: u128,
) -> Result<Option<(u16, u8)>, StepError> {
    let mut pick: Option<(u16, u8)> = None;
    walk(cx, seat, true, true, |cx, slot, mut want| {
        if bar.reserved() == Some(slot) {
            return Ok(true);
        }
        let prog = cx.env.derive.prog;
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
                break;
            };
            let mask = pure_ops_admit(&ab, admit);
            let Some(l) = the_leg(&ab).filter(|l| l.n == 1 && ab.mana && free(&ab) && mask != 0)
            else {
                continue;
            };
            if life_cost(&ab) != 0 || bar.bars(slot, &ab) || !try_ready(cx, seat, slot, &ab, true)?
            {
                continue;
            }
            let who = (
                seat,
                slot,
                costs::removes_self(&ab),
                bar.outer_reserved(),
                None,
            );
            // A mechanical source about to be given up makes its mana first.
            let Some(p) = victim(cx, &l, who, &bar, admit)? else {
                continue;
            };
            if let Some(vi) = p.mech {
                pick = Some((p.slot, vi));
                return Ok(false);
            }
            // Without the object the total must stay payable: an ability of a type
            // it needs nothing of is not the one to spend it on (CR 601.2g, #6735).
            // The source's `{T}` is spent then too; a live object is judged with it,
            // as [`auto_pay`] picks it.
            let after = bar.tapped(slot, ab.tap && !p.live);
            let mut s = Supply::of([0; gx_state::event::mana::CELLS]);
            try_potential_into_without_life(
                cx,
                seat,
                (
                    [Some(p.slot), bar.reserved()],
                    after.lost.as_ref(),
                    bar.outer_reserved(),
                ),
                bar.spends(0),
                (&mut s, None, None),
            )?;
            let src = (chosen_ty(cx, slot), mana::slot_is_snow(&*cx.d, slot));
            merge_all(cx, &mut s.cells, &ab, seat, Some(slot), src);
            // Engine point (CR 601.2g): wrong, the first type is as good as any.
            let any = bar.beside || gx_state::mutant::on("autopay-spends-an-object-for-any-type");
            if !mana::pays(&s, total, admit) && (p.live || !any) {
                continue;
            }
            pick = Some((slot, i));
            return Ok(false);
        }
        Ok(true)
    })?;
    Ok(pick)
}

/// Whether `rest` (the pool and the sources a walk with every object lost
/// counts, no life spent) pays `total` with one of this rule's sources added,
/// given up for an object the payment spends nothing else of: no source the
/// payment may still use, or a mechanical one made first ([`victim`], not
/// live). `sacrifice::rest_pays` asks it once a permanent goes in every payment
/// anyway, for the life step (#6533) and the sacrifice step (#6541). One
/// activation only: a second would trade a permanent for the life the payer
/// would rather pay (rule 3 takes life before a permanent).
pub(super) fn try_one_covers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, bar): (u8, Bar),
    rest: &Supply,
    total: &crate::cost::WidePips,
    admit: u128,
) -> Result<bool, StepError> {
    let mut covers = false;
    walk(cx, seat, true, true, |cx, slot, all| {
        if bar.reserved() == Some(slot) {
            return Ok(true);
        }
        let (prog, mut want) = (cx.env.derive.prog, all);
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
                break;
            };
            let ok = |l: &Leg| l.n == 1 && ab.mana && free(&ab) && pure_ops_admit(&ab, admit) != 0;
            let Some(l) = the_leg(&ab).filter(ok) else {
                continue;
            };
            // A `{T}` one beside another mana ability: `rest` may count the
            // other, and the one tap pays only one of them.
            if life_cost(&ab) != 0
                || (ab.tap && all.count_ones() > 1)
                || bar.bars(slot, &ab)
                || !try_ready(cx, seat, slot, &ab, true)?
            {
                continue;
            }
            let who = (
                seat,
                slot,
                costs::removes_self(&ab),
                bar.outer_reserved(),
                None,
            );
            if victim(cx, &l, who, &bar, admit)?.is_none_or(|p| p.live) {
                continue;
            }
            let mut s = *rest;
            let src = (chosen_ty(cx, slot), mana::slot_is_snow(&*cx.d, slot));
            merge_all(cx, &mut s.cells, &ab, seat, Some(slot), src);
            if mana::pays(&s, total, admit) {
                covers = true;
                return Ok(false);
            }
        }
        Ok(true)
    })?;
    Ok(covers)
}
