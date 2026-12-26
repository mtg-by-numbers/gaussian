//! `gx-core::control::pay::rest`: automatic payment where the payment search does not hold the whole cost
//! (CR 601.2g, 601.2h, 602.2b, 118.3, 118.12).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Automatic payment".
//!
//! The mana of a cost comes before its other parts, and the player picks for those later. So what is made
//! for the mana has to leave them payable, and nothing else. Where the search reads every part, its plan
//! does. Where it does not, it is asked about the parts that it reads ([`Of::Rest`]), the mana is made, and
//! the rules code says of the game that stands there whether each other part can be paid ([`stands`]).
//! Where one can't be, or that is not known, all of it is taken back.

use gx_prog::op::spec::facet;
use gx_prog::part::{Does, from};
use gx_prog::spell::Leg;

use super::auto::{all_or_nothing, carry, pays, plan};
use super::*;
use crate::control::cast::autopay::plain;
use crate::control::cast::costs;
use crate::control::question::Without;
use crate::control::question::packed::window::Window;
use crate::control::question::packed::{Of, steps};
use crate::control::real::Went;
use crate::cost::WidePips;
use auto::Step;

/// The most sources of plain mana that are tapped for one cost.
const TAPS: usize = 256;

/// Whether the part `l` of a cost can need what is untapped now: it taps something but its source, or
/// takes only what is untapped. A tap for mana does nothing to any other part.
fn minds_taps(l: &Leg) -> bool {
    let p = l.part();
    let reads = p.draws(from::FIELD) && !p.unpaid() && l.filter.self_reads & facet::TAPPED != 0;
    matches!(p.does, Does::Tap | Does::Unknown) || reads
}

/// Whether some part of the cost of frame `f` can need what is untapped now ([`minds_taps`]).
pub(super) fn needs_untapped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    match f.kind {
        FrameKind::Activate => {
            activate::frame_ability(cx, f).is_some_and(|ab| ab.costs.iter().any(minds_taps))
        }
        FrameKind::Cast if cx.env.has_casting => {
            tap_leg::find(cx, f).is_some()
                || !costs::each_leg(cx, f, |_, l| Ok(!minds_taps(l))).unwrap_or(false)
        }
        _ => false,
    }
}

/// Whether each part of the cost of frame `f` but its mana can be paid as the game stands (CR 118.3).
pub(super) fn payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<bool, StepError> {
    match f.kind {
        FrameKind::Activate => Ok(activate::costs::rest_payable(cx, f, seat)),
        FrameKind::Cast if cx.env.has_casting => {
            costs::each_leg(cx, f, |cx, l| costs::payable(cx, f, seat, l))
        }
        _ => Ok(true),
    }
}

/// Whether frame `f`, whose mana is made, can still be paid for: what is left of its cost, and, if it is a
/// mana ability inside another payment, that one (CR 601.2g, 605.3a). Where the search sees no way, the rules
/// code makes the rest of the ability, and takes it back. Not known is no.
pub(super) fn stands<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<bool, StepError> {
    let own = payable(cx, f, seat)?;
    if !own || !finish::inside(cx, f) {
        return Ok(own);
    }
    if Window::at_once(cx, f) == Some(true) {
        return Ok(true);
    }
    steps::finishes(cx, f, seat)
}

/// Pays the mana of frame `f`, whose cost the search does not hold: all of it, or nothing is done.
#[cold]
#[inline(never)]
pub(super) fn paid<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    of: (&WidePips, u128),
) -> Result<Step, StepError> {
    if !matches!(f.kind, FrameKind::Cast | FrameKind::Activate) {
        return Ok(Step::Ask);
    }
    // The documented rule first, which taps no creature that a crew needs without need.
    if needs_untapped(cx, f) && tapped(cx, f, seat, of)? {
        return Ok(Step::Pay);
    }
    for without in [Without::Unknown, Without::Others] {
        if let Ok(way) = plan(cx, Of::Rest(f, without), seat) {
            let Some(way) = way else {
                return Ok(Step::Ask);
            };
            return carry(cx, (f, seat), of, &way, true);
        }
    }
    Ok(Step::Ask)
}

/// Makes the mana by the documented rule for sources that only tap ([`plain`]); false, and nothing is done,
/// where they do not pay or the rest of the cost can't be paid after it.
fn tapped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    of: (&WidePips, u128),
) -> Result<bool, StepError> {
    let reserved = bar(cx, f)?.reserved();
    all_or_nothing(cx, |cx| {
        for _ in 0..TAPS {
            if pays(cx, seat, of) {
                return stands(cx, f, seat);
            }
            let Some(at) = plain(cx, seat, of.0, reserved, of.1)? else {
                return Ok(false);
            };
            if steps::tap(cx, seat, at)? != Went::Done {
                return Ok(false);
            }
        }
        Ok(false)
    })
}
