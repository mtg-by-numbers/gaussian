//! `gx-front::lower::lanes::exchange`: "exchange control of [two permanents]" (CR 701.12b) and
//! exchanges of a life total (CR 701.12c, 701.12g).
//!
//! `Keyword { action: ExchangeControl { first, second }, actor }` lowers to
//! [`Effect::ExchangeControl`] of the two objects as `filter::obj_ref` reads them: the source, or
//! a target. An object that reading refuses keeps its refusal.
//!
//! `TowardPlayer { action: ExchangeLife, actor, player }` and `Exchange` of `LifeTotals` name two
//! players; `Exchange` of `LifeWithPower` and `LifeWithToughness` a player and a creature. All are
//! [`Effect::ExchangeLife`]. Every other `Exchange` refuses as it did.
//!
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::{obj_ref, player_ref};
use crate::lower::statics::check_keys;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::effect::{Effect, LifeFor};
use gx_ir::filter::PlayerRef;

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    ..Hooks::NONE
};

/// An exchange of control or of a life total; `None` for every other operation.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    match (k, a.get("action").and_then(Value::str)) {
        ("TowardPlayer", Some("ExchangeLife")) => return Some(toward(a)),
        ("Exchange", _) => return life(a),
        _ => {}
    }
    let x = a.get("action")?.get("ExchangeControl")?;
    if k != "Keyword" {
        return None;
    }
    // The players who exchange are the two controllers, whoever is told to do it.
    let actor = a.get("actor").unwrap_or(&Value::Null);
    if kind(actor) != Some("One") || kind(args(actor)) != Some("AbilityController") {
        return Some(Err(shape("exchange of control actor")));
    }
    let object = |m: &str| obj_ref(x.get(m).unwrap_or(&Value::Null));
    Some(object("first").and_then(|f| Ok(Effect::ExchangeControl(f, object("second")?))))
}

/// The one player `v` names, alone or as a set of one.
fn player(v: &Value) -> Result<PlayerRef, Refusal> {
    match kind(v) {
        Some("One") => player_ref(args(v)),
        _ => player_ref(v),
    }
}

/// "A exchanges life totals with B" (CR 701.12c).
fn toward(a: &Value) -> Result<Effect, Refusal> {
    check_keys(a, &["action", "actor", "player"])?;
    let of = |m: &str| player(a.get(m).unwrap_or(&Value::Null));
    Ok(Effect::ExchangeLife(of("actor")?, LifeFor::Life(of("player")?)))
}

/// An `Exchange` of a life total with another, or with the size of a creature (CR 701.12c, 701.12g).
fn life(a: &Value) -> Answer<Effect> {
    let what = a.get("kind").and_then(Value::str)?;
    if !matches!(what, "LifeTotals" | "LifeWithPower" | "LifeWithToughness") {
        return None;
    }
    Some(life_with(what, a))
}

fn life_with(what: &str, a: &Value) -> Result<Effect, Refusal> {
    check_keys(a, &["first", "kind", "second"])?;
    let side = |m: &str| a.get(m).unwrap_or(&Value::Null);
    let seat = |m: &str| match kind(side(m)) {
        Some("Player" | "Players") => player(args(side(m))),
        _ => Err(shape("exchange of life player")),
    };
    let creature = || match kind(side("second")) {
        Some("Object") => obj_ref(args(side("second"))),
        _ => Err(shape("exchange of life object")),
    };
    let with = match what {
        "LifeWithPower" => LifeFor::Power(creature()?),
        "LifeWithToughness" => LifeFor::Toughness(creature()?),
        _ => LifeFor::Life(seat("second")?),
    };
    Ok(Effect::ExchangeLife(seat("first")?, with))
}
