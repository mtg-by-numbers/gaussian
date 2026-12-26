//! `gx-core::control::combat::checks::effect_reqs`: the block requirements an
//! effect sets on an attacker (CR 509.1c, 611.2c), read from its rule bits
//! (`gx_view::chars::block_reqs`). A printed requirement is a check row of
//! [`Active`]; the solver adds the two.
//!
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md) ("Checks").

use gx_state::event::emit::combat_role;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::chars;
use gx_view::derive::Buffer;

use super::Active;
use crate::control::combat::{Unit, is, n_rows, row};
use crate::control::{Ctx, GameStore};

impl Active {
    /// [`Self::collect`] for the blocks: a live attacker that an effect makes
    /// blocked (CR 509.1c, 611.2c) is a block requirement too.
    pub(in crate::control::combat) fn collect_blocks<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
    ) -> Self {
        let mut out = Self::collect(cx);
        if cx.env.derive.prog.has_rules() && !out.block_reqs {
            out.block_reqs = effect_reqs(cx);
        }
        out
    }
}

/// Whether the `effect-block-req-ignored` wrong-engine switch is active.
pub(super) fn req_ignored() -> bool {
    gx_state::mutant::on("effect-block-req-ignored")
}

/// 1 when an effect set the block requirement `bit` on attacker `a`, else 0
/// (CR 509.1c). Two effects that say the same count once: the bit holds no
/// number.
pub(super) fn effect_req(a: &Unit, bit: u8) -> u16 {
    u16::from(a.block_reqs & bit != 0 && !req_ignored())
}

/// Whether some attacker has a block requirement an effect set (CR 509.1c).
fn effect_reqs<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    (0..n_rows(cx.g)).any(|i| {
        let Some(c) = row(cx.g, i) else {
            return false;
        };
        is(cx.g, &c, combat_role::ATTACKER)
            && chars::get(&cx.d.view(), usize::from(ObjRef::from_u32(c.obj).slot))
                .is_some_and(|e| chars::block_reqs(&e) != 0)
    })
}
