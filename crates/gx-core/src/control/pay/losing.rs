//! `gx-core::control::pay::losing`: a payment window without the answers after which nothing pays
//! (CR 601.2g, 601.2h, 602.2b, 118.3; #6939, #6907, #6705).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Who asks the judge".
//!
//! The list is made as ever. Only where an answer on it could use up what the rest needs is the
//! payment judge asked ([`After`]), and only where it surely refuses one is the list made again
//! without it. What the window lists and what it accepts come from the same two questions.

#[cfg(debug_assertions)]
pub(in crate::control) mod twin;

use super::plenty::{Own, own, plenty};
use super::*;
use crate::control::activate::{Bar, Eats, Listed};
use crate::control::cast;
use crate::control::question::after::{Of, after};

/// The window's sources ([`super::sources`]) less those that surely lose the payment: the payer and
/// how many mana abilities it listed. All of them where nothing else is left to answer with.
pub(super) fn sources<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> Result<(u8, u32), StepError> {
    let start = sink.mark();
    let mut listed = Listed::default();
    let (seat, n, eats) = super::sources(cx, f, None, Some(&mut listed), sink)?;
    // A list that stopped early has not read them all. It stands if nothing on it loses.
    if sink.stopped() && first_stand(cx, f, seat, (&eats, &listed))? {
        return Ok((seat, n));
    }
    let whole = (!sink.stopped()).then_some(&listed);
    let Some(lost) = lost(cx, f, seat, (&eats, whole))? else {
        return Ok((seat, n));
    };
    sink.back(start);
    let n = again(cx, f, seat, (whole, Some(&lost)), sink)?;
    if sink.count() == start.0 && !pool_pays(cx, f, seat)? {
        return Ok((seat, again(cx, f, seat, (whole, None), sink)?));
    }
    Ok((seat, n))
}

/// The same list once more less what `lost` says loses: from what was noted of the first one
/// (`listed`), or where that is not all of it by asking again what each permanent could be used for.
fn again<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    (listed, lost): (Option<&Listed>, Option<&After>),
    sink: &mut Sink,
) -> Result<u32, StepError> {
    let Some(n) = listed.and_then(|l| l.again(lost, sink)) else {
        return Ok(super::sources(cx, f, lost, None, sink)?.1);
    };
    if !sink.stopped() {
        helps(cx, f, seat, lost, sink)?;
    }
    Ok(n)
}

/// Whether the window of frame `f` leaves out the answer that `loses` tells of, which its other tests
/// list, because the payment is surely lost with it.
pub(super) fn refused<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    of: Option<(u16, u8, bool, &Bar)>,
    loses: impl Fn(&After) -> bool,
) -> Result<bool, StepError> {
    let one = of.map_or(Of::Help, |(slot, i, ..)| Of::One(slot, i));
    // Most payments stand with any answer.
    let mine = of.map(|(slot, i, ..)| activate::one_eats(cx, (slot, i)));
    let (loose, bar) = match of {
        Some((.., loose, bar)) => (loose, *bar),
        None => (true, bar(cx, f)?),
    };
    let own = own(cx, f);
    if plenty(cx, f, seat, own, (&mine.unwrap_or_default(), &bar))? {
        #[cfg(debug_assertions)]
        twin::holds(cx, f, seat, one, &loses)?;
        return Ok(false);
    }
    let eats = activate::all_eats(cx, seat, (&bar, loose))?;
    if judged(cx, f, seat, own, (&eats, one), &loses)?
        .filter(&loses)
        .is_none()
    {
        return Ok(false);
    }
    // Rare: no list has it, unless there is nothing else.
    let Some(lost) = judged(cx, f, seat, own, (&eats, Of::All), &|_| false)? else {
        return Ok(false);
    };
    if pool_pays(cx, f, seat)? {
        return Ok(true);
    }
    let mut one = [0u32; 1];
    let mut sink = Sink::head(&mut one);
    super::sources(cx, f, Some(&lost), None, &mut sink)?;
    Ok(sink.count() != 0)
}

/// Whether nothing loses of a list that stopped early, `eats` being what was read of it.
#[inline]
fn first_stand<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    (eats, listed): (&Eats, &Listed),
) -> Result<bool, StepError> {
    let (bar, own) = (bar(cx, f)?, own(cx, f));
    let loses = |l: &After| listed.any(l);
    if plenty(cx, f, seat, own, (eats, &bar))? {
        #[cfg(debug_assertions)]
        twin::holds(cx, f, seat, Of::List(listed), &loses)?;
        return Ok(true);
    }
    let all = activate::all_eats(cx, seat, (&bar, eats.loose))?;
    Ok(judged(cx, f, seat, own, (&all, Of::List(listed)), &loses)?.is_none())
}

/// What surely loses the payment of frame `f` (`eats`: what the list takes, `whole`: what it has, if
/// it was read to its end).
#[inline]
fn lost<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    (eats, whole): (&Eats, Option<&Listed>),
) -> Result<Option<After>, StepError> {
    if let Some(listed) = whole {
        return asked(cx, f, seat, (eats, Of::List(listed)));
    }
    let bar = bar(cx, f)?;
    let eats = activate::all_eats(cx, seat, (&bar, eats.loose))?;
    asked(cx, f, seat, (&eats, Of::All))
}

/// The same of the answers `of`, if one can lose it at all ([`plenty`]).
#[inline]
fn asked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    (eats, of): (&Eats, Of<'_>),
) -> Result<Option<After>, StepError> {
    let own = own(cx, f);
    let loses =
        |l: &After| l.convoke() || l.delve() || matches!(of, Of::List(listed) if listed.any(l));
    if uses(cx, f, own, eats)? {
        let bar = bar(cx, f)?;
        if !plenty(cx, f, seat, own, (eats, &bar))? {
            return judged(cx, f, seat, own, (eats, of), &loses);
        }
    }
    #[cfg(debug_assertions)]
    twin::holds(cx, f, seat, of, &loses)?;
    #[cfg(not(debug_assertions))]
    let _ = loses;
    Ok(None)
}

/// Whether an answer could use up what the rest needs (`eats`), of its own source too, or the play's own cost takes an
/// object, or a creature a mana ability taps could help to pay instead (CR 702.51a).
#[inline]
fn uses<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    own: Own,
    eats: &Eats,
) -> Result<bool, StepError> {
    // Engine point (wrong): what no test could decide loses nothing.
    let loose = eats.loose && !gx_state::mutant::on("pay-window-undecided-use-is-harmless");
    let own = eats.more || eats.mana || loose || own != Own::Nothing;
    Ok(own || cast::convoke::tap_pay_face(cx, f)?.is_some())
}

/// The same as the payment judge says it. A pool that pays the total can be lost still, for a mana
/// ability's own cost, or where the play takes more than the total. `loses` is for the check of debug
/// builds: which of what the judge says is about an answer that is listed.
#[cold]
#[inline(never)]
fn judged<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    own: Own,
    (eats, of): (&Eats, Of<'_>),
    loses: &dyn Fn(&After) -> bool,
) -> Result<Option<After>, StepError> {
    let more = own != Own::Nothing || eats.mana || bar(cx, f)?.owes();
    // Engine point (wrong): a pool that pays is all there is to pay.
    let more = more && !gx_state::mutant::on("pay-window-pool-is-the-whole-cost");
    if !uses(cx, f, own, eats)? || !more && pool_pays(cx, f, seat)? {
        #[cfg(debug_assertions)]
        twin::holds(cx, f, seat, of, loses)?;
        #[cfg(not(debug_assertions))]
        let _ = loses;
        return Ok(None);
    }
    after(cx, f, seat, of)
}
