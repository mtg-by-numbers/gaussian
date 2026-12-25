//! `gx-front::lower::lanes::coin_flip`: "flip a coin; if you win/lose the flip
//! (or if it comes up heads/tails), ..." (CR 705.1, 705.2).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `Effect(FlipCoin { player, protocol: Called }, result n)` then `If(CoinFlip { outcome: Won \| Lost, result n })` | `Effect::If { cond: FlipWon \| FlipWonBy(p) \| Not(..), .. }` | 705.2 |
//! | `Effect(FlipCoin { player, protocol: Uncalled }, result n)` then `If(CoinFlip { outcome: Heads \| Tails, result n })` | `Effect::If { cond: FlipWon \| FlipWonBy(p) \| Not(..), .. }` | 705.1 |
//!
//! Only a flip read at once by the next `If` instruction; a flip nothing reads
//! or a flip read later keeps its refusal.
//!
//! Design: [705-706 coins and dice](../../../../../docs/rules/705-706-coins-and-dice.md).

use super::Hooks;
use crate::json::Value;
use crate::lower::filter::player_ref;
use crate::lower::{Refusal, args, kind};
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerRef;
use gx_ir::flow::Cond;

/// None globally: the kinds are [`exempt`]ed only inside an ability where every
/// `FlipCoin` and `CoinFlip` belongs to a matched pair.
pub const KINDS: &[&str] = &[];

/// Census exemption hook (`pair` is called from `ability::instructions`).
pub const HOOKS: Hooks = Hooks {
    exempt: Some(exempt),
    ..Hooks::NONE
};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The `(player_node, protocol, result)` of a `FlipCoin` instruction whose
/// protocol is `Called` or `Uncalled`.
fn flip_info(inst: &Value) -> Option<(&Value, &str, &Value)> {
    let a = (kind(inst) == Some("Effect")).then(|| args(inst))?;
    let op = field(a, "operation");
    if kind(op) != Some("FlipCoin") {
        return None;
    }
    let f = args(op);
    let proto = field(f, "protocol").str()?;
    matches!(proto, "Called" | "Uncalled").then(|| (field(f, "player"), proto, field(a, "result")))
}

/// The `(if_args, invert)` when `inst` is an `If` reading `CoinFlip` of `res`
/// with an outcome matching `proto` (`Won`/`Lost` for `Called`, `Heads`/`Tails`
/// for `Uncalled`).
fn branch_info<'a>(inst: &'a Value, proto: &str, res: &Value) -> Option<(&'a Value, bool)> {
    let a = (kind(inst) == Some("If")).then(|| args(inst))?;
    let c = field(a, "condition");
    if kind(c) != Some("CoinFlip") {
        return None;
    }
    let x = args(c);
    if field(x, "result") != res {
        return None;
    }
    let invert = match (proto, field(x, "outcome").str()?) {
        ("Called", "Won") | ("Uncalled", "Heads") => false,
        ("Called", "Lost") | ("Uncalled", "Tails") => true,
        _ => return None,
    };
    Some((a, invert))
}

/// Lowers a flip at `ins[at]` and the `If` after it (CR 705.1, 705.2).
pub(crate) fn pair(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    let (who, proto, res) = flip_info(ins.get(at)?)?;
    let (a, invert) = branch_info(ins.get(at + 1)?, proto, res)?;
    let arm = |k: &str| {
        crate::lower::ability::instructions(field(field(a, k), "instructions").arr().unwrap_or(&[]))
    };
    let one = || -> Result<Effect, Refusal> {
        let base = match player_ref(who)? {
            PlayerRef::You => Cond::FlipWon,
            other => Cond::FlipWonBy(other),
        };
        // Scoped wrong lowering (CR 705.2): a "lose" / "tails" branch runs on a
        // win / heads instead.
        let cond = if invert && !crate::toggle::on("flip-lost-runs-on-win") {
            Cond::Not(Box::new(base))
        } else {
            base
        };
        Ok(Effect::If {
            cond,
            then: arm("then")?,
            otherwise: arm("otherwise")?,
        })
    };
    Some((2, one()))
}

/// Counts `[FlipCoin ops, CoinFlip conds, matched pairs]` in `v`.
fn tally(v: &Value, n: &mut [u32; 3]) {
    match v {
        Value::Arr(xs) => {
            let mut i = 0;
            while i < xs.len() {
                if let Some((who, proto, res)) = flip_info(&xs[i])
                    && xs
                        .get(i + 1)
                        .and_then(|next| branch_info(next, proto, res))
                        .is_some()
                    && player_ref(who).is_ok()
                {
                    n[2] += 1;
                }
                tally(&xs[i], n);
                i += 1;
            }
        }
        Value::Obj(kv) => {
            match kind(v) {
                Some("FlipCoin") => n[0] += 1,
                Some("CoinFlip") => n[1] += 1,
                _ => {}
            }
            for (_, x) in kv {
                tally(x, n);
            }
        }
        _ => {}
    }
}

fn exempt(a: &Value, k: &str) -> bool {
    if !matches!(
        k,
        "Operation::FlipCoin"
            | "Condition::CoinFlip"
            | "CoinOutcome::Won"
            | "CoinOutcome::Lost"
            | "CoinOutcome::Heads"
            | "CoinOutcome::Tails"
            | "CoinProtocol::Called"
            | "CoinProtocol::Uncalled"
    ) {
        return false;
    }
    let mut n = [0; 3];
    tally(a, &mut n);
    n[2] > 0 && n[0] == n[2] && n[1] == n[2]
}
