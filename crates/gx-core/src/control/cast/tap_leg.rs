//! `gx-core::control::cast::tap_leg`: the permanents a cast's own cost still has
//! to tap while its mana is paid (CR 601.2g, 601.2h, 118.3).
//!
//! Mana abilities come before any part of the total is paid, so the untapped
//! permanents that conspire, an alternative, a required additional or a flashback
//! cost, or a spliced card's cost take are tapped at stage `COSTS`, after `PAY`.
//! Until then the payer may tap them for mana as long as enough stay untapped:
//! [`barred`] keeps the last ones out of the window ([`TapCost`], as for an
//! activation's tap cost).
//!
//! Cost: a cast whose face has no tap leg and that has no spliced card pays one
//! walk of its casting records and one `spliced` fact read per window ([`any`]).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Payment order (601.2h)".

use gx_prog::spell::{Ability, Leg, leg};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::activate::{Bar, SLOT_WORDS, TapCost};
use super::super::resolve::splice::count;
use super::super::{Ctx, FrameKind, FrameRef, GameStore, StepError};
use super::{SEAT, costs, obj, stage};

/// Whether the cast in frame `f` can have a tap leg to pay after its mana: it is in its mana window, and its face
/// has one or a card is spliced onto it.
#[inline]
pub(in crate::control) fn any<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    if !cx.env.has_casting || f.kind != FrameKind::Cast || f.pc != stage::MANA {
        return false;
    }
    let o = obj(cx, f);
    let at = cx.g.regions().slots.get(usize::from(o.slot));
    let recs = at.map(|s| cx.env.derive.prog.casting(s.card, s.face));
    recs.is_some_and(|r| r.iter().any(|c| taps(&c.alt))) || count(cx.g, o) != 0
}

fn taps(l: &Leg) -> bool {
    l.kind == leg::TAP_UNTAPPED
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

/// `bar`, and besides it every permanent a tap leg of the cast in frame `f` can no
/// longer spare: no mana ability taps it or gives it up (CR 601.2h, 118.3).
#[cold]
#[inline(never)]
pub(in crate::control) fn barred<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    bar: Bar,
) -> Result<Bar, StepError> {
    let mut out = bar;
    costs::each_leg(cx, f, |cx, l| {
        if taps(l)
            && let Some(t) = cost_of(cx, f, *l)?
            && t.spare() == 0
        {
            let mut set = [0u32; SLOT_WORDS];
            for s in (0..32 * SLOT_WORDS as u16).filter(|&s| t.takes(s)) {
                if let Some(w) = set.get_mut(usize::from(s) / 32) {
                    *w |= 1 << (s % 32);
                }
            }
            out = out.keeping(&set);
        }
        Ok(true)
    })?;
    Ok(out)
}
