//! `gx-core::control::activate::filter::judged`: the payment judge asked about the mana a
//! filter's own cost takes from the pool during a payment (CR 601.2g, 605.3a, 118.3a).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md),
//! "A source that costs mana, last".
//!
//! [`After::pays`](super::After::pays) counts, and can count one permanent twice: for mana, and
//! for what the play's own cost or another source takes. The judge does not, so units after
//! which it is certain that nothing pays give way to others.

use core::cell::Cell;

use super::*;
use crate::control::activate::{ability_of, frame_ability, mana_mask, question as source};
use crate::control::question::{self, Asked, Change, Used};
use crate::judge::Answer;

/// The payment once a filter is activated, its cost not yet paid.
pub(super) struct Judged {
    all: Asked,
    used: Used,
}

impl Judged {
    /// The payment of frame `parent` with mana ability `ab` of the permanent in `slot` activated;
    /// `None` where the judge is not asked: outside a mana window, for the cost of a mana ability
    /// inside another payment, or for an ability the question does not hold ([`Asked::used`]).
    pub(super) fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        parent: FrameRef,
        (slot, ab): (u16, &Ability<'_>),
    ) -> Result<Option<Self>, StepError> {
        let window = match parent.kind {
            FrameKind::Cast => crate::control::cast::stage::MANA,
            FrameKind::Activate => super::super::stage::MANA,
            _ => return Ok(None),
        };
        // A forage is one of two costs (CR 701.61a). Engine point (wrong): the count alone picks.
        if parent.pc != window
            || ab
                .costs
                .iter()
                .any(|l| l.kind == gx_prog::spell_legs::FORAGE)
            || gx_state::mutant::on("filter-choice-not-judged")
        {
            return Ok(None);
        }
        // A plan for the cost of a mana ability does not know what the payment around it needs
        // (CR 605.3a), and here a yes counts too ([`Self::nearest`]).
        let mana =
            parent.kind == FrameKind::Activate && frame_ability(cx, parent).is_some_and(|a| a.mana);
        let around = cx.frame(parent.below).map(|f| f.kind);
        if mana && matches!(around, Some(FrameKind::Cast | FrameKind::Activate)) {
            return Ok(None);
        }
        let Some(add) = source::coming(cx, slot, ab)? else {
            return Ok(None);
        };
        let (Some(i), Ok(all)) = (
            index(cx, slot, ab)?,
            question::window_with(cx, parent, add.ways(), None),
        ) else {
            return Ok(None);
        };
        Ok(all.used(slot, i).map(|used| Self { all, used }))
    }

    /// The activations left to do once the cost took `take` units from each cell of the pool.
    pub(super) fn steps(&self, take: &[u16; unit::CELLS]) -> Result<u32, Answer> {
        self.used.steps(take)
    }

    /// The same before this activation: the question without the mana it adds.
    fn now(&self) -> Result<u32, Answer> {
        let gone = self.all.bits(|s| s == u16::MAX);
        self.all.to_do(&Change {
            gone,
            ..Change::default()
        })
    }

    /// The first of the [`ways`] to pay the cost of `ab` after which the fewest activations are
    /// left to do; `None` when the judge knows of none after which fewer than `than` are.
    pub(super) fn nearest(
        &self,
        ab: &Ability<'_>,
        state: (&[u32; unit::CELLS], u128),
        than: u32,
    ) -> Option<[u16; unit::CELLS]> {
        let best = Cell::new((than, None));
        ways(ab, state, &|t| {
            let n = self.steps(t).unwrap_or(u32::MAX);
            if n < best.get().0 {
                best.set((n, Some(*t)));
            }
            n == 0
        });
        best.get().1
    }
}

/// Which mana ability of the permanent in `slot` `ab` is.
fn index<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
) -> Result<Option<u8>, StepError> {
    let mask = mana_mask(cx, slot)?;
    let prog = cx.env.derive.prog;
    Ok((0..64u8).filter(|i| mask >> i & 1 != 0).find(|&i| {
        let x = ability_of(cx.g, &*cx.d, prog, slot, i);
        x.is_some_and(|x| x.effect.routine == ab.effect.routine)
    }))
}

/// The units that filter `f` takes for its cost ([`spare`]): those of the count, and where it finds
/// none, or none that brings the payment nearer, those of the judge's plan. `None` when neither
/// knows of any that lets the payment go on. `p.nearer` is left on where the count's own units bring
/// the payment nearer.
pub(super) fn picked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    p: &mut Probe<'_>,
    f: (u16, &Ability<'_>, u8),
    state: (&[u32; unit::CELLS], u128),
    (parent, judge): (FrameRef, Option<&Judged>),
) -> Result<Option<[u16; unit::CELLS]>, StepError> {
    let taken = spared(cx, p, f, state, (parent, None))?;
    let Some(judge) = judge else {
        return Ok(taken);
    };
    // Engine point (wrong): units after which the payment is not refused will do.
    if gx_state::mutant::on("filter-choice-not-refused-will-do") {
        let refused = taken.is_none_or(|t| judge.steps(&t) == Err(Answer::No));
        return match refused {
            true => spared(cx, p, f, state, (parent, Some(judge))),
            false => Ok(taken),
        };
    }
    if p.nearer
        && let Some(t) = kept_payable(cx, p, f, state, (parent, judge, taken))?
    {
        return Ok(Some(t));
    }
    // A unit turned into its like, again and again, ends no payment.
    p.nearer = false;
    Ok(judge.nearest(f.1, state, u32::MAX).or(taken))
}

/// `taken`, which the count takes, unless other units leave fewer activations to do by the judge's
/// plan: so every pick brings the end nearer. Where the judge is certain that nothing pays after
/// it (the count can use a permanent twice), the next that the count takes, that brings the
/// payment nearer and that the judge does not refuse.
fn kept_payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    p: &mut Probe<'_>,
    f: (u16, &Ability<'_>, u8),
    state: (&[u32; unit::CELLS], u128),
    (parent, judge, taken): (FrameRef, &Judged, Option<[u16; unit::CELLS]>),
) -> Result<Option<[u16; unit::CELLS]>, StepError> {
    let Some(t) = taken else {
        return Ok(None);
    };
    let said = judge.steps(&t);
    if said != Err(Answer::No) {
        let n = said.unwrap_or(u32::MAX);
        // Nothing left to do: no other units are better.
        let better = if n == 0 {
            None
        } else {
            judge.nearest(f.1, state, n)
        };
        // The count thinks of its own units.
        p.nearer &= better.is_none();
        return Ok(better.or(taken));
    }
    let next = spared(cx, p, f, state, (parent, Some(judge)))?;
    Ok(next.filter(|_| p.nearer))
}

/// Whether automatic payment gets nearer to its end with filter `f`, which has no limit, activated
/// now: [`spare`] picks the mana for its cost, and may have to pick other mana than the count
/// thinks of. The activations still to do by the judge's plan have to get fewer, or stay as many
/// while the count's own units bring it nearer: without that, the same step would be taken again
/// and again.
pub(super) fn ends<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    p: &mut Probe<'_>,
    (slot, i, cap): (u16, u8, u8),
    pool: &[u32; unit::CELLS],
) -> Result<bool, StepError> {
    // One kind of unit: there is nothing to pick.
    if pool.iter().filter(|&&c| unit::count(c) > 0).count() < 2 {
        return Ok(true);
    }
    // Engine point (wrong): with other mana to choose from, nothing is activated.
    if gx_state::mutant::on("autopay-leaves-a-choice-of-mana") {
        return Ok(false);
    }
    let prog = cx.env.derive.prog;
    let (Some(parent), Some(ab)) = (cx.top(), ability_of(cx.g, &*cx.d, prog, slot, i)) else {
        return Ok(true);
    };
    let Some(judge) = Judged::of(cx, parent, (slot, &ab))? else {
        return Ok(true);
    };
    let (f, state) = ((slot, &ab, cap), (pool, own_cost_admit(cx, slot)?));
    let take = picked(cx, p, f, state, (parent, Some(&judge)))?;
    let near = core::mem::replace(&mut p.nearer, true);
    p.help = None;
    let Some(take) = take else {
        return Ok(false);
    };
    // Both numbers are from one question. Where either is not known, or both are the same, the
    // count tells, whose pips owed get fewer.
    Ok(match (judge.steps(&take), judge.now()) {
        (Err(Answer::No), _) | (_, Err(Answer::No)) => false,
        (Ok(n), Ok(now)) => n < now || (n == now && near),
        _ => near,
    })
}
