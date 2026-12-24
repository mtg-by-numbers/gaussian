//! `gx-core::control::cast::delve::losing`: the graveyard cards delve does not offer because nothing
//! pays once they are exiled for it (CR 601.2g, 702.66a; #6939).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Who asks the judge".

use super::super::super::activate::SLOT_WORDS;
use super::super::super::question::{hand, helped::Helped, stays};
use super::*;

/// Cards asked about at most.
const EACH: usize = 32;

/// What delve does not offer.
pub(super) struct Lost {
    /// The slots of cards.
    pub cards: [u32; SLOT_WORDS],
    all: bool,
    /// The most cards it can exile.
    pub most: Option<u8>,
}

impl Lost {
    pub const NONE: Self = Self {
        cards: [0; SLOT_WORDS],
        all: false,
        most: None,
    };
}

/// Whether every card in the graveyard surely loses the payment `help` of frame `f` when delve exiles
/// it, so that the window has no use for delve.
pub(in crate::control) fn all_lose<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    help: &Helped,
) -> Result<bool, StepError> {
    // Only a cost that takes a card there too is worse off.
    if !help.wants_cards() || !any(cx, f, seat)? {
        return Ok(false);
    }
    Ok(judged(cx, f, seat, help)?.is_some_and(|l| l.all))
}

/// What the pick list of frame `f`'s delve leaves out; `None` where that is nothing, or everything:
/// the list has an answer.
#[cold]
#[inline(never)]
pub(super) fn lost<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<Option<Lost>, StepError> {
    let help = Helped::new(cx, f, &[], core::iter::empty()).filter(Helped::wants_cards);
    let Some(help) = help else {
        return Ok(None);
    };
    Ok(judged(cx, f, seat, &help)?.filter(|l| !l.all))
}

fn judged<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    h: &Helped,
) -> Result<Option<Lost>, StepError> {
    // Engine point (wrong): the player finds out after the exile. One that an effect replaces may
    // leave the card there (CR 614.6).
    if gx_state::mutant::on("delve-pick-unjudged") || stays(cx).unwrap_or(true) {
        return Ok(None);
    }
    let (mut slots, mut n) = ([0u16; EACH], 0usize);
    visit_yard(cx, seat, None, None, |_, slot| {
        let to = slots.get_mut(n);
        n += 1;
        Ok(to.map(|to| *to = slot).is_some())
    })?;
    let Some(slots) = slots.get(..n) else {
        return Ok(None);
    };
    let plan = cx.read_plan(usize::from(f.at)).saturating_pips();
    let mut rest = plan;
    rest[GENERIC] = rest[GENERIC].saturating_sub(1);
    let mut out = Lost {
        all: n != 0,
        ..Lost::NONE
    };
    for (i, &s) in slots.iter().enumerate() {
        let like = slots.iter().take(i).find(|&&t| h.equals(s, t));
        let no = match like {
            Some(&t) => hand::has(&out.cards, t),
            None => !h.spare(s) && h.loses((s, false), core::iter::once(rest), n as u32),
        };
        out.all &= no;
        if no {
            hand::mark(&mut out.cards, s);
        }
    }
    // How many of cards that are all alike, for which the first says nothing of the next.
    let alike = slots
        .iter()
        .all(|&s| slots.first().is_some_and(|&t| s == t || h.equals(s, t)));
    // Engine point (wrong): the first says it of them all.
    if alike && !out.all && !gx_state::mutant::on("delve-leaves-none") {
        out.most = Some(h.most(slots, &plan));
    }
    Ok(Some(out))
}
