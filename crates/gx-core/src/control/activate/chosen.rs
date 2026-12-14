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
//!    mana and has one chosen leg of the kinds above, for one object.
//! 2. Its object is the lowest-slot one among those that are no source the
//!    payment may still use, then the lowest among the mechanical sources,
//!    then the source (the ability's own or another) that leaves the potential
//!    the most units. The pick is the rule's, never posed (the
//!    frame carries [`super::flag::AUTO`]): [`victim`].
//! 3. A ready source about to be given up is first activated for its own
//!    mana when it is mechanical, so what it adds is in the pool: [`step`]
//!    returns that activation, and the next opening gives the tapped source up.
//! 4. An ability whose cost taps other untapped permanents ([`the_tap`]) is
//!    tried the same way, but only while enough permanents that make no mana
//!    are left to pay the tap, each the lowest slot first ([`idle`]); a
//!    source the payment could still use is never tapped for the cost.

use gx_prog::spell::{Ability, Leg, leg};
use gx_prog::spell_legs;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::costs::{self, SLOT_BASE, Who};
use super::{
    Bar, Ctx, FrameRef, GameStore, SLOT_WORDS, StepError, ability_of, bits, flag, mana_mask,
    potential::{chosen_ty, free, life_cost, merge_all},
    try_potential_into_without, try_ready, walk,
};
use crate::control::cast::autopay::{mechanical_admit, pure_ops_admit};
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
            k if costs::takes_objects(k) || k == leg::TAP_UNTAPPED || k == leg::TAP_POWER => {
                return None;
            }
            _ => {}
        }
    }
    found
}

/// The one tap leg of `ab` ([`leg::TAP_UNTAPPED`], any count) when it has that
/// and no other chosen or tap leg: the shape rule 4 pays.
fn the_tap(ab: &Ability<'_>) -> Option<Leg> {
    let mut found = None;
    for l in ab.costs {
        match l.kind {
            leg::TAP_UNTAPPED => {
                if found.replace(*l).is_some() {
                    return None;
                }
            }
            k if costs::takes_objects(k) || k == leg::TAP_POWER => return None,
            _ => {}
        }
    }
    found
}

/// The permanents tap leg `l` of `ab` (on the source in `slot`) could take that
/// make no mana now, lowest slot first, at most `l.n` of them.
fn idle<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    l: &Leg,
    admit: u128,
) -> Result<([u16; 4], usize), StepError> {
    let who: Who = (
        seat,
        slot,
        costs::removes_self(ab),
        ab.tap.then_some(slot),
        None,
    );
    let mut set = [0u32; SLOT_WORDS];
    costs::each_unordered(cx, l, who, |s| {
        if let Some(w) = set.get_mut(usize::from(s) / 32) {
            *w |= 1 << (s % 32);
        }
        true
    });
    let (mut out, mut n) = ([0u16; 4], 0);
    for c in bits(&set) {
        if n < usize::from(l.n)
            && let Some(at) = out.get_mut(n)
            && !ready_source(cx, seat, c, admit)?.0
        {
            *at = c;
            n += 1;
        }
    }
    Ok((out, n))
}

/// Whether the permanent in `slot` has a ready mana ability, and the lowest
/// index of a ready mechanical one (`admit`).
fn ready_source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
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

/// How much the potential still adds without the permanent in `slot`.
fn units_without<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<u32, StepError> {
    let mut s = Supply::of([0; gx_state::event::mana::CELLS]);
    try_potential_into_without(cx, seat, ([Some(slot), None], None), &mut s)?;
    Ok(s.units())
}

/// The rank of the candidate in `slot` (0: no source; 1: a mechanical source,
/// made first; 2: the ability's own source; 3: another source) and its ready
/// mechanical ability.
fn rank_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: Who,
    slot: u16,
    admit: u128,
) -> Result<(u8, Option<u8>), StepError> {
    let own = slot == who.1;
    Ok(match ready_source(cx, who.0, slot, admit)? {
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
    admit: u128,
) -> Result<Option<Pick>, StepError> {
    let mut set = [0u32; SLOT_WORDS];
    costs::each_unordered(cx, l, who, |s| {
        if let Some(w) = set.get_mut(usize::from(s) / 32) {
            *w |= 1 << (s % 32);
        }
        true
    });
    let battlefield = l.kind != spell_legs::EXILE_FROM_GRAVEYARD;
    let mut best: Option<(u8, u16, Option<u8>)> = None;
    // A live one: the units the potential keeps, the rank, the slot.
    let mut live: Option<(u32, u8, u16)> = None;
    for slot in bits(&set) {
        let (rank, mech) = if battlefield {
            rank_of(cx, who, slot, admit)?
        } else {
            (0, None)
        };
        if rank < 2 {
            if best.is_none_or(|(r, _, _)| rank < r) {
                best = Some((rank, slot, mech));
            }
            continue;
        }
        let left = units_without(cx, who.0, slot)?;
        if live.is_none_or(|(n, r, _)| left > n || (left == n && rank < r)) {
            live = Some((left, rank, slot));
        }
    }
    Ok(match (best, live) {
        (Some((_, slot, mech)), _) => Some(Pick {
            slot,
            mech,
            live: false,
        }),
        (None, Some((_, _, slot))) => Some(Pick {
            slot,
            mech: None,
            live: true,
        }),
        _ => None,
    })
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
    if auto && l.kind == leg::TAP_UNTAPPED && the_tap(ab).is_some() {
        // Rule 4: a permanent that makes no mana pays the tap.
        let (picks, n) = idle(cx, (who.0, who.1), ab, l, 0)?;
        let Some(&c) = picks.first().filter(|_| n > 0) else {
            return Ok(false);
        };
        costs::resume(cx, f, ab, code(class::CHOOSE, u32::from(c) + SLOT_BASE))?;
        return Ok(true);
    }
    if !auto || l.n != 1 || the_leg(ab).is_none() {
        return Ok(false);
    }
    let Some(p) = victim(cx, l, who, 0)? else {
        return Ok(false);
    };
    costs::resume(
        cx,
        f,
        ab,
        code(class::CHOOSE, u32::from(p.slot) + SLOT_BASE),
    )?;
    Ok(true)
}

/// The rule's next activation (module doc), `None` when the ability of no
/// source applies.
pub(crate) fn try_first_chosen<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    total: &impl crate::cost::PipCost,
    admit: u128,
) -> Result<Option<(u16, u8)>, StepError> {
    let total = total.wide();
    let mut full = Supply::of([0; gx_state::event::mana::CELLS]);
    try_potential_into_without(
        cx,
        seat,
        ([bar.reserved(), None], bar.lost.as_ref()),
        &mut full,
    )?;
    if !mana::pays(&full, &total, admit) {
        return Ok(None);
    }
    let mut found: Option<(u16, u8, Leg)> = None;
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
            let Some(l) = the_leg(&ab)
                .filter(|l| l.n == 1)
                .or_else(|| the_tap(&ab))
                .filter(|_| ab.mana && free(&ab) && mask != 0)
            else {
                continue;
            };
            // A tap needs enough permanents that make no mana: the rule never
            // poses that pick (rule 4).
            if l.kind == leg::TAP_UNTAPPED
                && idle(cx, (seat, slot), &ab, &l, admit)?.1 < usize::from(l.n)
            {
                continue;
            }
            if life_cost(&ab) == 0 && !bar.bars(slot, &ab) && try_ready(cx, seat, slot, &ab, true)?
            {
                found = Some((slot, i, l));
                return Ok(false);
            }
        }
        Ok(true)
    })?;
    let Some((slot, i, l)) = found else {
        return Ok(None);
    };
    let prog = cx.env.derive.prog;
    let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
        return Ok(None);
    };
    if l.kind == leg::TAP_UNTAPPED {
        return Ok(Some((slot, i)));
    }
    let who = (seat, slot, costs::removes_self(&ab), None, None);
    // A mechanical source about to be given up makes its mana first.
    let Some(p) = victim(cx, &l, who, admit)? else {
        return Ok(None);
    };
    if let Some(vi) = p.mech {
        return Ok(Some((p.slot, vi)));
    }
    if p.live {
        // The object is a source: the total must stay payable without it.
        let mut s = Supply::of([0; gx_state::event::mana::CELLS]);
        try_potential_into_without(
            cx,
            seat,
            ([Some(p.slot), bar.reserved()], bar.lost.as_ref()),
            &mut s,
        )?;
        let src = (chosen_ty(cx, slot), mana::slot_is_snow(&*cx.d, slot));
        merge_all(cx, &mut s.cells, &ab, seat, Some(slot), src);
        if !mana::pays(&s, &total, admit) {
            return Ok(None);
        }
    }
    Ok(Some((slot, i)))
}
