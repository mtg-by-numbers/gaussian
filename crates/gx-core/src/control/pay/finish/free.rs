//! `gx-core::control::pay::finish::free`: the answers to a payment window that need no search (CR 601.2g,
//! 118.3).
//!
//! Where the pool and the sources that are only tapped pay the total whichever of them is used first and
//! for whatever ([`plenty`]), an answer that takes nothing but its own source leaves a way to pay. That is
//! one count for the whole window, and most windows need no more. Debug builds ask the search as well.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "The way out".

use super::*;
use crate::control::activate::{Bar, Eats, one_eats};
use crate::control::pay::plenty::{Own, own, plenty};

/// What one count says of the window of a play.
pub(super) struct Free {
    /// The payment stands with any answer that takes nothing.
    stands: bool,
    own: Own,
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
            own: Own::Any,
            bar: Bar::NONE,
        };
        // A wrong engine is a wrong count or a wrong judge: its scenario needs those.
        #[cfg(debug_assertions)]
        if gx_state::mutant::any() {
            return Ok(to);
        }
        // Life that the cost still takes is no matter of mana: an answer can lose some (CR 119.4).
        let mana = !inside(cx, f) && super::super::auto::owed_life(cx, f, seat) == 0;
        if mana && matches!(f.kind, FrameKind::Cast | FrameKind::Activate) {
            (to.own, to.bar) = (own(cx, f), bar(cx, f)?);
            to.stands = plenty(cx, f, seat, to.own, (&Eats::default(), &to.bar))?;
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
                    bare && (self.own == Own::Nothing || !eats.legs) && !self.bar.bars_plain(slot)
                }
                // One that helped to pay is not given up after that (CR 601.2h).
                Does::Help | Does::Delve => self.own == Own::Nothing,
                Does::Unit(..) => false,
            }
    }
}

/// Panics if the search, or where it does not know the older tests, say that the payment of frame `f` is
/// lost with `does`.
#[cfg(debug_assertions)]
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
    assert!(stands, "a payment said to stand is lost with {does:?}");
    Ok(())
}
