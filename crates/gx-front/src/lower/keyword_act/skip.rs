//! `gx-front::lower::keyword_act::skip`: one-shot `KeywordAction::Skip`
//! lowering (CR 500.11, 614.10): skip the next turn, untap step, draw step or
//! combat phase of one player (`KeywordAct::SkipNext`), or a step bound to this
//! turn (`KeywordAct::SkipThisTurn`).

use super::super::filter::player_set;
use super::super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::ability::{Ability, Repl};
use gx_ir::continuous::Duration;
use gx_ir::effect::{Effect, KeywordAct, SeatAbility};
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
/// A turn's combat phases (`AllCombatPhasesNextTurn`, `CombatPhaseThisTurn`) are a rule the player has for that
/// turn ([`combats`]).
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
        Some("CombatPhaseThisTurn" | "AllCombatPhasesNextTurn")
            if x.get("times").is_some_and(|t| *t != Value::Null) =>
        {
            return Err(shape("skip times"));
        }
        Some("CombatPhaseThisTurn") => return combats(actor, true),
        Some("AllCombatPhasesNextTurn") => return combats(actor, false),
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

/// The combat phases that the player skips (CR 500.11, 611.2a, 614.10): the `next` one of this turn, if there is
/// one, or each of their next turn. It is a rule the player has for that time.
fn combats(actor: &Value, next: bool) -> Result<Vec<Effect>, Refusal> {
    let PlayerSet::One(seat) = player_set(actor)? else {
        return Err(shape("skip actor"));
    };
    let until = if next {
        Duration::EndOfTurn
    } else {
        Duration::DuringNextTurnOf(seat)
    };
    Ok(vec![Effect::SeatAbility(Box::new(SeatAbility {
        seat,
        ability: Ability::Replacement(Repl::SkipCombat { next }),
        until,
        next_spell: false,
    }))])
}
