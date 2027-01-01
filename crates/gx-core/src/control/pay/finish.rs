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

mod free;
use free::Free;

/// What a window's list came to.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Told {
    /// Some answer surely leads to a finished payment.
    pub pays: bool,
    /// Of some answer the search does not know, and the older tests list it.
    pub maybe: bool,
    /// Some mana ability costs mana and does not take its `{T}`.
    pub fees: bool,
}

impl Told {
    /// Notes an answer that is listed, `known` what the search says of it.
    fn note(&mut self, known: Option<bool>) {
        self.pays |= known.is_some();
        self.maybe |= known.is_none();
    }
}

/// The search can't be asked about the payment.
struct Unread;

/// Who says whether an answer leaves a way to pay: one count for the window ([`Free`]), and the search only
/// for what that does not know. The board is read when the search is first asked.
struct Asking {
    f: FrameRef,
    seat: u8,
    free: Free,
    w: Option<Window>,
}

impl Asking {
    fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        f: FrameRef,
        seat: u8,
    ) -> Result<Self, StepError> {
        cx.pull(ViewId::SbaCand)?;
        let free = Free::read(cx, f, seat)?;
        Ok(Self {
            f,
            seat,
            free,
            w: None,
        })
    }

    /// Whether `does` leaves a way to pay; `None` where the older tests say it.
    fn after<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        does: Does,
    ) -> Result<Option<bool>, Unread> {
        if self.free.takes(cx, does) {
            if gx_state::mutant::compares() {
                free::holds(cx, self.f, self.seat, does).map_err(|_| Unread)?;
            }
            return Ok(Some(true));
        }
        if self.w.is_none() {
            self.w = Window::read(cx, self.f).ok();
        }
        Ok(self.w.as_mut().ok_or(Unread)?.after(cx, does))
    }

    /// Whether the window lists `does`, and whether that surely leaves a way to pay.
    fn lists<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        does: Does,
    ) -> Result<Result<(bool, Option<bool>), Unread>, StepError> {
        let Ok(known) = self.after(cx, does) else {
            return Ok(Err(Unread));
        };
        let (f, seat) = (self.f, self.seat);
        let listed = match (known, does) {
            (Some(yes), _) => yes,
            (None, Does::Mana(slot, i)) => super::before::lists(cx, f, seat, (slot, i))?,
            (None, _) => super::before::helps(cx, f, seat, matches!(does, Does::Delve))?,
        };
        Ok(Ok((listed, known)))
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
    let mut asking = Asking::of(cx, f, seat)?;
    all(cx, &mut asking, on)
}

/// [`each`] of the window that `asking` is about.
fn all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    asking: &mut Asking,
    on: &mut dyn FnMut(u32, bool) -> bool,
) -> Result<Option<Told>, StepError> {
    let (mut told, mut read, mut go_on) = (Told::default(), true, true);
    let mut other = None;
    activate::each_mana(cx, asking.seat, |cx, (slot, i), room| {
        if !room {
            if cfg!(debug_assertions) {
                left_out(cx, (asking.f, asking.seat), &mut other, (slot, i))?;
            }
            return Ok(true);
        }
        let Ok((listed, known)) = asking.lists(cx, Does::Mana(slot, i))? else {
            read = false;
            return Ok(false);
        };
        if listed {
            told.note(known);
            go_on = on(mana_code(slot, i), known.is_some());
        }
        Ok(go_on)
    })?;
    if read && go_on {
        read = help(cx, asking, &mut told, on)?;
    }
    told.fees = asking.w.as_ref().is_some_and(Window::fees);
    Ok(read.then_some(told))
}

/// Counts mana ability `i` of the permanent in `slot`, for which there is no undo mark, if the window of
/// frame `f` would list it (`mutant::limit`). It is asked beside the list, which must not change by it.
#[cold]
#[inline(never)]
fn left_out<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, seat): (FrameRef, u8),
    asking: &mut Option<Asking>,
    (slot, i): (u16, u8),
) -> Result<(), StepError> {
    if asking.is_none() {
        *asking = Some(Asking::of(cx, f, seat)?);
    }
    if let Some(a) = asking
        && let Ok((true, _)) = a.lists(cx, Does::Mana(slot, i))?
    {
        activate::left_out();
    }
    Ok(())
}

/// [`each`] of the permanents that help to pay and the cards that do, each an answer of its own; `false`
/// where the search can't be asked about the payment.
fn help<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    asking: &mut Asking,
    told: &mut Told,
    on: &mut dyn FnMut(u32, bool) -> bool,
) -> Result<bool, StepError> {
    let mut help = [0u32; 2];
    let mut sink = Sink::head(&mut help);
    helps(cx, asking.f, asking.seat, None, &mut sink)?;
    let n = (sink.count() as usize).min(help.len());
    for &c in help.get(..n).unwrap_or(&[]) {
        let delve = super::super::cast::delve::is_code(c);
        let does = if delve { Does::Delve } else { Does::Help };
        let Ok((listed, known)) = asking.lists(cx, does)? else {
            return Ok(false);
        };
        if listed {
            told.note(known);
            if !on(c, known.is_some()) {
                break;
            }
        }
    }
    Ok(true)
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
/// a mana ability costs mana and no `{T}`: while every way to finish spends mana on one, the way out stays listed.
pub(super) fn stuck<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<Option<bool>, StepError> {
    let mut asking = Asking::of(cx, f, seat)?;
    if asking.free.stands() {
        // What pays then costs no mana itself.
        if gx_state::mutant::compares() {
            let told = all(cx, &mut asking, &mut |_, sure| !sure)?;
            assert!(
                told.is_none_or(|t| t.pays || t.maybe),
                "a payment said to stand has no answer"
            );
        }
        return Ok(Some(false));
    }
    let told = all(cx, &mut asking, &mut |_, sure| !sure)?;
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
    let mut asking = Asking::of(cx, f, seat)?;
    if class_of(action) == class::MANA {
        // As a rule it is one of the list, and nothing else has to be asked about.
        let (slot, i) = activate::split(arg_of(action));
        let ready = activate::pays_by(cx, seat, (slot, i))?;
        if gx_state::mutant::compares() {
            let mut there = false;
            activate::each_mana(cx, seat, |_, at, room| {
                there |= room && at == (slot, i);
                Ok(!there)
            })?;
            assert_eq!(ready, there, "one ability of the list, asked for alone");
        }
        if ready {
            match asking.lists(cx, Does::Mana(slot, i))? {
                Ok((true, _)) => return Ok(Some(true)),
                Ok((false, _)) => {}
                Err(Unread) => return Ok(None),
            }
        }
    }
    let (mut mine, mut any) = (false, false);
    let told = all(cx, &mut asking, &mut |c, _| {
        (mine, any) = (mine || c == action, true);
        !mine
    })?;
    Ok(told.filter(|_| any).map(|_| mine))
}
