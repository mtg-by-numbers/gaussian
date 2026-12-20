//! `gx-front::lower::lanes::token_blocking`: a defined token that enters the
//! battlefield blocking a target attacker (CR 509.4, 111.1).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `CreateTokens` of one `Defined` recipe, one player, `entry.states` of one `Blocking` naming a target | `Effect::CreateTokensBlocking(tokens, target)` | 509.4 |
//!
//! Refused as before (`engine:token entry`): a second state, counters, a
//! tapped token, a blocked creature that is not a target. Every other
//! `CreateTokens` answers `None`.
//!
//! Design: [10 combat](../../../../../docs/hld/10-combat.md).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::{number, obj_ref, player_set};
use crate::lower::{empty, kind, null, predefined};
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjRef, PlayerSet};
use gx_ir::tokens::CreateTokens;

/// The parser kinds this lane lowers: none of its own.
pub const KINDS: &[&str] = &[];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// Whether `BattlefieldState::Blocking` sits only in the `entry` of created tokens.
fn exempt(a: &Value, k: &str) -> bool {
    k == "BattlefieldState::Blocking" && only_in_token_entry(a)
}

fn only_in_token_entry(v: &Value) -> bool {
    if let Some(xs) = v.arr() {
        return xs.iter().all(only_in_token_entry);
    }
    let token_op = kind(v) == Some("CreateTokens");
    v.obj().is_none_or(|kv| {
        kv.iter().all(|(k, x)| match k.as_str() {
            "Blocking" => false,
            "args" if token_op => x
                .obj()
                .is_none_or(|a| a.iter().all(|(k, x)| k == "entry" || only_in_token_entry(x))),
            _ => only_in_token_entry(x),
        })
    })
}

/// `CreateTokens` whose one entry state is `Blocking`; `None` otherwise.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k != "CreateTokens" {
        return None;
    }
    let e = a.get("entry")?;
    let [state] = e.get("states")?.arr()? else {
        return None;
    };
    let blocked = state.get("Blocking")?;
    Some((|| {
        let entry = || "engine:token entry".to_owned();
        let tapped = matches!(e.get("tapped"), Some(Value::Bool(true)));
        if !(null(e.get("controller")) && empty(e.get("counters"))) || tapped {
            return Err(entry());
        }
        let ObjRef::Target(i) = obj_ref(blocked)? else {
            return Err(entry());
        };
        let PlayerSet::One(who) = player_set(a.get("players").unwrap_or(&Value::Null))? else {
            return Err("engine:token controller".into());
        };
        let [t] = a.get("tokens").and_then(Value::arr).unwrap_or(&[]) else {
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
        Ok(Effect::CreateTokensBlocking(made, ObjRef::Target(i)))
    })())
}
