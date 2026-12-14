//! `gx-front::lower::lanes::cmdr_modes`: a spell that chooses one mode, or
//! both of two when its caster controls a commander as it is cast (CR 700.2,
//! 700.2a, 903.3).
//!
//! The release spells the number of modes as a conditional: the maximum is
//! 2 when the controller controls a commander on the battlefield, else 1; the
//! minimum is 1. [`max`] reads that one shape and `lower::modal` builds an
//! [`Effect::ModalCommander`](gx_ir::effect::Effect::ModalCommander), whose
//! extra mode the engine allows only while the caster controls a commander as
//! the modes are chosen (CR 601.2b). Any other conditional keeps its refusal by
//! kind ([`exempt`] lifts only this shape); a triggered ability with this count
//! refuses by shape (`shape:modes count`).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md) "Modes and their targets".

use super::Hooks;
use crate::json::Value;
use crate::lower::{args, kind};

/// The parser kinds this lane lowers (joined to `lower::lowered`): none; the
/// one it needs is [`exempt`]ed inside the shape.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the census exemption.
pub const HOOKS: Hooks = Hooks {
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The member `k` of object `v`, null when absent.
fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// `v` is `Constant(n)`, `n` of it.
fn constant(v: &Value) -> Option<i64> {
    (kind(v) == Some("Constant")).then(|| args(v).int()).flatten()
}

/// Whether `v` counts the permanents that are commanders under the
/// controller's control, on the battlefield.
fn counts_commanders(v: &Value) -> bool {
    if kind(v) != Some("CountObjects") {
        return false;
    }
    let set = args(args(v));
    let f = at(set, "filter");
    let scope = at(at(set, "scope"), "Players");
    kind(args(v)) == Some("Zone")
        && at(set, "kind").str() == Some("Permanent")
        && kind(f) == Some("State")
        && args(f).str() == Some("Commander")
        && at(scope, "zone").str() == Some("Battlefield")
        && kind(at(scope, "players")) == Some("One")
        && kind(args(at(scope, "players"))) == Some("AbilityController")
}

/// The larger count `v` names, when `v` is "at least one commander you
/// control: that many, else one".
pub(in crate::lower) fn max(v: &Value) -> Option<u8> {
    if kind(v) != Some("Conditional") {
        return None;
    }
    let c = args(v);
    let cond = args(at(c, "condition"));
    let test = args(at(cond, "test"));
    let ok = kind(at(c, "condition")) == Some("Compare")
        && counts_commanders(at(cond, "left"))
        && at(test, "comparison").str() == Some("GreaterOrEqual")
        && constant(at(test, "value")) == Some(1)
        && constant(at(c, "otherwise")) == Some(1);
    let then = constant(at(c, "then"))?;
    (ok && (2..=8).contains(&then)).then_some(then as u8)
}

/// Counts in `v`: `[conditional numbers, those that are [`max`]'s shape]`.
fn tally(v: &Value, n: &mut [u32; 2]) {
    if let Some(items) = v.arr() {
        items.iter().for_each(|x| tally(x, n));
    }
    let Some(members) = v.obj() else {
        return;
    };
    if kind(v) == Some("Conditional") {
        n[0] += 1;
        n[1] += u32::from(max(v).is_some());
    }
    members.iter().for_each(|(_, x)| tally(x, n));
}

/// Whether `k` is the conditional number and every one in ability `a` is the
/// commander count of a spell's modes.
fn exempt(a: &Value, k: &str) -> bool {
    if k != "Expr::Conditional" {
        return false;
    }
    let mut n = [0; 2];
    tally(a, &mut n);
    n[0] > 0 && n[0] == n[1]
}
