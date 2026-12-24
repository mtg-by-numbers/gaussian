//! `gx-core::control::activate::tap_cost::pick`: which permanents the question "which one
//! to tap" of a mana ability's cost lists while another cost is being paid (CR 601.2g,
//! 605.3a, 118.3; #6734).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Dead ends".
//!
//! The window lists the ability when some choice of what it taps keeps the total payable
//! ([`another::judge`]). The question that follows asks the same of each candidate: some
//! set the cost can still tap that holds it must leave a payment. What a set leaves is
//! judged from above ([`More`]), so a candidate is dropped only when no way of going on
//! pays; in doubt all are listed, and so they are when none pays: the question has an answer.

use super::super::potential::{life_cost, manatrig, pays_for_taps};
use super::super::*;
use super::another::{after, made_of, supply};
use super::more::More;
use super::*;
use crate::control::FrameKind;
use crate::mana::Supply;
use gx_state::event::mana as unit;
use gx_state::mutant::limit::{self, Limit};

/// What is tapped once a set is: another cost can still give it up (CR 701.21a).
#[derive(Clone, Copy)]
struct Gone<'a>(Option<u16>, &'a [u32; SLOT_WORDS]);

impl SkipSlots for Gone<'_> {
    fn skipped(&self, slot: u16) -> bool {
        self.0 == Some(slot)
    }
    fn tapped(&self, slot: u16) -> bool {
        SkipSlots::skipped(self.1, slot)
    }
}

/// The candidates the question of frame `f`, a mana ability `ab` with `done` picks made,
/// must not list; `None` when it lists all.
pub(in crate::control::activate) fn dead<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    done: u16,
) -> Result<Option<[u32; SLOT_WORDS]>, StepError> {
    let taps = ab.costs.iter().any(|l| l.kind == leg::TAP_UNTAPPED);
    if !ab.mana || !taps || gx_state::mutant::on("tap-pick-lists-every-permanent") {
        return Ok(None);
    }
    let Some(parent) = cx.frame(f.below) else {
        return Ok(None);
    };
    // Outside a payment any is as good (CR 605.3a).
    let window = match parent.kind {
        FrameKind::Cast => crate::control::cast::stage::MANA,
        FrameKind::Activate => stage::MANA,
        _ => return Ok(None),
    };
    if parent.pc != window {
        return Ok(None);
    }
    let dead = of_payment(cx, (f, parent), ab, done)?;
    super::given::dead(cx, (f, parent), ab, done, dead)
}

impl TapCost {
    /// Leaves out the source `bar`'s activation keeps for its own cost. The question never lists
    /// it, so it is no way of going on either: were it the only one that pays, no answer would be
    /// left (CR 118.3). Engine point (wrong): it is one.
    fn spare_source(&mut self, bar: &Bar) {
        if gx_state::mutant::on("tap-pick-counts-the-source") {
            return;
        }
        for (i, w) in (0u16..).zip(&mut self.cands) {
            let kept = |b: &u16| bar.outer_keeps(i * 32 + b, true);
            (0..32).filter(kept).for_each(|b| *w &= !(1 << b));
        }
    }
}

/// [`dead`] for a question asked inside the payment of `parent`.
#[cold]
#[inline(never)]
fn of_payment<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, parent): (FrameRef, FrameRef),
    ab: &Ability<'_>,
    done: u16,
) -> Result<Option<[u32; SLOT_WORDS]>, StepError> {
    let (seat, slot) = costs::payer(cx, f);
    let Some(mut cost) = TapCost::of(cx, (seat, slot), ab)? else {
        return Ok(None);
    };
    let bar = crate::control::pay::bar(cx, parent)?;
    cost.spare_source(&bar);
    let n = (cost.n as usize).saturating_sub(usize::from(done));
    let (mut held, mut k) = ([0u16; GUARD_MAX], 0usize);
    for c in bits(&cost.cands) {
        let Some(h) = held.get_mut(k) else {
            return Ok(None);
        };
        (*h, k) = (c, k + 1);
    }
    let held = held.get(..k).unwrap_or(&[]);
    // No choice is left, or too many sets to try.
    if n == 0 || k <= n || limit::over(Limit::Sets, n > TAP_SET_MAX || sets(k, n) > SETS_MAX) {
        return Ok(None);
    }
    // What a walk does not decide: help beside mana (convoke, improvise, delve), mana a
    // tap trigger adds (CR 106.12a), and life or an object other than by a tap.
    if crate::control::cast::convoke::tap_pay_face(cx, parent)?.is_some()
        || manatrig::adds_on_tap(cx, seat)?
        || costs::removes_self(ab)
        || loose(cx, seat)?
    {
        return Ok(None);
    }
    let total = cx.read_plan(usize::from(parent.at));
    let admit = crate::control::admit::admit(cx, parent)?;
    let made = made_of(cx, (seat, slot), (0, ab), false)?;
    let (own, approx) = (ab.tap.then_some(slot), cx.env.mana_approx);
    let more = More::of(cx, seat, &bar)?;
    let mut live = [0u32; SLOT_WORDS];
    some_set(held, None, n, &mut |set| {
        // Every candidate of the set is known to stay open.
        let open = |live: &[u32; SLOT_WORDS]| {
            let mut s = set.into_iter().flatten();
            s.all(|c| SkipSlots::skipped(live, c))
        };
        if open(&live) {
            return Ok(false);
        }
        let (mut s, mut met) = (Supply::of([0; unit::CELLS]), Met::new());
        supply(cx, seat, (own, set, 0), &bar, (&mut s, &mut met))?;
        let mut pays = made.pays(&s, &total, admit);
        let (tapped, lost) = after(own, set, &bar);
        if !pays {
            let who = (
                seat,
                Gone(bar.reserved(), &tapped),
                Some(&lost),
                bar.outer_reserved(),
            );
            pays_for_taps(cx, who, bar.spends(0), &met, &mut |s| {
                pays |= made.pays(s, &total, admit);
                pays
            })?;
        }
        // Engine point (wrong): a walk that counts a tap cost short is taken at its word.
        if !pays && !gx_state::mutant::on("tap-pick-short-walk-unsaid") {
            let may = more.may_pay(cx, (seat, 0, &bar), (&tapped, &lost), (&s, 1), |s| {
                u64::from(made.pays(s, &total, admit))
            })?;
            pays = may != 0;
        }
        if pays {
            for c in set.into_iter().flatten() {
                if let Some(w) = live.get_mut(usize::from(c) / 32) {
                    *w |= 1 << (c % 32);
                }
            }
        }
        Ok::<_, StepError>(live == cost.cands)
    })?;
    if cx.env.mana_approx != approx || live == [0; SLOT_WORDS] || live == cost.cands {
        return Ok(None);
    }
    let mut dead = cost.cands;
    dead.iter_mut().zip(&live).for_each(|(d, l)| *d &= !l);
    Ok(Some(dead))
}

/// Whether some mana ability of `seat` takes life or, other than by a tap, an object: a
/// walk pays it in one way, and another way may pay more.
fn loose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<bool, StepError> {
    let (prog, mut found) = (cx.env.derive.prog, false);
    walk(cx, seat, true, true, |cx, slot, want| {
        let at = plain::face_of(cx.g, &*cx.d, prog, slot);
        found |= (0..64u8).filter(|i| want >> i & 1 != 0).any(|i| {
            plain::ability_in(&*cx.d, prog, at, slot, i).is_some_and(|(ab, _)| {
                let gives = |k: u8| k != leg::TAP_UNTAPPED && costs::takes_objects(k);
                ab.mana && (life_cost(&ab) != 0 || ab.costs.iter().any(|l| gives(l.kind)))
            })
        });
        Ok(!found)
    })?;
    Ok(found)
}
