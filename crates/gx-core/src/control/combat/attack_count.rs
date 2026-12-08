//! `gx-core::control::combat::attack_count`: per-object this-turn count of
//! declared attacks (CR 603.2, 508.1, 508.4, 514.2, 400.7).
//!
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md).
//!
//! Each declared attacker stages one `LinkSet` in the declaration batch under
//! [`crate::marks::link::ATTACKS_TURN`], incrementing its own incarnation's
//! count (saturating at `u16::MAX`). Put-attacking entries (`ENTERED`) and
//! target reselects never call this; the turn sweep frees every per-turn row
//! when the next turn begins, and a zone change starts a new incarnation at 0.

use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use crate::control::step::stage;
use crate::control::{Ctx, GameStore, StepError};
use crate::marks::{link, link_value};

/// Stages one `LinkSet` incrementing `obj`'s declared-attack count for this
/// turn at slot `k` of `env.staged`, returning the next slot index.
/// Engine point `"attack-count-not-written"` skips staging the row.
pub(super) fn stage_count<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    k: usize,
    obj: u32,
) -> Result<usize, StepError> {
    if gx_state::mutant::on("attack-count-not-written") {
        return Ok(k);
    }
    let next = link_value(cx.g, obj, link::ATTACKS_TURN).saturating_add(1);
    let ev = Event::new(K::LinkSet, 0)
        .with_a(obj)
        .with_b(u32::from(link::ATTACKS_TURN) | (u32::from(next) << 16));
    stage(cx, k, ev)?;
    Ok(k + 1)
}
