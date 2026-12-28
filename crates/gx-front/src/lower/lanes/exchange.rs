//! `gx-front::lower::lanes::exchange`: "exchange control of [two permanents]" (CR 701.12b) and
//! exchanges of a life total (CR 701.12c, 701.12g) and of two zones (CR 701.12d).
//!
//! `Keyword { action: ExchangeControl { first, second }, actor }` lowers to
//! [`Effect::ExchangeControl`] of the two objects as `filter::obj_ref` reads them: the source, or
//! a target. An object that reading refuses keeps its refusal.
//!
//! `TowardPlayer { action: ExchangeLife, actor, player }` and `Exchange` of `LifeTotals` name two
//! players; `Exchange` of `LifeWithPower` and `LifeWithToughness` a player and a creature. All are
//! [`Effect::ExchangeLife`]. `Exchange` of two `Zones` of one player is the two moves in one batch
//! (CR 701.12d, 701.12f). Every other `Exchange` refuses as it did.
//!
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::unions;
use crate::lower::filter::{obj_ref, player_ref};
use crate::lower::statics::check_keys;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::effect::{Destination, Effect, LifeFor};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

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
        ("Exchange", _) => return zones(a).or_else(|| life(a)),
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

/// "Exchange your hand and graveyard": every card of each goes to the other at one time, also where
/// one of them is empty (CR 701.12d, 701.12f).
fn zones(a: &Value) -> Answer<Effect> {
    let pair = a.get("kind")?.get("Zones")?.arr()?;
    Some(zones_of(pair, a))
}

fn zones_of(pair: &[Value], a: &Value) -> Result<Effect, Refusal> {
    check_keys(a, &["first", "kind", "second"])?;
    let whose = |m: &str| match a.get(m) {
        Some(v) if kind(v) == Some("Players") => player(args(v)),
        _ => Err(shape("exchange of zones player")),
    };
    let p = whose("first")?;
    // The cards of the two zones have one owner (CR 701.12d).
    if whose("second")? != p {
        return Err(shape("exchange of zones of two players"));
    }
    let zone = |v: &Value| match v.str() {
        Some("Hand") => Ok((Zone::Hand, Destination::Hand)),
        Some("Graveyard") => Ok((Zone::Graveyard, Destination::Graveyard)),
        Some("Library") => Ok((Zone::Library, Destination::LibraryTop)),
        _ => Err(shape("exchange of zones")),
    };
    let [x, y] = pair else {
        return Err(shape("exchange of zones"));
    };
    let ((from_x, to_x), (from_y, to_y)) = (zone(x)?, zone(y)?);
    let all = |zone| ObjSet::Zone {
        zone,
        players: Some(PlayerSet::One(p)),
        filter: Filter::Any,
    };
    let moves = vec![
        Effect::Move(all(from_x), to_y),
        Effect::Move(all(from_y), to_x),
    ];
    // Scoped wrong compile (CR 701.12d): the second zone is moved with what the first brought into it.
    if crate::toggle::on("exchange-zones-in-turn") {
        return Ok(Effect::If {
            cond: Cond::All(Vec::new()),
            then: moves,
            otherwise: Vec::new(),
        });
    }
    // Scoped wrong compile (CR 701.12f): nothing is exchanged where one of the zones is empty.
    if crate::toggle::on("exchange-zones-not-with-an-empty-one") {
        let some = |z| {
            Cond::Compare(
                Num::Count(Box::new(all(z))),
                Cmp::Ge,
                Num::Fixed(1),
            )
        };
        return Ok(Effect::If {
            cond: Cond::All(vec![some(from_x), some(from_y)]),
            then: unions::batch(moves),
            otherwise: Vec::new(),
        });
    }
    unions::batch(moves).pop().ok_or_else(|| shape("exchange of zones"))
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
