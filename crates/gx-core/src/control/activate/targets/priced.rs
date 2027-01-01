//! `gx-core::control::activate::targets::priced`: the target of an ability whose mana cost asks about it
//! ("this ability costs {1} less to activate for each colour of the creature it targets", CR 601.2c,
//! 601.2f).
//!
//! The target is chosen before the total is locked, and an activation begun must be one that can be paid:
//! - the listing takes the least total that a legal target gives ([`least`]);
//! - the decision offers the targets whose total the payment search pays ([`offer`], [`takes`]);
//! - the total that is locked asks the target chosen ([`chosen`]).
//!
//! No other ability comes here: [`costs::reduce::by_target`] is false for it.

use gx_prog::filter::MAX_TARGET_REFS;
use gx_prog::spell::{Ability, GENERIC, Pips, leg};
use gx_state::event::stack_word;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::super::cast::candidates::candidates_with;
use super::super::super::cast::candidates::feasible::joint::object_of;
use super::super::super::{Ctx, FrameRef, GameStore, StepError};
use super::super::{afford, costs, flex, xcost};
use crate::legal::{Sink, class, code};

/// Candidates read in one walk of the board.
const BLOCK: usize = 32;

/// The first legal candidates of the first target of `ab` above code `after`, ascending, and how many.
fn block<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, src, me): (u8, ObjRef, u16),
    ab: &Ability<'_>,
    after: Option<u32>,
) -> Result<([u32; BLOCK], usize), StepError> {
    let (mut out, mut n) = ([0; BLOCK], 0);
    if let Some(t) = ab.effect.targets.first() {
        let none = [0; MAX_TARGET_REFS];
        candidates_with(cx, t, me, (seat, src.to_u32()), Some(&none), |c| {
            if after.is_none_or(|a| c > a)
                && let Some(o) = out.get_mut(n)
            {
                (*o, n) = (c, n + 1);
            }
            n < BLOCK
        })?;
    }
    Ok((out, n))
}

/// Calls `each` with every legal candidate, until it returns `false`.
fn every<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: (u8, ObjRef, u16),
    ab: &Ability<'_>,
    mut each: impl FnMut(&mut Ctx<'_, '_, J, L, G, C>, u32) -> Result<bool, StepError>,
) -> Result<(), StepError> {
    let mut after = None;
    loop {
        let (codes, n) = block(cx, who, ab, after)?;
        for &c in codes.iter().take(n) {
            if !each(cx, c)? {
                return Ok(());
            }
            after = Some(c);
        }
        if n < BLOCK {
            return Ok(());
        }
    }
}

/// The least total mana cost of `ab` of the object in `slot` that a legal target gives, its cost with no
/// target when there is none (CR 601.2f).
#[inline(never)]
pub(in crate::control::activate) fn least<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
) -> Result<Pips, StepError> {
    let mut best: Option<Pips> = None;
    let src = cx.g.regions().slots.get(usize::from(slot)).map(|s| ObjRef {
        slot,
        incarnation: s.incarnation,
    });
    let who = (seat, src.unwrap_or(ObjRef::NONE), u16::MAX);
    // Only the generic part differs from target to target, so the least is one array.
    every(cx, who, ab, |cx, c| {
        let v = object_of(cx, c);
        let t = costs::reduce::locked(cx, seat, slot, ab, v)?;
        best = Some(best.map_or(t, |b| b.min(t)));
        Ok(best.is_some_and(|b| b.get(GENERIC) != Some(&0)))
    })?;
    // Engine point: the listing takes the cost as it is printed.
    if gx_state::mutant::on("activation-target-cost-listed-in-full") {
        return Ok(ab.cost);
    }
    Ok(best.unwrap_or(ab.cost))
}

/// The first target of the ability in frame `f`, when its cost asks about it; else 0.
pub(in crate::control::activate) fn chosen<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
) -> u32 {
    // Engine point: the total that is locked asks no target.
    if !costs::reduce::by_target(ab) || gx_state::mutant::on("activation-target-cost-not-locked") {
        return 0;
    }
    let o = super::stack_obj(cx, f);
    let r = cx.g.regions();
    let run = r.slots.get(usize::from(o.slot));
    run.and_then(|s| stack_word::run(s.targets_at))
        .and_then(|(first, _)| r.targets.get(first))
        .map_or(0, |t| t.to_u32())
}

/// The totals the payment search was asked about: bit `n` for a total with `n` generic mana.
#[derive(Default)]
struct Asked {
    known: [u128; 2],
    pays: [u128; 2],
}

/// Whether the ability of frame `f` can be paid for with candidate `v` as its target (CR 601.2c, 601.2h).
fn pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, seat, slot): (FrameRef, u8, u16),
    ab: &Ability<'_>,
    v: u32,
    asked: &mut Asked,
) -> Result<bool, StepError> {
    // Engine point: a target is offered whatever the ability then costs.
    if gx_state::mutant::on("activation-target-offered-unpayable") {
        return Ok(true);
    }
    let total = costs::reduce::locked(cx, seat, slot, ab, v)?;
    let g = total.get(GENERIC).copied().unwrap_or(0);
    let (at, bit) = (usize::from(g >> 7), 1u128 << (g & 127));
    if asked.known.get(at).is_some_and(|k| k & bit != 0) {
        return Ok(asked.pays.get(at).is_some_and(|p| p & bit != 0));
    }
    let yes = match flex::searched(cx, (f, seat), ab, (total, 0), 0) {
        Some(yes) => yes,
        // The search has no answer: the count of the mana says it, where no other part is paid.
        None if ab.costs.iter().all(|l| l.kind == leg::MANA_CHANGE) => {
            let plain = Ability {
                cost: total,
                costs: &[],
                ..ab.with_priced(0)
            };
            let mut af = afford::Afford::new();
            xcost::pays_at(cx, (seat, slot), &plain, 0, &mut af)?
        }
        None => true,
    };
    if let (Some(k), Some(p)) = (asked.known.get_mut(at), asked.pays.get_mut(at)) {
        *k |= bit;
        *p |= if yes { bit } else { 0 };
    }
    Ok(yes)
}

/// The target decision of frame `f`: the legal candidates whose total can be paid, all of them when none can.
pub(super) fn offer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (seat, src): (u8, ObjRef),
    ab: &Ability<'_>,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let who = (seat, src, super::stack_obj(cx, f).slot);
    let mut asked = Asked::default();
    let mut some = false;
    every(cx, who, ab, |cx, c| {
        let v = object_of(cx, c);
        if !pays(cx, (f, seat, src.slot), ab, v, &mut asked)? {
            return Ok(true);
        }
        some = true;
        Ok(sink.push(code(class::CHOOSE, c)))
    })?;
    if some {
        return Ok(());
    }
    every(cx, who, ab, |_, c| Ok(sink.push(code(class::CHOOSE, c))))
}

/// Whether [`offer`] offers the legal candidate `v`.
pub(super) fn takes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (seat, src): (u8, ObjRef),
    ab: &Ability<'_>,
    v: u32,
) -> Result<bool, StepError> {
    let who = (seat, src, super::stack_obj(cx, f).slot);
    let at = (f, seat, src.slot);
    let mut asked = Asked::default();
    if pays(cx, at, ab, v, &mut asked)? {
        return Ok(true);
    }
    let mut none = true;
    every(cx, who, ab, |cx, c| {
        let v = object_of(cx, c);
        none = !pays(cx, at, ab, v, &mut asked)?;
        Ok(none)
    })?;
    Ok(none)
}
