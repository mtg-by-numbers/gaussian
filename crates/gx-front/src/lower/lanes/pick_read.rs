//! `gx-front::lower::lanes::pick_read`: a permanent chosen during resolution
//! that a later instruction of the body reads (CR 608.2c, 608.2d).
//!
//! | Instructions | Lowers to |
//! |---|---|
//! | `ChooseObjects { player, objects: battlefield Permanent set, count: AsManyAsCan 1 \| Exactly 1 }` (result `r`), then instructions that read `Result { After, r, index 0 }` and no `Selected(r)` | `Effect::ChoosePermanent(player, set)`; each read is `ObjRef::Picked(n)`, `n` counting the body's picks from 0 |
//!
//! "Choose a creature you control. It deals damage equal to its power to
//! target creature." The pick is one pick list over the set, never a yes or
//! no and then a pick (CR 608.2d); with no candidate nothing is chosen and a
//! read finds nothing. The reads are marked by `m1_l19`'s walk (`picked`
//! member), which asks [`is_pick`] for the instructions this lane takes; the
//! pick itself is lowered in [`pair`], asked from `lower::ability::lane_pair`.
//! A pick read by a `Selected(r)` stays with the pairs of `m1_t15`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use crate::json::Value;
use crate::lower::filter::{player_ref, set};
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjSet, Zone};

/// The parser kinds this lane lowers: none, the pick is matched in [`pair`].
pub const KINDS: &[&str] = &[];

/// This lane's hooks: none; [`pair`] and [`is_pick`] are asked directly.
pub const HOOKS: Hooks = Hooks::NONE;

/// Whether the `ChooseObjects` arguments `a` name no selection constraint.
pub(super) fn unconstrained(a: &Value) -> bool {
    a.get("constraints")
        .is_none_or(|c| c.arr().is_some_and(<[_]>::is_empty))
}

/// The `result` id of `inst` when it is a one-permanent battlefield
/// `ChooseObjects` (`AsManyAsCan 1` or `Exactly 1`) with a valid result id.
pub(crate) fn pick_id(inst: &Value) -> Option<i64> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = a.get("operation")?;
    if kind(op) != Some("ChooseObjects") {
        return None;
    }
    // A permanent of the battlefield: a pick among cards a move or look found
    // is read by the impulse and look lanes, not here.
    let objects = args(op).get("objects")?;
    let battlefield = kind(objects) == Some("Zone")
        && args(objects).get("kind").and_then(Value::str) == Some("Permanent")
        && args(objects)
            .get("scope")
            .and_then(|s| s.get("Shared"))
            .and_then(Value::str)
            == Some("Battlefield");
    if !battlefield {
        return None;
    }
    // CR 608.2d: a random draw or any other constraint is not the caster's
    // free choice.
    if !unconstrained(args(op)) {
        return None;
    }
    let r = a
        .get("result")?
        .int()
        .filter(|r| *r >= 0 && *r < i64::from(u32::MAX))?;
    let one = args(op).get("count")?.obj()?.first().is_some_and(|(k, n)| {
        (k == "AsManyAsCan" || k == "Exactly")
            && kind(n) == Some("Constant")
            && args(n).int() == Some(1)
    });
    one.then_some(r)
}

/// The `result` id of the `ChooseObjects` at `ins[at]` when this lane takes
/// it: a one-object choice whose result a later instruction reads as a
/// `Result` after it, and nothing reads as `Selected`.
pub(crate) fn is_pick(ins: &[Value], at: usize) -> Option<i64> {
    let r = pick_id(ins.get(at)?)?;
    let rest = &ins[at + 1..];
    (rest.iter().any(|i| reads(i, r, "Result")) && !rest.iter().any(|i| reads(i, r, "Selected")))
        .then_some(r)
}

/// Whether `v` holds a `Result` (after, index 0) or `Selected` node of `r`.
pub(super) fn reads(v: &Value, r: i64, node: &str) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(|x| reads(x, r, node)),
        Value::Obj(kv) => {
            let a = args(v);
            let hit = kind(v) == Some(node)
                && match node {
                    "Selected" => a.int() == Some(r),
                    _ => a.get("result").and_then(Value::int) == Some(r)
                        && a.get("phase").and_then(Value::str) == Some("After")
                        && a.get("index").and_then(Value::int) == Some(0),
                };
            hit || kv.iter().any(|(_, x)| reads(x, r, node))
        }
        _ => false,
    }
}

/// The effect the pick at `ins[at]` lowers to, for the one instruction it uses.
pub(crate) fn pair(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    is_pick(ins, at)?;
    let op = args(&ins[at]).get("operation")?;
    let a = args(op);
    let null = Value::Null;
    let lowered = player_ref(a.get("player").unwrap_or(&null)).and_then(|player| {
        let set = set(a.get("objects").unwrap_or(&null))?;
        match &set {
            ObjSet::Zone { zone: Zone::Battlefield, players: None, .. } => {
                Ok(Effect::ChoosePermanent(player, set))
            }
            _ => Err(shape("choose objects set")),
        }
    });
    Some((1, lowered))
}
