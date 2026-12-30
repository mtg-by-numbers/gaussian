//! `gx-core::control::leave::lent`: a permanent chosen to be sacrificed or tapped as an offer that a departure
//! gives to another player.
//!
//! The players choose in turn order and what they chose is acted on at once after the last (CR 101.4), so a player may
//! leave in between. When an effect that gave one player another's permanent ends with it (CR 800.4a), the player who
//! chose that permanent controls it no more and can't sacrifice it (CR 701.21a) or tap it to pay a cost of tapping a
//! creature they control (CR 118.3, 118.12, 701.26a), and the one who has it now didn't choose it. [`before`] notes who
//! controls the permanents before the departure; [`Lent::after`] takes those that changed hands out of the set registers
//! whose members are sacrificed or tapped-by-controller later in the resolution, and out of the open picks for one. A
//! set that is moved or destroyed another way keeps them: "destroy the chosen creatures", returning them to hand, or
//! exiling them does it whoever has them.
//!
//! Design: [13-multiplayer.md](../../../../../docs/hld/13-multiplayer.md) "Leave".

use gx_state::event::emit::set_tail;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::n8::S;
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

use super::super::choose::{Picks, leavers_pick_stays, picks_of};
use super::super::{Ctx, FrameKind, GameStore, StepError};
use crate::exec::choice::own_pick_later;

/// No permanent that anyone controls.
const NOBODY: u8 = u8::MAX;

/// Who controlled each permanent before a departure, and where the ones that still need their chooser's control are kept.
pub(super) struct Lent {
    who: [u8; S],
    /// The frame offset of set register 0, and the registers whose members need their chooser's control later.
    sets: (usize, u8),
    picks: Option<Picks>,
}

/// What [`Lent::after`] needs of the game before a departure; `None` when nothing chosen waits to be sacrificed or
/// tapped by its controller.
#[cold]
pub(super) fn before<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<Option<Lent>, StepError> {
    // Engine point (CR 701.21a, 118.3, 118.12): wrong, what goes back to its owner is still sacrificed or tapped for
    // the player who chose it.
    if gx_state::mutant::on("returned-pick-still-sacrificed") || leavers_pick_stays() {
        return Ok(None);
    }
    let mut f = cx.top();
    while let Some(q) = f.filter(|q| q.kind != FrameKind::Resolve) {
        f = cx.frame(q.below);
    }
    let Some(f) = f else { return Ok(None) };
    let picks = picks_of(cx, f).filter(|p| own_pick_later(cx, f, p.reg));
    let tail = usize::from(f.at) + FrameResolve::SIZE;
    let k = if usize::from(f.size) > FrameResolve::SIZE {
        cx.read(tail + set_tail::K, 1) as u8
    } else {
        0
    };
    let mut regs = 0;
    for i in 0..k.min(u8::BITS as u8) {
        if picks.as_ref().is_some_and(|p| p.reg == i) {
            continue;
        }
        if own_pick_later(cx, f, i) {
            regs |= 1 << i;
        }
    }
    if regs == 0 && picks.is_none() {
        return Ok(None);
    }
    let mut who = [NOBODY; S];
    cx.pull(ViewId::Chars)?;
    let v = cx.d.view();
    for (i, w) in who.iter_mut().enumerate() {
        *w = chars::controller_at(&v, i).unwrap_or(NOBODY);
    }
    let sets = (tail + set_tail::SETS, regs);
    Ok(Some(Lent { who, sets, picks }))
}

impl Lent {
    /// After the departure: what another player controls now was not chosen by them.
    #[cold]
    pub(super) fn after<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
    ) -> Result<(), StepError> {
        cx.pull(ViewId::Chars)?;
        let n = cx.g.regions().slots.len();
        for (i, &was) in self.who.iter().enumerate().take(n) {
            let now = chars::controller_at(&cx.d.view(), i);
            if was == NOBODY || now.is_none_or(|s| s == was) {
                continue;
            }
            let (at, regs) = self.sets;
            for r in (0..u8::BITS as usize).filter(|r| regs & (1 << r) != 0) {
                let byte = at + r * (n / 8) + i / 8;
                let old = cx.read(byte, 1);
                let new = old & !(1 << (i % 8));
                if new != old {
                    cx.set(byte, 1, new)?;
                }
            }
            if let Some(p) = &self.picks {
                p.take_back(cx, i, was)?;
            }
        }
        Ok(())
    }
}
