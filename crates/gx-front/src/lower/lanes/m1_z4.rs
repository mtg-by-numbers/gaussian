//! `gx-front::lower::lanes::m1_z4`: the M1Z-4 lane's lowering (CR 726, 611.3a).
//!
//! A `Conditional` over the monarch designation of the controller of the
//! source's host, `PlayerState { player: ControllerOf(AttachedTo(Source)),
//! state: Monarch }` or its `Not`, wrapping exactly one `Static`, lowers to
//! that static with `StaticCond::HostControllerIsMonarch` or
//! `HostControllerNotMonarch`. Any other player, any other state, an
//! `otherwise` branch and a `then` of other than one static keep the shared
//! refusals.
//!
//! The `Condition::PlayerState` and `PlayerState::Monarch` kinds are exempted
//! inside the one ability that carries this shape ([`exempt`]); a card with
//! them anywhere else is still refused.

use super::super::{args, kind, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::statics::StaticCond;

/// The parser kinds this lane lowers (joined to `lower::lowered`): none
/// globally, the two it reads are exempted per ability ([`exempt`]).
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the `Conditional` ability and its kind exemption.
pub const HOOKS: Hooks = Hooks {
    ability: Some(conditional),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The condition `c` names: whether it is the monarch designation of the
/// source's host's controller (`true`) or its negation (`false`), or `None`.
fn host_monarch(c: &Value) -> Option<bool> {
    let (positive, c) = if kind(c) == Some("Not") {
        (false, args(c))
    } else {
        (true, c)
    };
    if kind(c) != Some("PlayerState") {
        return None;
    }
    let a = args(c);
    if a.get("state").and_then(Value::str) != Some("Monarch") {
        return None;
    }
    let who = a.get("player")?;
    let host = args(who);
    let on_source = kind(who) == Some("ControllerOf")
        && kind(host) == Some("AttachedTo")
        && kind(args(host)) == Some("Source");
    on_source.then_some(positive)
}

/// The `Conditional` argument object of `a` when it is this lane's shape.
fn shaped(a: &Value) -> Option<(&Value, bool)> {
    if kind(a) != Some("Conditional") {
        return None;
    }
    let x = args(a);
    let positive = host_monarch(x.get("condition")?)?;
    Some((x, positive))
}

/// Exempt the two kinds inside the one ability this lane lowers (CR 726).
fn exempt(a: &Value, k: &str) -> bool {
    matches!(k, "Condition::PlayerState" | "PlayerState::Monarch") && shaped(a).is_some()
}

/// One `Conditional` ability: this lane's shape lowers, any other is left to
/// the shared lowering.
fn conditional(a: &Value) -> Answer<Ability> {
    let (x, positive) = shaped(a)?;
    let otherwise = x.get("otherwise").unwrap_or(&Value::Null);
    if !matches!(otherwise, Value::Null) && otherwise.arr().is_none_or(|o| !o.is_empty()) {
        return Some(Err(shape("conditional otherwise")));
    }
    let then = x.get("then").and_then(Value::arr).unwrap_or(&[]);
    let [one] = then else {
        return Some(Err(shape("conditional list")));
    };
    if kind(one) != Some("Static") {
        return Some(Err(format!("Ability::{}", kind(one).unwrap_or("?"))));
    }
    Some(match super::super::ability::ability(one) {
        Ok(Ability::Static(mut s)) => {
            s.cond = Some(if positive {
                StaticCond::HostControllerIsMonarch
            } else {
                StaticCond::HostControllerNotMonarch
            });
            Ok(Ability::Static(s))
        }
        Ok(_) => Err(shape("conditional then")),
        Err(r) => Err(r),
    })
}
