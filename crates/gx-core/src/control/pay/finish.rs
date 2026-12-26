//! `gx-core::control::pay::finish`: a payment window lists the answers after which the payment can still be
//! finished (CR 601.2g, 602.2b, 605.3a).
//!
//! The join of the window and the packed search ([`Window`]): [`each`] goes through what the payer can
//! do and says of each whether it leaves a way to pay for everything under way. What may be done at all is
//! the rules' question (`activate::try_ready`); an ability with a mana cost may be announced before its
//! mana is there (CR 602.2b). Where the search does not know, the older tests decide ([`super::before`]).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "The way out".

use super::*;
use crate::control::question::packed::window::{Does, Window};

/// What a window's list came to.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Told {
    /// Some answer surely leads to a finished payment.
    pub pays: bool,
    /// Of some answer the search does not know, and the older tests list it.
    pub maybe: bool,
    /// Some mana ability costs mana.
    pub fees: bool,
}

impl Told {
    /// Notes an answer that is listed, `known` what the search says of it.
    fn note(&mut self, known: Option<bool>) {
        self.pays |= known.is_some();
        self.maybe |= known.is_none();
    }
}

/// Gives `on` every answer to the window of frame `f` that leaves a way to pay, in the order of the list,
/// until it says stop, and whether it surely does; `None` where the search can't be asked about the payment.
/// The last ones, the permanents that help and the cards that pay, are one answer each.
pub(super) fn each<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    on: &mut dyn FnMut(u32, bool) -> bool,
) -> Result<Option<Told>, StepError> {
    cx.pull(ViewId::SbaCand)?;
    let Ok(mut w) = Window::read(cx, f) else {
        return Ok(None);
    };
    let (mut told, mut go_on) = (Told::default(), true);
    told.fees = w.fees();
    activate::each_mana(cx, seat, |cx, (slot, i)| {
        let known = w.after(cx, Does::Mana(slot, i));
        let listed = match known {
            Some(yes) => yes,
            None => super::before::lists(cx, f, seat, (slot, i))?,
        };
        if listed {
            told.note(known);
            go_on = on(mana_code(slot, i), known.is_some());
        }
        Ok(go_on)
    })?;
    if go_on {
        help(cx, f, seat, (&mut w, &mut told), on)?;
    }
    Ok(Some(told))
}

/// [`each`] of the permanents that help to pay and the cards that do, each an answer of its own.
fn help<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    (w, told): (&mut Window, &mut Told),
    on: &mut dyn FnMut(u32, bool) -> bool,
) -> Result<(), StepError> {
    let mut help = [0u32; 2];
    let mut sink = Sink::head(&mut help);
    helps(cx, f, seat, None, &mut sink)?;
    let n = (sink.count() as usize).min(help.len());
    for &c in help.get(..n).unwrap_or(&[]) {
        let delve = super::super::cast::delve::is_code(c);
        let does = if delve { Does::Delve } else { Does::Help };
        let known = w.after(cx, does);
        let listed = match known {
            Some(yes) => yes,
            None => super::before::helps(cx, f, seat, delve)?,
        };
        if listed {
            told.note(known);
            if !on(c, known.is_some()) {
                break;
            }
        }
    }
    Ok(())
}

/// The answer that activates ability `i` of the permanent in `slot`.
fn mana_code(slot: u16, i: u8) -> u32 {
    code(class::MANA, activate::operand(slot, i))
}

/// Whether some answer to the window of frame `f` surely leaves a way to pay; `None` where the search does
/// not know of one, and not that there is none.
pub(super) fn pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<Option<bool>, StepError> {
    let told = each(cx, f, seat, &mut |_, sure| !sure)?;
    Ok(match told {
        Some(Told { pays: true, .. }) => Some(true),
        Some(Told { maybe: false, .. }) => Some(false),
        _ => None,
    })
}

/// Whether mana ability `f`, which the pool pays for, still gets a window for its mana cost, inside the
/// payment it is activated for: paid for at once it loses that payment, and an answer to its own window that
/// comes first saves it, as other mana pays for it or its source is given up (CR 113.7a, 601.2g, 605.3a).
/// `f` then stands there.
#[cold]
#[inline(never)]
pub(in crate::control) fn waits<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<bool, StepError> {
    if !inside(cx, f) || Window::at_once(cx, f) != Some(false) {
        return Ok(false);
    }
    cx.set_pc(f.at, activate::stage::MANA)?;
    let own = cx.frame(f.at).unwrap_or(f);
    Ok(pays(cx, own, seat)? == Some(true))
}

/// Whether frame `f` pays for a mana ability inside another payment. What its pool pays for now may still
/// need more mana before that.
pub(in crate::control) fn inside<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    let below = cx.frame(f.below).map(|p| p.kind);
    f.kind == FrameKind::Activate && matches!(below, Some(FrameKind::Cast | FrameKind::Activate))
}

/// Whether the payment of frame `f` offers the way out; `None` where the older tests say it. They do too where
/// a mana ability costs mana: while every way to finish spends mana on one, the way out stays listed.
pub(super) fn stuck<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<Option<bool>, StepError> {
    let told = each(cx, f, seat, &mut |_, sure| !sure)?;
    Ok(told.and_then(|t| match (t.pays, t.maybe) {
        (true, _) => (!t.fees).then_some(false),
        (false, true) => None,
        (false, false) => Some(true),
    }))
}

/// Whether the window of frame `f` lists `action`; `None` where the older tests say it, for there the
/// search does not know, or nothing leaves a way to pay.
pub(super) fn lists<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    action: u32,
) -> Result<Option<bool>, StepError> {
    let (mut mine, mut any) = (false, false);
    let told = each(cx, f, seat, &mut |c, _| {
        (mine, any) = (mine || c == action, true);
        !mine
    })?;
    Ok(told.filter(|_| any).map(|_| mine))
}
