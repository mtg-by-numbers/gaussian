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
use crate::lower::{empty, kind, null, predefined, Refusal};
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjRef, PlayerRef, PlayerSet};
use gx_ir::tokens::CreateTokens;

/// The parser kinds this lane lowers: none of its own (`Operation::CreateTokens`
/// is the token family's).
pub const KINDS: &[&str] = &[];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// Whether kind `k` is lowered here inside ability `a`: the state
/// `BattlefieldState::Attacking` when every one sits in the `entry` of created
/// tokens (a put from hand is the combat lane's, `m1_t15`) or a `Move` arrival.
fn exempt(a: &Value, k: &str) -> bool {
    k == "BattlefieldState::Attacking" && only_in_token_entry(a)
}

fn move_attacking_dest(b: &Value) -> bool {
    let Some(arr) = b.get("arrival") else {
        return false;
    };
    let one = matches!(
        arr.get("states").and_then(Value::arr),
        Some([s]) if s.get("Attacking").and_then(Value::obj).is_some()
            && named_ok(s.get("Attacking").unwrap())
    );
    let ctrs = arr.get("counters").and_then(Value::arr).map_or(0, <[_]>::len);
    null(arr.get("controller")) && ctrs <= 1 && one
}

/// Whether no `Attacking` state in `v` is outside the `entry` of a
/// `CreateTokens` operation or a handled `Move` battlefield arrival.
fn only_in_token_entry(v: &Value) -> bool {
    if let Some(xs) = v.arr() {
        return xs.iter().all(only_in_token_entry);
    }
    let token_op = kind(v) == Some("CreateTokens");
    let move_op = kind(v) == Some("Move");
    v.obj().is_none_or(|kv| {
        kv.iter().all(|(k, x)| match k.as_str() {
            "Attacking" => false,
            "args" if token_op => x
                .obj()
                .is_none_or(|a| a.iter().all(|(k, x)| k == "entry" || only_in_token_entry(x))),
            "args" if move_op => x.obj().is_none_or(|a| {
                a.iter().all(|(k, x)| {
                    (k == "destination" && x.get("Battlefield").is_some_and(move_attacking_dest))
                        || only_in_token_entry(x)
                })
            }),
            _ => only_in_token_entry(x),
        })
    })
}

/// Whether an `Attacking` state names no player and no planeswalker option, or a
/// player of a kind [`defender`] takes (read before the body's context is set).
fn named_ok(s: &Value) -> bool {
    let who = s.get("player");
    let walker = matches!(s.get("or_planeswalker"), Some(Value::Bool(true)));
    !walker
        && (null(who)
            || matches!(
                who.and_then(kind),
                Some("Bound" | "EventSubject" | "DefendingPlayerOf")
            ))
}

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
