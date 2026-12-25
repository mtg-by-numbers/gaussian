//! `gx-front::lower::keyword_act::skip`: one-shot `KeywordAction::Skip`
//! lowering (CR 500.11, 614.10): skip the next turn, untap step, draw step or
//! combat phase of one player (`KeywordAct::SkipNext`), or a step bound to this
//! turn (`KeywordAct::SkipThisTurn`).

use super::super::filter::player_set;
use super::super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::effect::{Effect, KeywordAct};
use gx_ir::filter::PlayerSet;

/// The most occurrences one skip instruction unrolls (CR 614.10b).
const MAX_SKIPS: i64 = 4;

/// `gx-core::control::turn::skip` bit codes (CR 500.11).
const UNTAP: u8 = 0;
const UPKEEP: u8 = 1;
const DRAW: u8 = 2;
const COMBAT: u8 = 3;
const TURN: u8 = 4;

/// Lowers `KeywordAction::Skip { part, times }` (CR 500.11, 614.10a, 614.10b).
/// Turn-bounded combat forms (`AllCombatPhasesNextTurn`, `CombatPhaseThisTurn`)
/// refuse by their `SkippedPart::` kind.
pub(super) fn lower(actor: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    super::super::statics::check_keys(x, &["part", "times"]).map_err(|_| shape("skip"))?;
    let (part, this_turn) = match x.get("part").and_then(Value::str) {
        Some("UntapStep") => (UNTAP, false),
        Some("DrawStep") => (DRAW, false),
        Some("CombatPhase") => (COMBAT, false),
        Some("Turn") => (TURN, false),
        Some("UntapStepThisTurn") => (UNTAP, true),
        Some("UpkeepStepThisTurn") => (UPKEEP, true),
        Some("DrawStepThisTurn") => (DRAW, true),
        other => return Err(format!("SkippedPart::{}", other.unwrap_or("?"))),
    };
    let n = match x.get("times") {
        None | Some(Value::Null) => 1,
        Some(t) if kind(t) == Some("Constant") => match args(t).int() {
            Some(n) if (1..=MAX_SKIPS).contains(&n) => n as usize,
            _ => return Err(shape("skip times")),
        },
        Some(_) => return Err(shape("skip times")),
    };
    let PlayerSet::One(player) = player_set(actor)? else {
        return Err(shape("skip actor"));
    };
    let act = if this_turn {
        KeywordAct::SkipThisTurn { player, part }
    } else {
        KeywordAct::SkipNext { player, part }
    };
    Ok(vec![Effect::KeywordAct(Box::new(act)); n])
}
