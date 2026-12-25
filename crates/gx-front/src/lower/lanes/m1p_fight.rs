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
//! the event's player ("that player", CR 603.2) and a target player lower
//! the same way, and any
//! other actor refuses `shape:lose game actor`. "You win the game" by the
//! controller lowers to [`Effect::WinGame`] (CR 104.2b); any other actor
//! refuses `shape:win game actor`.
//!
//! A "choose one" triggered ability whose modes' availability is
//! `Unchosen(ThisTurn | ThisGame)` (a mode not yet chosen this turn or
//! game, CR 700.2b, 603.3c) is lowered as the same ability with any
//! mode available, its body then led by [`Effect::ModesUnchosen`]: the body
//! is `[ModesUnchosen, Modal]`. Beside an intervening "if" it refuses
//! `shape:unchosen modes body`; any other history keeps its kind refusal.

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::triggered as shared_triggered;
use crate::lower::filter::{obj_ref, player_ref};
use crate::lower::{args, kind, shape};
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::{PlayerRef, PlayerSet};

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[
    "KeywordAction::Fight",
    "KeywordAction::LoseGame",
    "KeywordAction::WinGame",
    "ModeAvailability::Unchosen",
    "ModeHistory::ThisTurn",
    "ModeHistory::ThisGame",
];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    triggered: Some(triggered),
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
        // "target player".
        if matches!(one.and_then(kind), Some("EventSubject" | "Target")) {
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

/// The path to a triggered ability's modes' availability.
const AVAILABILITY: [&str; 4] = ["announcement", "modes", "rules", "availability"];

/// `v` with the member at `path` replaced by `new`.
fn with_at(v: &Value, path: &[&str], new: &Value) -> Value {
    let Some((first, rest)) = path.split_first() else {
        return new.clone();
    };
    match v {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| {
                    let x = if k == first {
                        with_at(x, rest, new)
                    } else {
                        x.clone()
                    };
                    (k.clone(), x)
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

/// A modal trigger whose modes are offered only while unchosen (CR 700.2b):
/// the shared lowering of the ability with every mode available, its body
/// led by [`Effect::ModesUnchosen`]. `None` for every other ability.
fn triggered(x: &Value, ev: &Value) -> Answer<Ability> {
    let at = AVAILABILITY
        .iter()
        .try_fold(x, |v, k| v.get(k))?
        .get("Unchosen")?;
    let this_turn = match at.str() {
        Some("ThisTurn") => true,
        Some("ThisGame") => false,
        _ => return None,
    };
    let any = with_at(x, &AVAILABILITY, &Value::Str("Any".into()));
    Some(shared_triggered(&any, ev).and_then(|a| match a {
        Ability::Triggered { event, mut body }
            if matches!(body.effects[..], [Effect::Modal(_)]) =>
        {
            body.effects.insert(0, Effect::ModesUnchosen { this_turn });
            Ok(Ability::Triggered { event, body })
        }
        _ => Err(shape("unchosen modes body")),
    }))
}
