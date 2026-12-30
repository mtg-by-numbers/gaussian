//! `gx-front::lower::lanes::m1p_fight`: the M1P-12b lane's lowering.
//!
//! `Keyword { action: Fight { first, second }, actor: One(AbilityController) }`
//! (this creature fights a target creature, or a target creature of yours
//! fights one you don't control) lowers to [`Effect::Fight`]
//! with both objects lowered as object references (CR 701.14a). Any other
//! actor refuses `shape:fight actor`; an object reference the shared
//! lowering refuses keeps its refusal.
//!
//! `Keyword { action: LoseGame, actor: One(AbilityController) }` ("you lose
//! the game") lowers to [`Effect::LoseGame`] of the controller (CR 104.3e);
//! the event's player ("that player", CR 603.2), a target player and the enchanted player (CR 303.4) lower
//! the same way, and any
//! other actor refuses `shape:lose game actor`. "You win the game" by the
//! controller lowers to [`Effect::WinGame`] (CR 104.2b); any other actor
//! refuses `shape:win game actor`.

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::{obj_ref, player_ref};
use crate::lower::{args, kind, shape};
use gx_ir::effect::Effect;
use gx_ir::filter::{PlayerRef, PlayerSet};

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    ..Hooks::NONE
};

/// Whether `actor` is the ability's controller.
fn by_controller(a: &Value) -> bool {
    let actor = a.get("actor").unwrap_or(&Value::Null);
    kind(actor) == Some("One") && kind(args(actor)) == Some("AbilityController")
}

/// "A fights B" (CR 701.14a) and "you lose the game" (CR 104.3e); `None`
/// for every other operation.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k != "Keyword" {
        return None;
    }
    let action = a.get("action")?;
    if action.str() == Some("LoseGame") {
        let one = a.get("actor").filter(|v| kind(v) == Some("One")).map(args);
        // CR 603.2: "that player", the one the triggering event names; CR 115.1:
        // "target player"; CR 303.4: "enchanted player".
        if matches!(one.and_then(kind), Some("EventSubject" | "Target" | "EnchantedBy")) {
            return Some(player_ref(one?).map(|p| Effect::LoseGame(PlayerSet::One(p))));
        }
        if !by_controller(a) {
            return Some(Err(shape("lose game actor")));
        }
        return Some(Ok(Effect::LoseGame(PlayerSet::One(PlayerRef::You))));
    }
    if action.str() == Some("WinGame") {
        if !by_controller(a) {
            return Some(Err(shape("win game actor")));
        }
        return Some(Ok(Effect::WinGame(PlayerSet::One(PlayerRef::You))));
    }
    let fight = action.get("Fight")?;
    if !by_controller(a) {
        return Some(Err(shape("fight actor")));
    }
    let side = |s: &str| obj_ref(fight.get(s).unwrap_or(&Value::Null));
    Some((|| {
        Ok(Effect::Fight {
            a: side("first")?,
            b: side("second")?,
        })
    })())
}
