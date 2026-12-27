//! `gx-front::lower::lanes::token_attacking`: defined tokens that enter the
//! battlefield attacking (CR 508.4, 506.3, 111.1).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `CreateTokens` of one `Defined` recipe, one player, `entry.states` of one `Attacking` naming no player | `Effect::CreateTokensAttacking(tokens, tapped, None)`: each token's controller chooses the player or planeswalker it attacks | 508.4 |
//! | the same, `Attacking` naming the loop's `Bound` player (inside "for each opponent") | `Effect::CreateTokensAttacking(tokens, tapped, Some(Bound(n)))` | 508.4, 608.2c |
//!
//! | the same, `Attacking` naming a player the event names or the source's defending player | `Effect::CreateTokensAttacking(tokens, tapped, Some(p))` | 508.4, 603.2 |
//! | `Attacking` naming a player and "or a planeswalker they control" | `Effect::CreateTokensAttackingOrWalker(tokens, tapped, p)`: the named player is attacked, then the controller may choose that player or one of their planeswalkers | 508.4, 508.7 |
//!
//! `tapped` is the entry's flag (CR 508.4). Refused as before (`engine:token
//! entry`): "or a planeswalker" with no player, a second state, counters. Every other `CreateTokens` answers `None`.
//!
//! Design: [10 combat](../../../../../docs/hld/10-combat.md).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::{number, player_ref, player_set};
use crate::lower::{empty, null, predefined, Refusal};
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjRef, PlayerRef, PlayerSet};
use gx_ir::tokens::CreateTokens;

/// The parser kinds this lane lowers: none of its own (`Operation::CreateTokens`
/// is the token family's).
pub const KINDS: &[&str] = &[];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    ..Hooks::NONE
};

fn entry() -> Refusal {
    "engine:token entry".to_owned()
}

/// The player an `Attacking` state names, and whether "or a planeswalker they
/// control" follows: none, the loop's bound player, the player the event
/// names, or the source's defending player (CR 508.4).
pub(in crate::lower) fn defender_or_walker(
    s: &Value,
) -> Result<(Option<PlayerRef>, bool), Refusal> {
    let who = s.get("player").unwrap_or(&Value::Null);
    let walker = matches!(s.get("or_planeswalker"), Some(Value::Bool(true)));
    if null(Some(who)) {
        return if walker { Err(entry()) } else { Ok((None, false)) };
    }
    let who = match crate::lower::players::player(who) {
        Some(p) => p?,
        None => player_ref(who)?,
    };
    match who {
        p @ (PlayerRef::Bound(_)
        | PlayerRef::EventSubject
        | PlayerRef::DefendingPlayerOf(ObjRef::Source)) => Ok((Some(p), walker)),
        _ => Err(entry()),
    }
}

/// [`defender_or_walker`] for a lowering that has no "or a planeswalker" form.
pub(in crate::lower) fn defender(s: &Value) -> Result<Option<PlayerRef>, Refusal> {
    match defender_or_walker(s)? {
        (at, false) => Ok(at),
        _ => Err(entry()),
    }
}

/// `CreateTokens` whose one entry state is `Attacking`; `None` for every other
/// operation and entry.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k != "CreateTokens" {
        return None;
    }
    let e = a.get("entry")?;
    let [state] = e.get("states")?.arr()? else {
        return None;
    };
    let attacking = state.get("Attacking")?;
    Some((|| {
        if !(null(e.get("controller")) && empty(e.get("counters"))) || attacking.obj().is_none() {
            return Err(entry());
        }
        let (at, walker) = defender_or_walker(attacking)?;
        let PlayerSet::One(who) = player_set(a.get("players").unwrap_or(&Value::Null))? else {
            return Err("engine:token controller".into());
        };
        let list = a.get("tokens").and_then(Value::arr).unwrap_or(&[]);
        let [t] = list else {
            return Err("engine:token several".into());
        };
        let Some(d) = t.get("recipe").and_then(|r| r.get("Defined")) else {
            return Err("TokenRecipe::?".into());
        };
        let made = Box::new(CreateTokens {
            count: number(t.get("amount").unwrap_or(&Value::Null))?,
            who,
            face: predefined::face(t, d)?,
        });
        let tapped = matches!(e.get("tapped"), Some(Value::Bool(true)));
        Ok(match (walker, at) {
            (true, Some(p)) => Effect::CreateTokensAttackingOrWalker(made, tapped, p),
            _ => Effect::CreateTokensAttacking(made, tapped, at),
        })
    })())
}
