//! `gx-core::control::cast::flash`: the "as though it had flash" permission a
//! permanent can grant its controller (CR 601.3e, 702.8a).
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md)
//! (cast timing); the rule table is `gx-compile::player_rule`.

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::Program;

use super::costmods;
use crate::control::{Ctx, GameStore, StepError, player_rules};

/// The candidate of a spell not yet cast on the stack: face `face` of card
/// `card` as `caster` would cast it, with no cost modifiers, no face-down
/// profile and no commander marker (the filter reads printed characteristics
/// and changeling, CR 702.73a).
fn candidate(
    prog: &dyn Program,
    caster: u8,
    (card, face): (u16, u8),
    filter: &gx_prog::filter::Filter,
) -> gx_prog::filter::Candidate {
    costmods::filter_candidate(prog, caster, (card, face), None, filter)
}

/// Whether the spells `seat`'s permanents let it cast as though they had
/// flash cover face `face` of card `card` (CR 601.3e, 702.8a): a `FLASH_FOR`
/// player rule whose filter the printed face passes. Read only when the
/// sorcery-timing test would otherwise forbid the cast, so a main phase with
/// an empty stack never walks the battlefield.
pub(super) fn ok<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (card, face): (u16, u8),
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    if !prog.has_player_rules() || gx_state::mutant::on("as-though-flash-ignored") {
        return Ok(false);
    }
    let fx = gx_prog::filter::FilterCx {
        controller: seat,
        ..gx_prog::filter::FilterCx::default()
    };
    for r in player_rules::active(cx, seat, gx_prog::player_rule::kind::FLASH_FOR)? {
        let cand = candidate(prog, seat, (card, face), &r.filter);
        if gx_prog::filter::test(&r.filter, &cand, &fx) {
            return Ok(true);
        }
        if gx_state::mutant::on("second-as-though-flash-ignored") {
            break;
        }
    }
    Ok(false)
}
