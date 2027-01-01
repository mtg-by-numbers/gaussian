//! `gx-compile::routine::pick_together`: one player picks cards of their
//! graveyard one after the other, then all of them move at once (CR 608.2c,
//! 608.2d, 603.2c).
//!
//! | IR | Ops |
//! |---|---|
//! | `ChooseCardsTogether([pick, ..])` | `SET_OP sA, sA, #0`; for each pick the player's graveyard cards that pass its filter into `sP`, `SET_OP sP, sA, #3` (without the cards already picked), `CHOOSE_HAND rP, #f, rK` in set mode, `SET_OP sA, sP, #2`; then one move of `sA` (`MOVE_SET`, or the put batch for the battlefield) |
//!
//! Refusals: `engine:cards picked together` for picks that differ in chooser,
//! destination or tapped, or are not of the chooser's own graveyard;
//! `engine:cards picked together in library order` for a library (the owner
//! orders them, CR 401.4); and those of one pick (`put_from_hand`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Text, put_from_hand, sacrifice};
use crate::filter::Refusal;
use gx_ir::effect::{ChooseCards, Destination};
use gx_ir::filter::{ObjSet, PlayerSet, Zone};

/// Compiles the picks of `Effect::ChooseCardsTogether` and their one move.
pub(super) fn line(
    picks: &[ChooseCards],
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let own = |p: &ChooseCards| {
        matches!(
            &p.set,
            ObjSet::Zone { zone: Zone::Graveyard, players: Some(PlayerSet::One(q)), .. } if *q == p.player
        )
    };
    let Some(first) = picks.first() else {
        return Err("engine:cards picked together".into());
    };
    let same =
        |p: &ChooseCards| (p.player, p.to, p.tapped) == (first.player, first.to, first.tapped);
    if !picks.iter().all(|p| own(p) && same(p)) {
        return Err("engine:cards picked together".into());
    }
    if matches!(
        first.to,
        Some(Destination::LibraryTop | Destination::LibraryBottom)
    ) {
        return Err("engine:cards picked together in library order".into());
    }
    if c.in_mana_ability() || t.batched {
        return Err("engine:choose cards in a batch".into());
    }
    // Scoped wrong compile (CR 608.2c, 603.2c): each pick moves by itself.
    if crate::toggle::on("cards-picked-together-move-apart") {
        return picks.iter().try_for_each(|p| put_from_hand::cards(p, c, t));
    }
    let all = sacrifice::free_set(t, "choose cards")?;
    t.lines.push(format!("SET_OP s{all}, s{all}, #0"));
    for p in picks {
        let mark = t.next;
        put_from_hand::pick_into(p, all, c, t)?;
        t.release(mark, c);
    }
    put_from_hand::move_picked(all, first, c, t)
}
