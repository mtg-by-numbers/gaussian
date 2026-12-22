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
//! walk of its casting records and one `spliced` fact read per window.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Payment order (601.2h)".

use gx_prog::spell::{Ability, Leg, leg};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::activate::{Bar, SLOT_WORDS, TapCost};
use super::super::{Ctx, FrameKind, FrameRef, GameStore, StepError};
use super::{SEAT, costs, obj, splice_legs, stage};

/// Tap legs one cast is asked about: its own and three spliced cards'.
const MAX: usize = 4;

/// The tap legs the cast in frame `f` pays after its mana, `None` when `f` is no
/// cast in its mana window or has none.
fn legs<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<[Option<Leg>; MAX]> {
    if !cx.env.has_casting || f.kind != FrameKind::Cast || f.pc != stage::MANA {
        return None;
    }
    let (o, prog) = (obj(cx, f), cx.env.derive.prog);
    let (card, face) = (cx.g.regions().slots)
        .get(usize::from(o.slot))
        .map(|s| (s.card, s.face))?;
    let taps = |l: &Leg| l.kind == leg::TAP_UNTAPPED;
    let own = if prog.casting(card, face).iter().any(|c| taps(&c.alt)) {
        costs::cost_leg(cx, f, o).filter(taps)
    } else {
        None
    };
    let mut out = [own, None, None, None];
    for (i, x) in out.iter_mut().skip(1).enumerate() {
        *x = splice_legs::leg_of(cx.g, prog, o, i).filter(taps);
    }
    out.iter().any(Option::is_some).then_some(out)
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
pub(in crate::control) fn owed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Option<TapCost>, StepError> {
    // Engine point (CR 601.2g, 601.2h): the payer taps what the cost needs.
    if gx_state::mutant::on("autopay-taps-what-a-spells-tap-cost-needs") {
        return Ok(None);
    }
    match legs(cx, f).and_then(|a| a.into_iter().flatten().next()) {
        Some(l) => cost_of(cx, f, l),
        None => Ok(None),
    }
}

/// `bar`, and besides it every permanent a tap leg of the cast in frame `f` can no
/// longer spare: no mana ability taps it or gives it up (CR 601.2h, 118.3).
pub(in crate::control) fn barred<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    mut bar: Bar,
) -> Result<Bar, StepError> {
    for l in legs(cx, f).into_iter().flatten().flatten() {
        if let Some(t) = cost_of(cx, f, l)?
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
