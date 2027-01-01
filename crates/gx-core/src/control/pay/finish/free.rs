//! `gx-core::control::pay::finish::free`: the answers to a payment window that need no search (CR 601.2g,
//! 118.3).
//!
//! Where the pool and the sources that are only tapped pay the total whichever of them is used first and
//! for whatever ([`plenty`]), an answer that takes nothing but its own source leaves a way to pay. That is
//! one count for the whole window, and most windows need no more. The payment check asks the search as well
//! on its fixed boards (`mutant::compares`).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "The way out".

use super::*;
use crate::control::activate::{Bar, Eats, one_eats};
use crate::control::pay::plenty::{Own, own, plenty};

/// What one count says of the window of a play.
pub(super) struct Free {
    /// The payment stands with any answer that takes nothing.
    stands: bool,
    bar: Bar,
}

impl Free {
    /// Of the window of frame `f`. A mana ability that is paid for inside another payment is not counted:
    /// what is left has to pay for both.
    pub(super) fn read<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        f: FrameRef,
        seat: u8,
    ) -> Result<Self, StepError> {
        let mut to = Self {
            stands: false,
            bar: Bar::NONE,
        };
        // A wrong engine is a wrong count or a wrong judge: its scenario needs those.
        #[cfg(debug_assertions)]
        if gx_state::mutant::any() {
            return Ok(to);
        }
        // Life that the cost still takes is no matter of mana: an answer can lose some (CR 119.4).
        let mana = !inside(cx, f) && super::super::auto::owed_life(cx, f, seat) == 0;
        let mana = mana && matches!(f.kind, FrameKind::Cast | FrameKind::Activate);
        // Nor is an object that the play itself takes: what is left may not have it any more (CR 118.3).
        if mana && own(cx, f) == Own::Nothing {
            to.bar = bar(cx, f)?;
            to.stands = plenty(cx, f, seat, Own::Nothing, (&Eats::default(), &to.bar))?;
        }
        Ok(to)
    }

    /// Whether the pool and the sources that are only tapped surely pay.
    pub(super) fn stands(&self) -> bool {
        self.stands
    }

    /// Whether the payment surely stands with the answer `does`; a no says nothing.
    pub(super) fn takes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        does: Does,
    ) -> bool {
        self.stands
            && match does {
                Does::Mana(slot, i) => {
                    let eats = one_eats(cx, (slot, i));
                    let bare = eats.fee == 0 && eats.objs == 0 && !eats.mana;
                    bare && !self.bars(cx, slot, i, &eats)
                }
                Does::Help | Does::Delve => true,
                Does::Unit(..) => false,
            }
    }

    /// Whether ability `i` of the permanent in `slot`, which takes `eats`, would tap or give up what the
    /// play needs: one that helped to pay is not given up after that (CR 601.2g, 601.2h, 702.51a).
    fn bars<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        slot: u16,
        i: u8,
        eats: &Eats,
    ) -> bool {
        if !eats.legs {
            return self.bar.bars_plain(slot);
        }
        let ab = activate::ability_of(cx.g, &*cx.d, cx.env.derive.prog, slot, i);
        ab.is_none_or(|ab| self.bar.bars(cx, slot, &ab))
    }
}

/// Panics if the search, or where it does not know the older tests, say that the payment of frame `f` is
/// lost with `does`.
#[cold]
#[inline(never)]
pub(super) fn holds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    does: Does,
) -> Result<(), StepError> {
    let known = Window::read(cx, f).ok().and_then(|mut w| w.after(cx, does));
    let stands = match (known, does) {
        (Some(yes), _) => yes,
        (None, Does::Mana(slot, i)) => super::super::before::lists(cx, f, seat, (slot, i))?,
        (None, _) => super::super::before::helps(cx, f, seat, matches!(does, Does::Delve))?,
    };
    let who = if known.is_some() {
        "the search"
    } else {
        "the older tests"
    };
    assert!(
        stands,
        "a payment said to stand is lost with {does:?}, say {who}"
    );
    Ok(())
}
