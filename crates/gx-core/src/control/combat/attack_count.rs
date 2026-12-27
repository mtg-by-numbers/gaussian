//! `gx-core::control::combat::attack_count`: per-object this-turn count of
//! declared attacks (CR 603.2, 508.1, 508.4, 514.2, 400.7).
//!
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md).
//!
//! Each declared attacker stages one `LinkSet` in the declaration batch under
//! [`crate::marks::link::ATTACKS_TURN`], incrementing its own incarnation's
//! count (stopping at 15) and noting the watches that count it now, so that none counts it again as
//! it attacks once more in the turn (CR 508.1a). Put-attacking entries (`ENTERED`) and
//! target reselects never call this; the turn sweep frees every per-turn row
//! when the next turn begins, and a zone change starts a new incarnation at 0.

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use crate::control::step::stage;
use crate::control::{Ctx, GameStore, StepError};
use crate::marks::attacks;

/// Stages one `LinkSet` incrementing `obj`'s declared-attack count for this
/// turn at slot `k` of `env.staged`, returning the next slot index.
/// `changing` is whether the program has a watch an attacker may pass at one attack and not at
/// another ([`gx_prog::spell::tally::changing_attack`]); only then is the creature tested, as it
/// is as it is declared (CR 508.1). `chars` is fresh.
/// Engine point `"attack-count-not-written"` skips staging the row.
pub(super) fn stage_count<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    k: usize,
    obj: u32,
    changing: bool,
) -> Result<usize, StepError> {
    if gx_state::mutant::on("attack-count-not-written") {
        return Ok(k);
    }
    let passed = if changing {
        crate::act::attack_flags(cx.g, cx.d, cx.env.derive.prog, obj)
    } else {
        0
    };
    let now = attacks::of(cx.g, obj).again(passed);
    stage(cx, k, now.event(obj))?;
    Ok(k + 1)
}
