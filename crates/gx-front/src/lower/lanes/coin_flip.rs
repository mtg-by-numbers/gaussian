//! `gx-front::lower::lanes::coin_flip`: "flip a coin; if you win/lose the flip
//! (or if it comes up heads/tails), ..." (CR 705.1, 705.2).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `Effect(FlipCoin { player, protocol: Called }, result n)` then `If(CoinFlip { outcome: Won \| Lost, result n })` | `Effect::If { cond: FlipWon \| FlipWonBy(p) \| Not(..), .. }` | 705.2 |
//! | `Effect(FlipCoin { player, protocol: Uncalled }, result n)` then `If(CoinFlip { outcome: Heads \| Tails, result n })` | `Effect::FlipCoins`, one, not called, then an `If` on what is counted of it | 705.1, 705.2 |
//! | `FlipCoin` that nothing reads, `FlipCoins { count }`, `FlipCoinSeries { Count: n \| Until: Lose \| LoseOrPlayerStops }` | `Effect::FlipCoins` | 705.1 |
//! | `CountCoinOutcomes { outcome, source }` of the latest such flips | `Value::Bound` of [`Flips::WON`] or [`Flips::LOST`] | 705.2 |
//!
//! A flip read later than by the next `If` keeps its refusal, and so does a count of heads among
//! flips that are called, or of flips won among those that are not.
//!
//! Design: [705-706 coins and dice](../../../../../docs/rules/705-706-coins-and-dice.md).

use super::Hooks;
use crate::json::Value;
use crate::lower::filter::player_ref;
use crate::lower::{Refusal, args, kind, null, shape};
use gx_ir::effect::{Effect, FlipTimes, Flips};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// No hook: `pair` and `run` are called from `ability::instructions`.
pub const HOOKS: Hooks = Hooks::NONE;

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

/// The instructions of branch `k` of the `If` with arguments `a`.
fn arm(a: &Value, k: &str) -> Result<Vec<Effect>, Refusal> {
    crate::lower::ability::instructions(field(field(a, k), "instructions").arr().unwrap_or(&[]))
}

/// The operation and the result of the instruction `inst`.
fn operation(inst: &Value) -> Option<(&Value, &Value)> {
    let a = (kind(inst) == Some("Effect")).then(|| args(inst))?;
    Some((field(a, "operation"), field(a, "result")))
}

/// Lowers the flips at `ins[at]` that [`pair`] does not take: one that nothing reads, one for heads or
/// tails with the `If` after it, a number of them, or a series (CR 705.1, 705.2).
pub(crate) fn run(ins: &[Value], at: usize) -> Option<(usize, Result<Vec<Effect>, Refusal>)> {
    let (op, res) = operation(ins.get(at)?)?;
    let f = args(op);
    let read = ins.get(at + 1).and_then(|n| flip_info(&ins[at]).and_then(|(_, p, r)| branch_info(n, p, r)));
    let of = |times| flips(f, times, &ins[at + 1..], res).map(|e| vec![e]);
    Some(match (kind(op)?, read) {
        ("FlipCoin", None) => (1, of(Ok(FlipTimes::Number(Num::Fixed(1))))),
        ("FlipCoin", Some((a, tails))) => {
            let one = || {
                let mut out = of(Ok(FlipTimes::Number(Num::Fixed(1))))?;
                let side = if tails { Flips::LOST } else { Flips::WON };
                out.push(Effect::If {
                    cond: Cond::Compare(Num::Bound(side), Cmp::Ge, Num::Fixed(1)),
                    then: arm(a, "then")?,
                    otherwise: arm(a, "otherwise")?,
                });
                Ok(out)
            };
            (2, one())
        }
        ("FlipCoins", _) => {
            let n = crate::lower::filter::number(field(f, "count"));
            (1, of(n.map(FlipTimes::Number)))
        }
        ("FlipCoinSeries", _) => {
            let times = field(f, "repetition");
            let times = match (times.get("Until").and_then(Value::str), times.get("Count")) {
                (Some("Lose"), None) => Ok(FlipTimes::UntilLost),
                (Some("LoseOrPlayerStops"), None) => Ok(FlipTimes::UntilLostOrStopped),
                (None, Some(n)) => crate::lower::filter::number(n).map(FlipTimes::Number),
                _ => Err(shape("coin flip series")),
            };
            (1, of(times))
        }
        _ => return None,
    })
}

/// The flips with the arguments `f` and the result `res`; what `rest` counts of them must be what such
/// flips have.
fn flips(f: &Value, times: Result<FlipTimes, Refusal>, rest: &[Value], res: &Value) -> Result<Effect, Refusal> {
    let called = match field(f, "protocol").str() {
        Some("Called") => true,
        Some("Uncalled") => false,
        _ => return Err(shape("coin flip protocol")),
    };
    let times = times?;
    if !called && !matches!(times, FlipTimes::Number(_)) {
        return Err(shape("coin flip series"));
    }
    let who = match (f.get("player"), f.get("players")) {
        (Some(p), None) => player_ref(p)?,
        (None, Some(p)) => match crate::lower::filter::player_set(p)? {
            PlayerSet::One(p) => p,
            _ => return Err(shape("coins flipped by several players")),
        },
        _ => return Err(shape("coin flip player")),
    };
    if f.obj().unwrap_or(&[]).iter().any(|(k, v)| {
        !null(Some(v)) && !matches!(&**k, "player" | "players" | "protocol" | "count" | "repetition")
    }) {
        return Err(shape("coin flip"));
    }
    rest.iter().try_for_each(|x| counted(x, called, res))?;
    Ok(Effect::FlipCoins(Box::new(Flips { who, times, called })))
}

/// Refuses a count in `v` that flips with result `res`, `called` or not, do not have.
fn counted(v: &Value, called: bool, res: &Value) -> Result<(), Refusal> {
    if kind(v) == Some("CountCoinOutcomes") {
        let a = args(v);
        let side = matches!(field(a, "outcome").str(), Some("Won" | "Lost"));
        let source = field(a, "source");
        let ours = source.str() == Some("Latest") || source.get("Receipt") == Some(res);
        return if side == called && ours { Ok(()) } else { Err(shape("coins counted")) };
    }
    match v {
        Value::Obj(m) => m.iter().try_for_each(|(_, x)| counted(x, called, res)),
        Value::Arr(xs) => xs.iter().try_for_each(|x| counted(x, called, res)),
        _ => Ok(()),
    }
}

/// The number `CountCoinOutcomes` with the arguments `a`, kept by the flips before it ([`counted`]).
pub(crate) fn count(a: &Value) -> Result<Num, Refusal> {
    match field(a, "outcome").str() {
        Some("Won" | "Heads") => Ok(Num::Bound(Flips::WON)),
        Some("Lost" | "Tails") => Ok(Num::Bound(Flips::LOST)),
        _ => Err(shape("coins counted")),
    }
}

/// Lowers a called flip at `ins[at]` and the `If` after it (CR 705.1, 705.2).
pub(crate) fn pair(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    let (who, proto, res) = flip_info(ins.get(at)?)?;
    let (a, invert) = branch_info(ins.get(at + 1)?, proto, res)?;
    if proto != "Called" {
        return None;
    }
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
            then: arm(a, "then")?,
            otherwise: arm(a, "otherwise")?,
        })
    };
    Some((2, one()))
}

