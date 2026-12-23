//! `gx-core::control::cast::tap_leg`: the permanents a cast's own cost still has
//! to tap while its mana is paid (CR 601.2g, 601.2h, 118.3).
//!
//! Mana abilities come before any part of the total is paid, so the untapped
//! permanents that conspire, an alternative, a required additional or a flashback
//! cost, or a spliced card's cost take are tapped at stage `COSTS`, after `PAY`.
//! Until then the payer may tap them for mana as long as enough stay untapped:
//! [`barred`] keeps the last ones out of the window, and [`owed`] tells automatic
//! payment which to spare ([`TapCost`], as for an activation's tap cost).
//!
//! Cost: a cast whose face has no tap leg and that has no spliced card pays one
//! walk of its casting records and one `spliced` fact read per window ([`find`]).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Payment order (601.2h)".

use gx_prog::spell::{Ability, Leg, leg};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::activate::{Bar, SLOT_WORDS, TapCost};
use super::super::resolve::splice::count;
use super::super::{Ctx, FrameKind, FrameRef, GameStore, StepError};
use super::{SEAT, costs, obj, splice_legs, stage};

/// Where a cast's tap legs can be: the spell, whether its face has one, and how many
/// cards are spliced onto it.
#[derive(Clone, Copy)]
pub(in crate::control) struct Legs {
    o: ObjRef,
    own: bool,
    spliced: usize,
}

/// Where the tap legs the cast in frame `f` pays after its mana can be; `None` when `f`
/// is no cast in its mana window, or its face has none and no card is spliced onto it.
#[inline]
pub(in crate::control) fn find<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<Legs> {
    if !cx.env.has_casting || f.kind != FrameKind::Cast || f.pc != stage::MANA {
        return None;
    }
    let o = obj(cx, f);
    let (card, face) = (cx.g.regions().slots)
        .get(usize::from(o.slot))
        .map(|s| (s.card, s.face))?;
    let own = (cx.env.derive.prog.casting(card, face).iter()).any(|c| taps(&c.alt));
    let spliced = count(cx.g, o);
    (own || spliced != 0).then_some(Legs { o, own, spliced })
}

fn taps(l: &Leg) -> bool {
    l.kind == leg::TAP_UNTAPPED
}

/// Tap leg `k` of the cast in frame `f`: its own at 0, then spliced card `k - 1`'s.
fn leg_at<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    at: Legs,
    k: usize,
) -> Option<Leg> {
    match k.checked_sub(1) {
        None if at.own => costs::cost_leg(cx, f, at.o),
        None => None,
        Some(i) => splice_legs::leg_of(cx.g, cx.env.derive.prog, at.o, i),
    }
    .filter(taps)
}

/// The candidates of tap leg `l` of the spell in frame `f`, and how many it takes.
fn cost_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    l: Leg,
) -> Result<Option<TapCost>, StepError> {
    let (seat, slot) = (cx.read(f.at as usize + SEAT, 1) as u8, obj(cx, f).slot);
    let costs = [l];
    let ab = Ability {
        costs: &costs,
        ..Ability::default()
    };
    TapCost::of(cx, (seat, slot), &ab)
}

/// The tap leg automatic payment spares permanents for (CR 601.2g, 601.2h). A
/// cast with several is asked about the first, the others through [`barred`].
#[cold]
#[inline(never)]
pub(in crate::control) fn owed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    at: Legs,
) -> Result<Option<TapCost>, StepError> {
    // Engine point (CR 601.2g, 601.2h): the payer taps what the cost needs.
    if gx_state::mutant::on("autopay-taps-what-a-spells-tap-cost-needs") {
        return Ok(None);
    }
    match (0..=at.spliced).find_map(|k| leg_at(cx, f, at, k)) {
        Some(l) => cost_of(cx, f, l),
        None => Ok(None),
    }
}

/// `bar`, and besides it every permanent a tap leg of the cast in frame `f` can no
/// longer spare: no mana ability taps it or gives it up (CR 601.2h, 118.3).
#[cold]
#[inline(never)]
pub(in crate::control) fn barred<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    at: Legs,
    mut bar: Bar,
) -> Result<Bar, StepError> {
    for k in 0..=at.spliced {
        if let Some(l) = leg_at(cx, f, at, k)
            && let Some(t) = cost_of(cx, f, l)?
            && t.spare() == 0
        {
            let mut set = [0u32; SLOT_WORDS];
            for s in (0..32 * SLOT_WORDS as u16).filter(|&s| t.takes(s)) {
                if let Some(w) = set.get_mut(usize::from(s) / 32) {
                    *w |= 1 << (s % 32);
                }
            }
            bar = bar.keeping(&set);
        }
    }
    Ok(bar)
}
