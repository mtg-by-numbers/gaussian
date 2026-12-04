//! `gx-front::lower::lanes::m1_t15`: choosing objects during resolution (CR
//! 608.2d, 700.2): the sole-kind seat's `Operation::ChooseObjects` shapes.
//!
//! | Instruction pair | Lowers to |
//! |---|---|
//! | `ChooseObjects { player: you, objects: battlefield Permanent set (you control), count: AsManyAsCan 1 }` then `Move { Selected(r) -> OwnersHand }` | `Effect::ChooseMove { player: You, set, to: Hand }` |
//!
//! The pair is matched in [`pair`] (asked from `ability::instructions`, before
//! the single-instruction arms) and [`exempt`] lets `lower::judge` accept the
//! kind inside an ability whose every `ChooseObjects` is such a pair. Any other
//! `ChooseObjects` keeps its refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use crate::json::Value;
use crate::lower::filter::set;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::effect::{Destination, Effect};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, Relation, Zone};

/// The parser kinds this lane lowers (joined to `lower::lowered`): none, the
/// pair is accepted through [`exempt`] so a lone `ChooseObjects` still refuses.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    exempt: Some(exempt),
    ..Hooks::NONE
};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// An `Effect` instruction's `(result, operation kind, operation arguments)`.
fn effect_op(inst: &Value) -> Option<(Option<i64>, &str, &Value)> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = field(a, "operation");
    Some((a.get("result").and_then(Value::int), kind(op)?, args(op)))
}

/// The pieces of a `ChooseObjects` + `Move` pair this lane takes, before the
/// object set is lowered.
struct Pair<'a> {
    objects: &'a Value,
}

/// Matches the pair at `ins[at]` and `ins[at + 1]`: a choice of exactly the
/// one permanent the ability's controller picks from a battlefield set, then
/// a move of that choice to its owner's hand.
fn matched(ins: &[Value], at: usize) -> Option<Pair<'_>> {
    let (Some(res), "ChooseObjects", ca) = effect_op(ins.get(at)?)? else {
        return None;
    };
    if kind(field(ca, "player")) != Some("AbilityController")
        || !field(ca, "constraints")
            .arr()
            .is_some_and(<[Value]>::is_empty)
    {
        return None;
    }
    // "A": as many as it can, up to one.
    let count = field(ca, "count").get("AsManyAsCan")?;
    if kind(count) != Some("Constant") || args(count).int() != Some(1) {
        return None;
    }
    let objects = field(ca, "objects");
    let scope = field(args(objects), "scope");
    if kind(objects) != Some("Zone")
        || scope.get("Shared").and_then(Value::str) != Some("Battlefield")
    {
        return None;
    }
    let (_, "Move", ma) = effect_op(ins.get(at + 1)?)? else {
        return None;
    };
    let sel = field(ma, "objects");
    let dest = field(ma, "destination").get("OwnersHand")?;
    let plain = field(dest, "counters")
        .arr()
        .is_some_and(<[Value]>::is_empty)
        && field(dest, "states").arr().is_some_and(<[Value]>::is_empty)
        && field(ma, "qualifiers")
            .arr()
            .is_some_and(<[Value]>::is_empty);
    (kind(sel) == Some("Selected") && args(sel).int() == Some(res) && plain)
        .then_some(Pair { objects })
}

/// Whether `f` holds only of permanents the ability's controller controls:
/// it is, or conjoins, `Controller(You)`.
fn you_control(f: &Filter) -> bool {
    match f {
        Filter::Controller(Relation::You) => true,
        Filter::AllOf(v) => v.iter().any(you_control),
        _ => false,
    }
}

/// The effect the pair at `ins[at]` lowers to and the instructions it uses,
/// or `None` for any other instruction (CR 608.2d).
pub(crate) fn pair(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    let p = matched(ins, at)?;
    let lowered = set(p.objects).and_then(|s| match &s {
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        } if you_control(filter) => Ok(Effect::ChooseMove {
            player: PlayerRef::You,
            set: s.clone(),
            to: Destination::Hand,
        }),
        _ => Err(shape("choose objects set")),
    });
    Some((2, lowered))
}

/// Whether every `ChooseObjects` instruction inside ability `a` is a pair
/// [`pair`] takes: then the kind is lowered here, not refused.
fn exempt(a: &Value, k: &str) -> bool {
    k == "Operation::ChooseObjects" && all_paired(a)
}

fn all_paired(v: &Value) -> bool {
    if let Some(xs) = v.arr() {
        let mut i = 0;
        while i < xs.len() {
            if matches!(effect_op(&xs[i]), Some((_, "ChooseObjects", _))) {
                if matched(xs, i).is_none() {
                    return false;
                }
                i += 1;
            }
            if !all_paired(&xs[i]) {
                return false;
            }
            i += 1;
        }
        return true;
    }
    match v.obj() {
        Some(kv) => kv.iter().all(|(_, x)| all_paired(x)),
        None => true,
    }
}
