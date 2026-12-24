//! `gx-core::control::activate::sacrifice::judged`: the mana ability the payment judge would
//! activate next, listed where the window's own tests hide it (CR 601.2g, 605.3a, 118.3; #6704).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana window".
//!
//! The tests count what is left once a source is given up with one walk, which gives each object
//! to one cost in one order. That walk can say no to a source every way to pay needs. Where a
//! test hides an ability, the judge ([`crate::judge`]) is asked once for the whole payment: on a
//! yes the first ability of its plan is listed, with every other type its source can add that
//! pays ([`rows`]). A no, or no answer, lists nothing.
//!
//! One yes is not always enough to finish: where the plan pays the mana cost of a mana ability, the
//! judge takes the best unit for it, and the engine asks for its own unit only up to a bound
//! (`filter::judged`, #7122). Such a payment can still be given up ([`pays`]).
//!
//! A mana ability whose cost takes an object the player picks asks once more: the pick is listed
//! unless the payment is surely lost with it ([`dead`]).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use gx_prog::spell::{Ability, Leg, leg};

use super::super::{SLOT_WORDS, costs, filter, stage};
use crate::control::question::{self, Asked, Change};
use crate::control::{Ctx, FrameKind, FrameRef, GameStore, StepError, activate, cast};
use crate::cost::WidePips;
use crate::judge::{Step, Yield};
use crate::mana;

/// Whether the judge says that the payment of frame `f` can still be made, by a plan the listed
/// answers can carry out: its window then does not offer to give it up (CR 601.2h, 734.1; #6734).
#[cold]
#[inline(never)]
pub(crate) fn pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    who: (u8, &WidePips, u128),
) -> bool {
    // Engine point (wrong): what one walk does not count cannot be paid, so it is given up.
    if gx_state::mutant::on("pay-window-gives-up-unasked") {
        return false;
    }
    // Engine point (wrong): a plan with a unit the engine may pick otherwise counts as sure.
    let any = gx_state::mutant::on("pay-window-trusts-a-costed-plan");
    let Some(a) = asked(cx, f, who, Yield::default()) else {
        return false;
    };
    let uses = a.facts().uses;
    let costed = |s: &Step| uses.get(usize::from(s.by)).is_some_and(|u| u.fee != 0);
    a.way(&Change::default())
        .is_ok_and(|w| any || !w.plan().steps().iter().any(costed))
}

/// The mana ability a plan of the judge activates first.
#[derive(Clone, Copy)]
pub(crate) struct Next {
    /// The source.
    pub slot: u16,
    /// The ability: the one row, where a choice of types is a row for each (CR 106.1b).
    pub ability: u8,
}

/// The ability the judge's plan for the payment of frame `f` activates first; `None` when it
/// activates none, or the judge does not say yes.
#[cold]
#[inline(never)]
pub(crate) fn next<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    who: (u8, &WidePips, u128),
) -> Option<Next> {
    // Engine point (wrong): what one walk does not count cannot be paid.
    if gx_state::mutant::on("pay-window-judge-unasked") {
        return None;
    }
    let a = asked(cx, f, who, Yield::default())?;
    let way = a.way(&Change::default());
    let act = way.ok()?.act(0)?;
    Some(Next {
        slot: act.slot,
        ability: act.ability,
    })
}

/// Of the abilities `hid` of the source of `n`, `n` itself and each other after which the judge
/// surely finds a way to pay: a source that adds one of several types is an ability for each, and
/// every type that pays is listed (CR 601.2g, 106.1b).
#[cold]
#[inline(never)]
pub(super) fn rows<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, n): (FrameRef, Next),
    who: (u8, &WidePips, u128),
    hid: u64,
) -> Result<u64, StepError> {
    // Engine points (wrong): a yes for one type is one for every type; the plan's type alone is
    // listed.
    if gx_state::mutant::on("pay-window-any-type-will-do") {
        return Ok(hid);
    }
    let one = gx_state::mutant::on("pay-window-lists-the-plans-type-alone");
    let slot = n.slot;
    let mut out = hid & 1u64 << n.ability;
    let mut left = if one { 0 } else { hid & !out };
    // They share what one question may cost, half of it: the window has asked one already.
    let n = 2 * left.count_ones();
    while left != 0 {
        let i = left.trailing_zeros() as u8;
        left &= left - 1;
        if after(cx, f, who, (slot, i), n)? {
            out |= 1u64 << i;
        }
    }
    Ok(out)
}

/// Whether the payment of frame `f` can surely be finished once mana ability `i` of the permanent
/// in `slot` is activated and its own cost is paid from the pool; one of `n` such questions
/// ([`Asked::share`]).
fn after<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    who: (u8, &WidePips, u128),
    (slot, i): (u16, u8),
    n: u32,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let Some(mut ab) = activate::ability_of(cx.g, &*cx.d, prog, slot, i) else {
        return Ok(false);
    };
    ab.cost = costs::reduce::reduced_total(cx, who.0, slot, &ab)?;
    let Some((add, _)) = activate::question::amount(cx, slot, &ab)? else {
        return Ok(false);
    };
    let Some(used) = asked(cx, f, who, add).and_then(|a| a.share(n).used(slot, i)) else {
        // Where a cost can still take the card the source becomes in the graveyard, a plan that
        // begins with this ability, of all the source has, says the same.
        let way = asked(cx, f, who, Yield::default()).map(|a| a.share(n).only(slot, i));
        let act = way.and_then(|a| {
            let way = a.way(&Change::default());
            way.ok()?.act(0)
        });
        return Ok(act.is_some_and(|a| (a.slot, a.ability) == (slot, i)));
    };
    let state = (
        &mana::pool(cx.g, who.0),
        activate::potential::coupled::own_cost_admit(cx, slot)?,
    );
    Ok(filter::ways(&ab, state, &|take| used.steps(take).is_ok()).is_some())
}

/// The question for the payment of frame `f`, with `to_come` besides; `None` where it is not
/// asked, as for the cost of a mana ability itself ([`question::Skip::Frame`]).
fn asked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (seat, total, admit): (u8, &WidePips, u128),
    to_come: Yield,
) -> Option<Asked> {
    if question::ask::stands_down() {
        return None;
    }
    let a = match f.kind {
        FrameKind::Cast | FrameKind::Activate => question::window(cx, f, to_come),
        // An attack or block cost: what is tapped for it is tapped already (CR 508.1f).
        _ => question::mana_alone(cx, seat, (total.saturating_pips(), admit), to_come),
    };
    a.ok().map(Asked::as_asked)
}

/// `dead`, the candidates the question of frame `f` must not list, and those the judge refuses:
/// which object to give up or to tap for leg `l` of the cost of the mana ability `ab`, while
/// another cost is being paid (CR 601.2g, 602.2b, 118.3; #6734). One is left out only where the
/// judge surely says that nothing pays without it. `dead` alone when that is said of every one: the
/// question has an answer.
#[cold]
#[inline(never)]
pub(in super::super) fn dead<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (ab, l): (&Ability<'_>, &Leg),
    dead: Option<[u32; SLOT_WORDS]>,
) -> Result<Option<[u32; SLOT_WORDS]>, StepError> {
    // Engine point (wrong): the player finds out after the object is gone.
    if !ab.mana || question::ask::stands_down() || gx_state::mutant::on("give-up-pick-unjudged") {
        return Ok(dead);
    }
    let paid = cx.frame(f.below).filter(|p| match p.kind {
        FrameKind::Cast => p.pc == cast::stage::MANA,
        FrameKind::Activate => p.pc == stage::MANA,
        _ => false,
    });
    // A card returned to its owner's hand could be discarded for mana, which no question holds.
    let how = question::how(l.kind).filter(|_| l.kind != leg::MOVE);
    let Some((parent, how)) = paid.zip(how) else {
        return Ok(dead);
    };
    let who = costs::who(cx, f, ab);
    let (mut out, mut open) = (dead.unwrap_or([0; SLOT_WORDS]), [0; SLOT_WORDS]);
    costs::pick::each_unordered(cx, l, who, |si| {
        if !question::hand::has(&out, si) {
            question::hand::mark(&mut open, si);
        }
        true
    });
    // The question has an answer, so the last object left is listed whatever the judge says.
    if open.iter().map(|w| w.count_ones()).sum::<u32>() < 2 {
        return Ok(dead);
    }
    let source = costs::payer(cx, f).1;
    let Some((to_come, _)) = activate::question::amount(cx, source, ab)? else {
        return Ok(dead);
    };
    let hand = activate::question::in_hand(cx, who, ab, Some(l));
    let lost = question::ask::lost_with(cx, parent, to_come, (&hand, how), &open);
    let Some(lost) = lost.filter(|lost| *lost != open) else {
        return Ok(dead);
    };
    out.iter_mut().zip(lost).for_each(|(o, l)| *o |= l);
    Ok(Some(out).filter(|d| *d != [0; SLOT_WORDS]))
}
