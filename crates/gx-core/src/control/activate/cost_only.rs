//! `gx-core::control::activate` the ability of a cost-only frame (CR 118.1, 608.2c).
//!
//! A stub: [`ability`] is `None`. A frame with `flag::COST_ONLY` pays a cost
//! an instruction makes and has no ability of its own; the w11-pay brief
//! fills this file with the synthetic cost ability (`Program::cost_ability`)
//! the frame's routine names. Nothing sets the flag yet.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_prog::spell::Ability;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use crate::control::{Ctx, FrameRef, GameStore};

/// The synthetic cost ability of the cost-only frame `f`: none yet.
pub(super) fn ability<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    f: FrameRef,
) -> Option<Ability<'p>> {
    let _ = (cx, f);
    None
}
