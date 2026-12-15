//! `gx-front::lower::lanes::coin_flip`: "flip a coin; if you win the flip, ..."
//! (CR 705.1, 705.2).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `Effect(FlipCoin { player: AbilityController, protocol: Called }, result n)` then `If(CoinFlip { outcome: Won, result n })` | `Effect::If { cond: Cond::FlipWon, .. }`: one flip as the condition is tested | 705.2 |
//!
//! Only the controller's flip, read at once by the next instruction. A flip
//! nothing reads, a lost flip, and a flip read later keep their refusals.
//!
//! Design: [705-706 coins and dice](../../../../../docs/rules/705-706-coins-and-dice.md).

use super::Hooks;
use crate::json::Value;
use crate::lower::{Refusal, args, kind};
use gx_ir::effect::Effect;
use gx_ir::flow::Cond;

/// None globally: the kinds are [`exempt`]ed only inside a matched pair.
pub const KINDS: &[&str] = &[];

/// Census exemption hook (`pair` is called from `ability::instructions`).
pub const HOOKS: Hooks = Hooks {
    exempt: Some(exempt),
    ..Hooks::NONE
};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The result id of a controller's called flip instruction.
fn flip(inst: &Value) -> Option<&Value> {
    let a = (kind(inst) == Some("Effect")).then(|| args(inst))?;
    let op = field(a, "operation");
    let f = args(op);
    (kind(op) == Some("FlipCoin")
        && kind(field(f, "player")) == Some("AbilityController")
        && field(f, "protocol").str() == Some("Called"))
    .then(|| field(a, "result"))
}

/// The `If` instruction's arguments when it reads a won flip stored in `res`.
fn won<'a>(inst: &'a Value, res: &Value) -> Option<&'a Value> {
    let a = (kind(inst) == Some("If")).then(|| args(inst))?;
    let c = field(a, "condition");
    let x = args(c);
    (kind(c) == Some("CoinFlip")
        && field(x, "outcome").str() == Some("Won")
        && field(x, "result") == res)
        .then_some(a)
}

/// Lowers a flip at `ins[at]` and the `If` after it (CR 705.2).
pub(crate) fn pair(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    let res = flip(ins.get(at)?)?;
    let a = won(ins.get(at + 1)?, res)?;
    let arm = |k: &str| {
        crate::lower::ability::instructions(field(field(a, k), "instructions").arr().unwrap_or(&[]))
    };
    let one = || -> Result<Effect, Refusal> {
        Ok(Effect::If {
            cond: Cond::FlipWon,
            then: arm("then")?,
            otherwise: arm("otherwise")?,
        })
    };
    Some((2, one()))
}

fn has_pair(v: &Value) -> bool {
    match v {
        Value::Arr(xs) => (0..xs.len()).any(|i| pair(xs, i).is_some_and(|(_, r)| r.is_ok())) || xs.iter().any(has_pair),
        Value::Obj(kv) => kv.iter().any(|(_, x)| has_pair(x)),
        _ => false,
    }
}

fn exempt(a: &Value, k: &str) -> bool {
    matches!(k, "Operation::FlipCoin" | "Condition::CoinFlip" | "CoinOutcome::Won" | "CoinProtocol::Called")
        && has_pair(a)
}
