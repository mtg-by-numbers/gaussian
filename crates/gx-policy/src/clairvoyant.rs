//! The clairvoyant policy: a bot that reads every hidden zone.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`).
//!
//! A cheating bot is a separate trait over a separate view type, so the
//! cheat shows in a signature and no masked policy can be handed it. A
//! driver runs one when told `--view=clairvoyant` ([`crate::ViewMode`]);
//! `gx-server` refuses one at a live table, and parity runs stay masked.

use gx_core::control::Decision;
use gx_encode::{Board, FullView, Pending};
use gx_state::event::EmitStore;
use gx_view::derive::View;

use crate::{Ctx, Info, clamp};

/// A bot that sees the whole position: the seat's [`FullView`] with every
/// hand and library filled in. Same contract as [`crate::Policy`] (no
/// allocation, no clock, no panic, an index below `p.codes.len()`, 0 when
/// in doubt, fixed-size memory cleared by `reset`, [`crate::draw`] as the
/// only randomness).
pub trait ClairvoyantPolicy {
    /// What this policy is.
    fn info(&self) -> &'static Info;
    /// Starts a game: clears all memory.
    fn reset(&mut self, seed: u64, seat: u8);
    /// The index in `p.codes` of the action to take.
    fn choose(&mut self, v: &FullView<'_>, p: &Pending<'_>, cx: &Ctx) -> u16;
}

/// [`crate::answer`] for a clairvoyant policy: the driver's one call when
/// the mode is clairvoyant.
pub fn answer_clairvoyant<P: ClairvoyantPolicy, G: EmitStore + ?Sized>(
    p: &mut P,
    g: &mut G,
    chars: Option<View<'_>>,
    d: &Decision,
    codes: &[u32],
    cx: &Ctx,
) -> u16 {
    let v = FullView::new(Board::new(g, chars), d.answerer);
    let pending = Pending::of(d, codes);
    clamp(p.choose(&v, &pending, cx), d, codes)
}
